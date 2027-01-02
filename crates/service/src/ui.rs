// SPDX-License-Identifier: GPL-2.0-or-later
//! What the app sees and does (docs/service.md), and the one thread that handles everything in turn.

use crate::adding::Adding;
use crate::kinds::{from_json, to_json, Did, Offer};
use crate::near::since_start;
use crate::node::Node;
use crate::{notify, Ev, DOODLE, FILE};
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use circles_core::files::{copy, Ready};
use circles_core::link::Peer;
use circles_core::proposals::{Fields, Filled, Proposal};
use circles_core::store::{id_name, now, Id, Link, Ring, Store};
use circles_core::{err, unhex, Res};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::io::{BufRead, BufReader, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

const LINE: u64 = 2 << 20;
const BETWEEN: Duration = Duration::from_millis(200);
const WEEK: i64 = 7 * 86_400;
/// at once
const MOST_FILES: usize = 100;

/// How a command ended.
enum Done {
    Yes,
    Doodle(String),
    Proposal(Value),
    /// the answer comes when it is done
    Later,
}

/// `None`: another one answers there.
pub fn listen(at: &Path) -> Res<Option<UnixListener>> {
    if UnixStream::connect(at).is_ok() {
        return Ok(None);
    }
    let _ = std::fs::remove_file(at);
    UnixListener::bind(at).map(Some).map_err(err)
}

fn same_user(s: &UnixStream) -> bool {
    // SAFETY: the call fills the struct, whose size it is told.
    unsafe {
        let mut c: libc::ucred = std::mem::zeroed();
        let mut l = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
        let p = &mut c as *mut libc::ucred as *mut libc::c_void;
        libc::getsockopt(s.as_raw_fd(), libc::SOL_SOCKET, libc::SO_PEERCRED, p, &mut l) == 0 && c.uid == libc::getuid()
    }
}

fn clients(l: UnixListener, ev: Sender<Ev>) {
    for (id, s) in (1..).zip(l.incoming().flatten()) {
        let Some(r) = Some(&s).filter(|s| same_user(s)).and_then(|s| s.try_clone().ok()) else { continue };
        let _ = s.set_write_timeout(Some(Duration::from_secs(2)));
        if ev.send(Ev::Client(id, s)).is_err() {
            return;
        }
        let ev = ev.clone();
        std::thread::spawn(move || {
            let mut r = BufReader::new(r);
            loop {
                let mut l = String::new();
                match (&mut r).take(LINE).read_line(&mut l) {
                    Ok(n) if n > 0 && l.ends_with('\n') => {
                        let _ = ev.send(Ev::Line(id, l));
                    }
                    _ => break,
                }
            }
            let _ = ev.send(Ev::Left(id));
        });
    }
}

struct Ui {
    node: Arc<Node>,
    ev: Sender<Ev>,
    clients: HashMap<u64, UnixStream>,
    add: Option<Adding>,
    runs: u64,
    /// links that wait for the other person, and until when
    waiting: Vec<(i64, Instant)>,
    wait: Duration,
    tell: Sender<(String, notify::What)>,
    /// where copies of sent files are, and where received ones go
    out: PathBuf,
    into: PathBuf,
    kinds: Vec<Offer>,
    /// what was shown last for a proposal: only that can be accepted
    plans: HashMap<(i64, Id), Shown>,
    shown: u64,
    /// an app is doing these right now
    doing: HashSet<(i64, Id)>,
    /// an app gave no answer: how often, and when it is asked again
    again: HashMap<(i64, Id), (usize, Instant)>,
}

struct Shown {
    token: String,
    fields: Fields,
    plan: String,
}

/// Seconds until an app that gave no answer is asked again.
const AGAIN: [u64; 4] = [5, 60, 600, 3600];

/// For tests: seconds for a turn and for an unconfirmed link, as `GLASSINE_CIRCLES_TEST=turn,wait`.
fn times() -> (Duration, Duration) {
    let v = std::env::var("GLASSINE_CIRCLES_TEST").unwrap_or_default();
    let mut v = v.split(',').map(|x| x.parse().ok().map(Duration::from_secs));
    let mut next = |s: u64| v.next().flatten().unwrap_or(Duration::from_secs(s));
    (next(900), next(300))
}

pub fn serve(socket: UnixListener, store: Store, kinds: Vec<Offer>, out: PathBuf, into: PathBuf) -> Res<()> {
    let (ev, rx) = channel();
    let (turn, wait) = times();
    let node = Node::start(store, ev.clone(), turn)?;
    let e = ev.clone();
    std::thread::spawn(move || clients(socket, e));
    let (clients, tell) = (HashMap::new(), notify::start());
    let (plans, doing, again) = (HashMap::new(), HashSet::new(), HashMap::new());
    let (add, waiting, runs, shown) = (None, vec![], 0, 0);
    let mut ui = Ui { node, ev, clients, add, runs, waiting, wait, tell, out, into, kinds, plans, shown, doing, again };
    ui.go_on(); // what was accepted before the power went
    let (mut dirty, mut sent) = (false, Instant::now() - BETWEEN);
    let mut aged = since_start();
    loop {
        let busy = ui.add.is_some() || !ui.waiting.is_empty();
        let d = if dirty {
            BETWEEN.saturating_sub(sent.elapsed())
        } else {
            Duration::from_secs(if busy { 1 } else { 600 })
        };
        let soon = ui.again.values().map(|a| a.1.saturating_duration_since(Instant::now())).min();
        let d = soon.map_or(d, |s| d.min(s.max(BETWEEN)));
        match rx.recv_timeout(d) {
            Ok(e) => dirty |= ui.handle(e),
            Err(RecvTimeoutError::Timeout) => {}
            Err(_) => return Ok(()),
        }
        dirty |= ui.tick();
        // how long messages have waited: counted while this runs, sleep included
        if since_start() >= aged + 600 {
            let s = ui.node.store();
            dirty |= s.age(since_start() - aged).unwrap_or(false);
            let _ = s.forget_outcomes(false);
            let _ = s.hide_old_proposals(false);
            aged = since_start();
        }
        if dirty && sent.elapsed() >= BETWEEN {
            (dirty, sent) = (false, Instant::now());
            ui.push();
        }
    }
}

impl Ui {
    fn handle(&mut self, e: Ev) -> bool {
        match e {
            Ev::Client(id, s) => {
                self.clients.insert(id, s);
            }
            Ev::Left(id) => {
                self.clients.remove(&id);
                if self.clients.is_empty() {
                    self.add = None;
                }
            }
            Ev::Line(id, l) => self.line(id, &l),
            Ev::Outside(run, l) => {
                if let Some(a) = self.add.as_mut().filter(|a| a.run == run) {
                    a.heard(&l);
                }
            }
            Ev::Changed => {}
            Ev::Arrived(link, cap, asked) => {
                let l = self.node.store().link(link);
                let kind = self.kinds.iter().any(|k| k.id == cap);
                let what = match (cap == DOODLE, asked) {
                    _ if kind => notify::What::Proposal,
                    (true, _) => notify::What::Doodle,
                    (_, false) => notify::What::File,
                    _ => notify::What::Question,
                };
                if let Ok(Some(l)) = l {
                    let _ = self.tell.send((l.own_name.unwrap_or(l.name), what));
                }
            }
            Ev::Copied(client, n, links, files) => {
                let r = files.and_then(|f| self.send_files(&links, &f));
                self.say(client, r.map_or_else(|e| json!({"error": n, "why": e}), |_| json!({"ok": n})));
            }
            Ev::Planned(client, n, of, fields, r) => {
                let a = match r {
                    Ok(p) => {
                        self.shown += 1;
                        let token = format!("{}-{}", self.shown, circles_core::hex(&circles_core::random::<8>()));
                        let a = json!({"plan": n, "summary": p.summary, "token": token});
                        self.plans.insert(of, Shown { token, fields, plan: p.plan });
                        a
                    }
                    Err(e) => json!({"error": n, "why": "app", "text": e}),
                };
                self.say(client, a);
                return false;
            }
            Ev::Did(of, how) => {
                self.doing.remove(&of);
                let s = self.node.store();
                let r = match how {
                    Did::Done => s.done(of.0, &of.1),
                    Did::Not(why, note) => s.not_done(of.0, &of.1, why, &note),
                    Did::Unknown => Err("no answer".into()),
                };
                drop(s);
                if r.is_ok() {
                    self.again.remove(&of);
                    self.node.ring(of.0, false);
                } else {
                    let a = self.again.entry(of).or_insert((0, Instant::now()));
                    *a = (a.0 + 1, Instant::now() + Duration::from_secs(AGAIN[a.0.min(AGAIN.len() - 1)]));
                }
            }
        }
        true
    }

    fn tick(&mut self) -> bool {
        let mut changed = false;
        if let Some(a) = &mut self.add {
            let before = a.state();
            if a.tick() {
                self.add = None;
                changed = true;
            } else {
                // the seconds alone are no reason to draw, except around the hint for an empty list
                let after = a.state();
                changed = before["stage"] != after["stage"] || after["secs"] == 20;
            }
        }
        if self.again.values().any(|a| a.1 <= Instant::now()) {
            self.go_on();
        }
        let (over, still): (Vec<_>, Vec<_>) = self.waiting.drain(..).partition(|w| w.1 <= Instant::now());
        self.waiting = still;
        for (id, _) in over {
            let _ = self.node.store().drop_unconfirmed(Some(id));
            let _ = self.node.refresh(false);
            changed = true;
        }
        changed
    }

    /// Asks the apps to do what was accepted and isn't known to be done. Each has a mark, so that asking
    /// once more is harmless.
    fn go_on(&mut self) {
        let all = self.node.store().doing().unwrap_or_default();
        let ids: HashSet<_> = all.iter().map(|p| (p.link, p.id)).collect();
        self.again.retain(|k, _| ids.contains(k));
        for p in all {
            let of = (p.link, p.id);
            if self.doing.contains(&of) || self.again.get(&of).is_some_and(|a| a.1 > Instant::now()) {
                continue;
            }
            let Some(k) = self.kinds.iter().find(|k| k.id == p.cap).cloned() else { continue };
            self.doing.insert(of);
            let ev = self.ev.clone();
            std::thread::spawn(move || {
                let _ = ev.send(Ev::Did(of, k.act(p.plan.as_deref().unwrap_or_default(), &p.mark)));
            });
        }
    }

    fn push(&mut self) {
        if self.clients.is_empty() {
            return;
        }
        match self.state() {
            Ok(s) => {
                let l = format!("{}\n", json!({ "state": s }));
                self.clients.retain(|_, c| c.write_all(l.as_bytes()).is_ok());
            }
            Err(e) => eprintln!("state: {e}"),
        }
    }

    fn name(&self) -> Res<String> {
        if let Some(n) = self.node.store().name()? {
            return Ok(n);
        }
        let n = own_name();
        Ok(if circles_core::link::good_name(&n) { n } else { "GlassineOS".into() })
    }

    fn state(&self) -> Res<Value> {
        let (name, here) = (self.name()?, self.node.here());
        let s = self.node.store();
        let t = now();
        let (mut links, outbox) = (vec![], s.outbox()?);
        for l in s.links()? {
            let Link { id, name, own_name, ring, active, made, .. } = l;
            let young = ring == Ring::Me && (0..WEEK).contains(&(t - made));
            let shown = own_name.as_ref().unwrap_or(&name);
            let mut caps = json!({DOODLE: s.is_on(id, DOODLE)?, FILE: s.is_on(id, FILE)?});
            for k in &self.kinds {
                caps[&k.id] = s.is_on(id, &k.id)?.into();
            }
            links.push(json!({
                "id": id.to_string(), "name": name, "shown": shown, "ring": ring.name(), "active": active,
                "here": here.contains(&id), "new": young, "caps": caps, "can": s.can_propose(id)?,
                "waiting": outbox.iter().filter(|m| m.link == id && m.state == "waiting" && !m.asked).count(),
            }));
        }
        let ago = |made: i64| (t - made).max(0);
        let inbox = s.inbox()?;
        let got: Vec<_> = inbox
            .iter()
            .filter(|r| r.cap == DOODLE)
            .map(|r| json!({"id": id_name(r.link, &r.id), "link": r.link.to_string(), "secs": ago(r.made), "seen": r.seen}))
            .collect();
        let mut files: Vec<_> = s
            .coming()?
            .iter()
            .map(|c| {
                let state = if c.accepted { "coming" } else { "asks" };
                json!({"id": id_name(c.link, &c.id), "link": c.link.to_string(), "secs": ago(c.made), "state": state,
                    "name": c.name, "size": c.len, "have": c.have, "moving": c.moving})
            })
            .collect();
        for r in inbox.iter().filter(|r| r.cap == FILE) {
            let name = String::from_utf8_lossy(&s.content(r.link, &r.id)?.unwrap_or_default()).into_owned();
            files.push(json!({"id": id_name(r.link, &r.id), "link": r.link.to_string(), "secs": ago(r.made),
                "state": "here", "name": name, "size": r.len}));
        }
        let sent: Vec<_> = outbox
            .iter()
            .map(|m| {
                let id = circles_core::hex(&m.id);
                let state = if m.asked { "asked" } else { &m.state };
                json!({"id": id, "link": m.link.to_string(), "cap": m.cap, "secs": ago(m.made), "state": state,
                    "name": m.name, "size": m.len, "why": m.why, "have": m.moved})
            })
            .collect();
        let proposals: Vec<_> = s.proposals()?.iter().map(|p| {
            // the first text says what it is about; everything else comes with `proposal-get`
            let k = self.kinds.iter().find(|k| k.id == p.cap);
            let names = k.and_then(|k| k.shown["fields"].as_array()).into_iter().flatten().filter(|f| f["type"] == "text");
            let label = names.filter_map(|f| p.fields.get(f["name"].as_str()?)).next();
            let label: String = if let Some(Filled::Text(t)) = label { t.chars().take(80).collect() } else { String::new() };
            json!({"id": proposal_name(p), "link": p.link.to_string(), "mine": p.mine, "kind": p.cap, "secs": ago(p.made),
                "state": p.state, "seen": p.seen, "label": label, "told": p.told, "why": p.why, "text": p.note,
                "withdrawn": p.withdrawn, "changed": p.given.as_ref().is_some_and(|g| *g != p.fields),
                "slow": self.again.contains_key(&(p.link, p.id)) && p.state == "doing"})
        }).collect();
        let kinds: Vec<_> = self.kinds.iter().map(|k| &k.shown).collect();
        Ok(json!({
            "v": 1, "me": {"name": name, "hidden": s.hidden()?, "new_keys": false}, "links": links,
            "add": self.add.as_ref().map(Adding::state), "doodles": got, "outbox": sent,
            "kinds": kinds, "proposals": proposals, "files": files, "folder": self.into.file_name().map(|n| n.to_string_lossy()),
        }))
    }

    fn line(&mut self, client: u64, l: &str) {
        let Ok(c) = serde_json::from_str::<Value>(l) else { return };
        let n = c["n"].clone();
        let answer = match self.command(client, &c) {
            Ok(Done::Yes) => json!({"ok": n}),
            Ok(Done::Doodle(data)) => json!({"doodle": n, "data": data}),
            Ok(Done::Proposal(v)) => json!({"proposal": n, "fields": v["fields"], "given": v["given"]}),
            Ok(Done::Later) => return,
            Err(e) => json!({"error": n, "why": e}),
        };
        self.say(client, answer);
    }

    fn say(&mut self, client: u64, answer: Value) {
        if let Some(s) = self.clients.get_mut(&client) {
            let _ = s.write_all(format!("{answer}\n").as_bytes());
        }
    }

    /// Who something is for: linked accounts that confirmed.
    fn takers(&self, c: &Value) -> Res<Vec<i64>> {
        let to: Option<Vec<i64>> =
            c["links"].as_array().and_then(|v| v.iter().map(|x| x.as_str()?.parse().ok()).collect());
        let to = to.filter(|v| !v.is_empty()).ok_or("no links")?;
        let s = self.node.store();
        for &l in &to {
            if !s.link(l)?.is_some_and(|l| l.active) {
                return Err("no such link".into());
            }
        }
        Ok(to)
    }

    fn send_files(&self, links: &[i64], files: &[(String, Ready)]) -> Res<()> {
        let s = self.node.store();
        for &l in links {
            for (name, copy) in files {
                s.send_file(l, FILE, name, copy)?;
            }
        }
        drop(s);
        links.iter().for_each(|l| self.node.ring(*l, false));
        Ok(())
    }

    fn adding(&mut self) -> Res<&mut Adding> {
        self.add.as_mut().ok_or_else(|| "not open".into())
    }

    fn open_add(&mut self) -> Res<()> {
        self.add = None; // the one before says goodbye first
        self.runs += 1;
        let me = Peer { name: self.name()?, key: self.node.keys.public };
        self.add = Some(Adding::open(me, self.runs, self.ev.clone())?);
        Ok(())
    }

    fn command(&mut self, client: u64, c: &Value) -> Res<Done> {
        let text = |k: &str| c[k].as_str().ok_or_else(|| format!("no {k}"));
        let flag = |k: &str| c[k].as_bool().ok_or_else(|| format!("no {k}"));
        let small = |k: &str| text(k)?.parse::<u32>().map_err(err);
        let link = || text("link")?.parse::<i64>().map_err(err);
        let sent = |s: &str| -> Res<Id> { unhex(s)?.try_into().map_err(|_| "bad id".into()) };
        let got = || -> Res<(i64, Id)> {
            let (l, i) = text("id")?.split_once('-').ok_or("bad id")?;
            Ok((l.parse().map_err(err)?, sent(i)?))
        };
        // `m`: one of ours
        let proposal = || -> Res<(i64, Id, bool)> {
            let t = text("id")?;
            let (t, mine) = t.strip_prefix('m').map_or((t, false), |t| (t, true));
            let (l, i) = t.split_once('-').ok_or("bad id")?;
            Ok((l.parse().map_err(err)?, sent(i)?, mine))
        };
        let theirs = || proposal().and_then(|(l, i, mine)| if mine { Err("one of ours".into()) } else { Ok((l, i)) });
        match text("do")? {
            "name" => {
                self.node.store().set_name(text("name")?.trim())?;
                // the page shows the new name at once
                if self.add.as_ref().is_some_and(|a| a.state()["stage"] == "looking") {
                    self.open_add()?;
                }
            }
            "hide" => {
                self.node.store().set_hidden(flag("on")?)?;
                self.node.refresh(false)?;
            }
            "add-open" if self.add.is_some() => {}
            "add-open" | "add-again" => self.open_add()?,
            "add-close" => self.add = None,
            "add-pick" => self.adding()?.pick(small("id")?)?,
            "add-accept" => self.adding()?.accept(small("id")?)?,
            "add-decline" => self.adding()?.decline(small("id")?),
            "add-tap" => {
                let t = c["taps"].as_array().ok_or("no taps")?;
                let t: Vec<u8> = t.iter().filter_map(|x| x.as_u64()?.try_into().ok()).collect();
                self.adding()?.tap(&t)?;
            }
            "add-missing" => self.adding()?.missing(),
            "add-confirm" => {
                let ring = Ring::from_name(text("ring")?).ok_or("no such ring")?;
                let peer = self.adding()?.confirming().cloned().ok_or("not now")?;
                let id = self.node.store().add_link(&peer, ring)?;
                match id {
                    Some(id) => {
                        self.waiting.push((id, Instant::now() + self.wait));
                        self.add = None;
                        self.node.refresh(true)?;
                    }
                    None => self.adding()?.same(),
                }
            }
            "link-name" => self.node.store().name_link(link()?, c["name"].as_str().map(str::trim))?,
            "link-cap" => {
                self.node.store().switch(link()?, text("cap")?, flag("on")?)?;
                self.node.ring(link()?, true);
            }
            "link-remove" => {
                self.node.store().remove_link(link()?)?;
                self.node.refresh(false)?;
            }
            "doodle-send" => {
                let data = B64.decode(text("data")?).map_err(err)?;
                let to = self.takers(c)?;
                for &l in &to {
                    self.node.store().send(l, DOODLE, &data)?;
                }
                to.iter().for_each(|l| self.node.ring(*l, false));
            }
            "file-send" => {
                let to = self.takers(c)?;
                let paths: Option<Vec<PathBuf>> =
                    c["paths"].as_array().and_then(|v| v.iter().map(|x| Some(x.as_str()?.into())).collect());
                let paths = paths.filter(|p| (1..=MOST_FILES).contains(&p.len())).ok_or("no paths")?;
                let (ev, out, n) = (self.ev.clone(), self.out.clone(), c["n"].clone());
                // a copy can take long, and everything else goes on meanwhile
                std::thread::spawn(move || {
                    let one = |p: PathBuf| {
                        let name = p.file_name().ok_or("no-file")?.to_string_lossy().into_owned();
                        Ok((name, copy(&out, &p)?))
                    };
                    let files = paths.into_iter().map(one).collect();
                    let _ = ev.send(Ev::Copied(client, n, to, files));
                });
                return Ok(Done::Later);
            }
            "file-accept" => {
                let (l, i) = got()?;
                self.node.store().answer(l, &i, true)?;
                self.node.ring(l, false);
            }
            "file-decline" => {
                let (l, i) = got()?;
                self.node.store().refuse(l, &i)?;
                self.node.ring(l, false);
            }
            "doodle-get" => {
                let (l, i) = got()?;
                return Ok(Done::Doodle(B64.encode(self.node.store().content(l, &i)?.ok_or("gone")?)));
            }
            "doodle-seen" => {
                let (l, i) = got()?;
                self.node.store().mark_seen(l, &i)?;
            }
            // of a file this forgets that it came, and leaves it where it is
            "doodle-delete" | "file-forget" => {
                let (l, i) = got()?;
                self.node.store().delete(l, &i)?;
            }
            "proposal-send" => {
                let l = self.takers(&json!({"links": [text("link")?]}))?[0];
                self.node.store().propose(l, text("kind")?, &from_json(&c["fields"])?)?;
                self.node.ring(l, false);
            }
            "proposal-get" => {
                let (l, i, mine) = proposal()?;
                let p = self.node.store().proposal(l, &i, mine)?.ok_or("gone")?;
                return Ok(Done::Proposal(
                    json!({"fields": to_json(&p.fields), "given": p.given.as_ref().map(to_json)}),
                ));
            }
            "proposal-withdraw" => {
                let (l, i, mine) = proposal()?;
                if !mine {
                    return Err("not one of ours".into());
                }
                self.node.store().take_back(l, &i)?;
                self.node.ring(l, false);
            }
            "proposal-seen" => {
                let (l, i) = theirs()?;
                self.node.store().see(l, &i)?;
            }
            "proposal-away" => {
                let (l, i) = theirs()?;
                self.node.store().put_away(l, &i, flag("on")?)?;
            }
            "proposal-plan" => {
                let (l, i) = theirs()?;
                let s = self.node.store();
                let p = s.proposal(l, &i, false)?.filter(|p| matches!(&*p.state, "open" | "away")).ok_or("gone")?;
                let fields = if c["fields"].is_null() { p.fields } else { from_json(&c["fields"])? };
                s.kind(&p.cap).ok_or("no such kind")?.check(&fields)?;
                let own = s.link(l)?.ok_or("gone")?.ring == Ring::Me;
                drop(s);
                self.plans.remove(&(l, i));
                let k = self.kinds.iter().find(|k| k.id == p.cap).cloned().ok_or("no such kind")?;
                let (ev, n) = (self.ev.clone(), c["n"].clone());
                std::thread::spawn(move || {
                    let r = k.plan(&fields, own);
                    let _ = ev.send(Ev::Planned(client, n, (l, i), fields, r));
                });
                return Ok(Done::Later);
            }
            "proposal-accept" => {
                let (l, i) = theirs()?;
                let token = text("token")?;
                // what was shown, and nothing that came after it
                self.plans.get(&(l, i)).filter(|p| p.token == token).ok_or("changed")?;
                let p = self.plans.remove(&(l, i)).ok_or("changed")?;
                self.node.store().accept(l, &i, &p.fields, &p.plan)?;
                self.go_on();
            }
            "proposal-decline" => {
                let (l, i) = theirs()?;
                self.node.store().decline(l, &i)?;
                self.node.ring(l, false);
            }
            "proposal-forget" => {
                let (l, i, mine) = proposal()?;
                self.node.store().hide_proposal(l, &i, mine)?;
            }
            "proposal-clear" => self.node.store().hide_old_proposals(true)?,
            "outbox-withdraw" => self.node.store().withdraw(&sent(text("id")?)?)?,
            "outbox-clear" => self.node.store().forget_outcomes(true)?,
            _ => return Err("no such command".into()),
        }
        Ok(Done::Yes)
    }
}

fn proposal_name(p: &Proposal) -> String {
    format!("{}{}", if p.mine { "m" } else { "" }, id_name(p.link, &p.id))
}

/// What the person is called on this device: their full name, else the login name.
fn own_name() -> String {
    // SAFETY: the entry is the C library's own and is copied before anything else asks for one.
    unsafe {
        let p = libc::getpwuid(libc::getuid());
        if p.is_null() {
            return String::new();
        }
        let s = |c: *const libc::c_char| {
            if c.is_null() {
                String::new()
            } else {
                std::ffi::CStr::from_ptr(c).to_string_lossy().into_owned()
            }
        };
        let full = s((*p).pw_gecos).split(',').next().unwrap_or_default().trim().to_string();
        if full.is_empty() || full == "Linux User" {
            s((*p).pw_name)
        } else {
            full
        }
    }
}
