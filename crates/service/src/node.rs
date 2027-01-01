// SPDX-License-Identifier: GPL-2.0-or-later
//! Finding linked accounts on the network and talking with them (sections 5 and 6). Of a stranger's
//! bytes this reads only a question of 32 and an opening of 56.

use crate::near::{ends, fingerprint, near, slept};
use crate::wire::{fixed, get, put};
use crate::{outside, Ev};
use circles_core::channel::{self, Channel, Opening, Secret, ANSWER, FRAME, OPENING, REPLY};
use circles_core::store::Store;
use circles_core::talk::Talk;
use circles_core::{err, random, Keys, Res};
use std::collections::{HashMap, HashSet, VecDeque};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{IpAddr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::os::fd::AsRawFd;
use std::process::Child;
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// Long enough for a second and a third packet: Wi-Fi that saves power loses the first.
const CONNECT: Duration = Duration::from_millis(3500);
const STEP: Duration = Duration::from_secs(5);
const QUIET: Duration = Duration::from_secs(10);
const PAUSES: [u64; 3] = [5, 30, 300];
const COLLIDED: u64 = 1;
const PROGRESS: Duration = Duration::from_secs(5);
const AT_ONCE: u32 = 8;
const IN_5_MINUTES: usize = 32;

struct Known {
    id: i64,
    key: [u8; 32],
    by_me: Secret,
    by_them: Secret,
    /// one conversation at a time
    one: Arc<Mutex<()>>,
}

/// An announcement we have seen, and how often we asked it.
struct Seen {
    tries: u32,
    next: Instant,
    done: bool,
}

/// A linked account that was recognised.
struct There {
    at: SocketAddr,
    tries: usize,
    next: Instant,
    busy: bool,
    /// something new came up since the last call began
    again: bool,
}

#[derive(Default)]
struct Live {
    links: Vec<Arc<Known>>,
    on: bool,
    rung: bool,
    turn_now: bool,
    seen: HashMap<SocketAddr, Seen>,
    there: HashMap<i64, There>,
    /// who connected to us, and when
    came: HashMap<i64, Instant>,
    /// to be called even without a message: what is switched on changed
    poked: HashSet<i64>,
    going: u32,
    asked: VecDeque<Instant>,
    questions: HashMap<IpAddr, (Instant, u32)>,
    guests: HashMap<IpAddr, u32>,
}

pub struct Node {
    pub store: Mutex<Store>,
    pub keys: Keys,
    ev: Sender<Ev>,
    turn: Duration,
    live: Mutex<Live>,
    bell: Condvar,
}

fn later(secs: u64) -> Instant {
    Instant::now() + Duration::from_secs(secs)
}

impl Node {
    pub fn start(store: Store, ev: Sender<Ev>, turn: Duration) -> Res<Arc<Node>> {
        let keys = store.keys()?;
        let n = Node { store: Mutex::new(store), keys, ev, turn, live: Mutex::default(), bell: Condvar::new() };
        let n = Arc::new(n);
        n.refresh(false)?;
        let m = n.clone();
        std::thread::spawn(move || m.turns());
        let m = n.clone();
        std::thread::spawn(move || m.seek());
        Ok(n)
    }

    pub fn store(&self) -> MutexGuard<'_, Store> {
        self.store.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn live(&self) -> MutexGuard<'_, Live> {
        self.live.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// There is something new for this link: a message, or (`poke`) another choice of what is on.
    pub fn ring(&self, link: i64, poke: bool) {
        let mut l = self.live();
        if let Some(t) = l.there.get_mut(&link) {
            (t.again, t.tries, t.next) = (true, 0, Instant::now());
        }
        if poke {
            l.poked.insert(link);
        }
        l.rung = true;
        drop(l);
        self.bell.notify_all();
    }

    fn work(&self, link: i64) -> bool {
        self.live().poked.contains(&link) || self.store().has_work(link).unwrap_or(false)
    }

    /// The links changed, or whether this account hides. `new`: there is a new link, so that
    /// whoever is here already has to be asked again.
    pub fn refresh(&self, new: bool) -> Res<()> {
        let (links, hidden) = {
            let s = self.store();
            (s.links()?, s.hidden()?)
        };
        let mut l = self.live();
        let old = std::mem::take(&mut l.links);
        for k in links {
            if let Some(o) = old.iter().find(|o| o.id == k.id) {
                l.links.push(o.clone());
                continue;
            }
            l.links.push(Arc::new(Known {
                id: k.id,
                key: k.key,
                by_me: channel::shown_by_me(&self.keys, &k.key)?,
                by_them: channel::shown_by(&self.keys, &k.key)?,
                one: Arc::default(),
            }));
        }
        let ids: HashSet<i64> = l.links.iter().map(|k| k.id).collect();
        l.there.retain(|i, _| ids.contains(i));
        l.came.retain(|i, _| ids.contains(i));
        l.poked.retain(|i| ids.contains(i));
        l.on = !hidden && !l.links.is_empty();
        if new {
            l.seen.values_mut().for_each(|s| *s = Seen { tries: 0, next: Instant::now(), done: false });
        }
        l.rung = true;
        drop(l);
        self.bell.notify_all();
        Ok(())
    }

    /// Recognised on this network lately.
    pub fn here(&self) -> HashSet<i64> {
        let l = self.live();
        l.there.keys().chain(l.came.keys()).copied().collect()
    }

    fn changed(&self) {
        let _ = self.ev.send(Ev::Changed);
    }

    // ---- being found ----

    /// A turn: a random port and random names, for 15 minutes or until the network changes. Each
    /// has an outside process of its own, so that whoever took over the last one starts again.
    fn turns(self: Arc<Self>) {
        let mut before: Option<(Door, Outside)> = None;
        let (mut net, mut sleep) = (None, slept());
        let mut pause = 3;
        loop {
            let on = self.live().on;
            let now = fingerprint();
            if now != net || slept() > sleep + 1 || !on {
                // nothing of the last network goes on
                before = None;
                let mut l = self.live();
                l.seen.clear();
                l.there.clear();
                l.came.clear();
                drop(l);
                if now != net {
                    self.changed();
                }
            }
            (net, sleep) = (now, slept());
            if !on || net.is_none() {
                self.wait(Duration::from_secs(if on { 3 } else { 3600 }));
                continue;
            }
            let r = Door::open(&self).and_then(|d| Ok((Outside::find(&self, d.port)?, d)));
            let Ok((mut out, door)) = r else {
                eprintln!("no turn: {}", r.err().unwrap_or_default());
                self.wait(Duration::from_secs(pause));
                pause = (pause * 2).min(300);
                continue;
            };
            // the last port stays open for this turn, and its outside process says goodbye
            let old = before.take().map(|(d, _)| d);
            let began = Instant::now();
            loop {
                self.wait(Duration::from_secs(3));
                let mut l = self.live();
                let n = l.came.len();
                l.came.retain(|_, t| t.elapsed() < self.turn);
                if l.came.len() < n {
                    self.changed();
                }
                if !l.on || began.elapsed() >= self.turn || fingerprint() != net || slept() > sleep + 1 {
                    break;
                }
                drop(l);
                if out.ended() {
                    eprintln!("the outside process ended");
                    std::thread::sleep(Duration::from_secs(pause));
                    pause = (pause * 2).min(300);
                    break;
                }
                if began.elapsed() > Duration::from_secs(60) {
                    pause = 3;
                }
            }
            drop(old);
            before = Some((door, out));
        }
    }

    /// For the turns only: until something happens that concerns them, or the time is over.
    fn wait(&self, d: Duration) {
        let mut l = self.live();
        let on = l.on;
        let end = Instant::now() + d;
        while l.on == on && !l.turn_now {
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            l = self.bell.wait_timeout(l, left).unwrap_or_else(|e| e.into_inner()).0;
        }
        l.turn_now = false;
    }

    /// Someone asks who is here. Everybody gets an answer, and only a linked account can read it.
    fn accept(&self, mut s: TcpStream, ip: IpAddr) -> Res<()> {
        let at = ends(s.peer_addr().map_err(err)?, s.local_addr().map_err(err)?).ok_or("not IPv4")?;
        s.set_read_timeout(Some(STEP)).map_err(err)?;
        s.set_write_timeout(Some(STEP)).map_err(err)?;
        let c: [u8; 32] = fixed(&mut s)?;
        let links = self.live().links.clone();
        let secrets: Vec<Secret> = links.iter().map(|k| k.by_me).collect();
        let (n, a) = channel::answer(&secrets, &c, &at);
        s.write_all(&a).map_err(err)?;
        let o: [u8; OPENING] = fixed(&mut s)?;
        let Some(i) = channel::opened_by(&o, &secrets, &c, &n, &at) else {
            channel::nobodys_reply(&o, &c, &n); // the same work for a stranger
            return Ok(());
        };
        let k = &links[i];
        let (chan, r) = channel::reply(&self.keys, &k.key, &o, &c, &n)?;
        s.write_all(&r).map_err(err)?;
        // Its first frame proves that this isn't a repeat. Before that it keeps nobody out.
        let hello = chan.open(0, &get(&mut s, FRAME)?)?;
        self.leave(ip);
        // When both connect at once, the connection of the lower key's owner stays. Its owner refuses
        // the other one; the other side waits for that, and then answers.
        let one = if self.keys.public < k.key {
            k.one.try_lock().map_err(|_| "both connected, ours stays")?
        } else {
            k.one.lock().unwrap_or_else(|e| e.into_inner())
        };
        self.live().came.insert(k.id, Instant::now());
        let r = self.converse(k, s, chan, Some(hello));
        drop(one);
        r
    }

    /// Takes a place for a connection that hasn't said who it is.
    fn enter(&self, ip: IpAddr) -> bool {
        let mut l = self.live();
        if l.questions.len() > 1000 {
            l.questions.clear();
        }
        let q = l.questions.entry(ip).or_insert((Instant::now(), 0));
        if q.0.elapsed() > Duration::from_secs(1) {
            *q = (Instant::now(), 0);
        }
        q.1 += 1;
        if q.1 > 10 || l.guests.values().sum::<u32>() >= 16 || l.guests.get(&ip).is_some_and(|n| *n >= 4) {
            return false;
        }
        *l.guests.entry(ip).or_default() += 1;
        true
    }
    fn leave(&self, ip: IpAddr) {
        let mut l = self.live();
        if let Some(n) = l.guests.get_mut(&ip) {
            *n = n.saturating_sub(1);
            if *n == 0 {
                l.guests.remove(&ip);
            }
        }
    }

    // ---- finding ----

    fn saw(&self, at: SocketAddr) {
        if !near(at.ip()) {
            return;
        }
        let mut l = self.live();
        if l.seen.len() >= 200 {
            let old: Option<SocketAddr> = l.seen.iter().find(|(_, s)| s.done).or(l.seen.iter().next()).map(|(a, _)| *a);
            old.map(|a| l.seen.remove(&a));
        }
        l.seen.entry(at).or_insert(Seen { tries: 0, next: Instant::now(), done: false });
        l.rung = true;
        drop(l);
        self.bell.notify_all();
    }

    fn lost(&self, at: SocketAddr) {
        let mut l = self.live();
        l.seen.remove(&at);
        let n = l.there.len();
        l.there.retain(|_, t| t.at != at);
        let less = l.there.len() < n;
        drop(l);
        if less {
            self.changed();
        }
    }

    /// Everybody near is asked once for each announcement, in any order, with or without something to
    /// send: so asking shows nothing. Who was recognised is called alone when there is something.
    fn seek(self: Arc<Self>) {
        loop {
            self.live().rung = false;
            let ids: Vec<i64> = self.live().there.keys().copied().collect();
            let work: HashSet<i64> = ids.into_iter().filter(|i| self.work(*i)).collect();
            let mut l = self.live();
            let now = Instant::now();
            while l.asked.front().is_some_and(|t| now - *t > Duration::from_secs(300)) {
                l.asked.pop_front();
            }
            let mut next = now + Duration::from_secs(3600);
            let mut go: Option<(SocketAddr, Option<i64>)> = None;
            if l.going < AT_ONCE && l.on {
                for (i, t) in l.there.iter().filter(|(i, t)| work.contains(i) && !t.busy) {
                    if t.next <= now {
                        go = Some((t.at, Some(*i)));
                        break;
                    }
                    next = next.min(t.next);
                }
                if go.is_none() {
                    let open: Vec<_> = l.seen.iter().filter(|(_, s)| !s.done).map(|(a, s)| (*a, s.next)).collect();
                    let due: Vec<_> = open.iter().filter(|(_, t)| *t <= now).collect();
                    if l.asked.len() >= IN_5_MINUTES && !due.is_empty() {
                        next = next.min(l.asked[0] + Duration::from_secs(300));
                    } else if !due.is_empty() {
                        go = Some((due[u32::from_be_bytes(random()) as usize % due.len()].0, None));
                    }
                    for (_, t) in open.iter().filter(|(_, t)| *t > now) {
                        next = next.min(*t);
                    }
                }
            }
            let Some((at, who)) = go else {
                if !l.rung {
                    let d = next.saturating_duration_since(now).max(Duration::from_millis(20));
                    drop(self.bell.wait_timeout(l, d));
                }
                continue;
            };
            l.going += 1;
            match who {
                Some(i) => {
                    if let Some(t) = l.there.get_mut(&i) {
                        (t.busy, t.again) = (true, false);
                    }
                }
                None => {
                    l.asked.push_back(now);
                    if let Some(s) = l.seen.get_mut(&at) {
                        s.tries += 1;
                        s.next = now + Duration::from_secs(20);
                    }
                }
            }
            drop(l);
            let n = self.clone();
            std::thread::spawn(move || {
                let r = n.ask(at);
                n.asked(at, who, r);
            });
        }
    }

    /// `Ok(false)`: there was something for them, but another conversation with them was going on.
    fn asked(&self, at: SocketAddr, who: Option<i64>, r: Result<bool, (bool, String)>) {
        // What is still there after a good conversation, the other side doesn't take now.
        let ids: Vec<i64> = self.live().there.keys().copied().collect();
        let left: HashSet<i64> = ids.into_iter().filter(|i| self.work(*i)).collect();
        let mut l = self.live();
        l.going -= 1;
        // `answered`: only the conversation failed
        let answered = !matches!(&r, Err((false, _)));
        if let Some(s) = l.seen.get_mut(&at) {
            s.done = answered || s.tries >= 3;
            s.next = later(2);
        }
        let mut less = false;
        let hit: Vec<i64> = l.there.iter().filter(|(i, t)| t.at == at || who == Some(**i)).map(|(i, _)| *i).collect();
        for i in hit {
            let Some(t) = l.there.get_mut(&i) else { continue };
            t.busy = false;
            if r.is_ok() {
                let wait = match r {
                    Ok(false) => COLLIDED,
                    _ if left.contains(&i) && !t.again => PAUSES[2],
                    _ => 0,
                };
                (t.tries, t.next) = (0, later(wait));
            } else if t.tries < PAUSES.len() {
                t.next = later(PAUSES[t.tries]);
                t.tries += 1;
            } else {
                l.there.remove(&i);
                l.came.remove(&i);
                less = true;
            }
        }
        l.rung = true;
        drop(l);
        if let Err((_, e)) = r {
            if std::env::var_os("GLASSINE_CIRCLES_LOG").is_some() {
                eprintln!("asked: {e}");
            }
        }
        if less {
            self.changed();
        }
        self.bell.notify_all();
    }

    /// The error says whether the other side answered.
    fn ask(&self, at: SocketAddr) -> Result<bool, (bool, String)> {
        let no = |e: String| (false, e);
        if !near(at.ip()) {
            return Ok(true);
        }
        let mut s = TcpStream::connect_timeout(&at, CONNECT).map_err(|e| no(err(e)))?;
        let limit = |s: &TcpStream| s.set_read_timeout(Some(STEP)).and_then(|_| s.set_write_timeout(Some(STEP)));
        limit(&s).map_err(|e| no(err(e)))?;
        let _ = s.set_nodelay(true);
        let c: [u8; 32] = random();
        s.write_all(&c).map_err(|e| no(err(e)))?;
        let a: [u8; ANSWER] = fixed(&mut s).map_err(no)?;
        let ip =
            s.local_addr().ok().zip(s.peer_addr().ok()).and_then(|(a, b)| ends(a, b)).ok_or_else(|| no("?".into()))?;
        let links = self.live().links.clone();
        let secrets: Vec<Secret> = links.iter().map(|k| k.by_them).collect();
        let (n, who) = channel::recognise(&a, &secrets, &c, &ip);
        let k = who.map(|i| links[i].clone());
        let mut work = false;
        if let Some(k) = &k {
            work = self.work(k.id);
            let mut l = self.live();
            let t =
                l.there.entry(k.id).or_insert(There { at, tries: 0, next: Instant::now(), busy: true, again: false });
            (t.at, t.busy) = (at, true);
            drop(l);
            self.changed();
        }
        let yes = |e: String| (true, e);
        let one = k.as_ref().filter(|_| work).and_then(|k| k.one.try_lock().ok().map(|g| (k, g)));
        let Some((k, _one)) = one else {
            // Nothing for them: an opening of nobody's, and the same wait as for a real one.
            s.write_all(&Opening::nobodys(&c, &n).map_err(yes)?).map_err(|e| yes(err(e)))?;
            let _ = s.read(&mut [0; REPLY]);
            return Ok(!work);
        };
        let (o, m) = Opening::new(&self.keys, &k.key, &k.by_them, &c, &n, &ip).map_err(yes)?;
        s.write_all(&m).map_err(|e| yes(err(e)))?;
        let chan = o.done(&fixed(&mut s).map_err(yes)?).map_err(yes)?;
        self.converse(k, s, chan, None).map_err(yes)?;
        Ok(true)
    }

    // ---- talking ----

    /// One conversation. A thread of its own writes, so that this side goes on reading however much
    /// it has to say. `hello`: the other side connected, and this was its first frame.
    fn converse(&self, k: &Known, s: TcpStream, chan: Channel, hello: Option<Vec<u8>>) -> Res<()> {
        s.set_nodelay(true).map_err(err)?;
        s.set_read_timeout(Some(QUIET)).map_err(err)?;
        s.set_write_timeout(Some(QUIET)).map_err(err)?;
        let chan = Arc::new(chan);
        let (tx, rx) = channel::<Vec<u8>>();
        let (c, mut w) = (chan.clone(), s.try_clone().map_err(err)?);
        let writer = std::thread::spawn(move || -> Res<()> {
            let r = rx.iter().enumerate().try_for_each(|(i, f)| put(&mut w, &c.seal(i as u64, &f)?));
            if r.is_err() {
                let _ = w.shutdown(Shutdown::Both);
            }
            r
        });
        let r = (|| -> Res<()> {
            let mut s = &s;
            let send =
                |v: Vec<Vec<u8>>| v.into_iter().try_for_each(|f| tx.send(f).map_err(|_| "can't write".to_string()));
            let (mut t, out) = Talk::new(&self.store(), k.id, hello.is_none())?;
            send(out)?;
            let (mut i, mut first, mut told) = (0, hello, Instant::now());
            while !t.over() {
                let f = match first.take() {
                    Some(f) => f,
                    None => chan.open(i, &get(&mut s, FRAME)?)?,
                };
                i += 1;
                let met = t.met();
                let out = t.read(&self.store(), &f)?;
                send(out)?;
                for (cap, asked) in t.news.drain(..) {
                    let _ = self.ev.send(Ev::Arrived(k.id, cap, asked));
                }
                // how far a big one is: seldom enough for a slow screen
                if told.elapsed() > PROGRESS {
                    told = Instant::now();
                    self.changed();
                }
                if t.met() != met {
                    self.live().poked.remove(&k.id);
                    self.changed();
                }
            }
            Ok(())
        })();
        drop(tx);
        if r.is_err() {
            let _ = s.shutdown(Shutdown::Both);
        }
        let w = writer.join().map_err(|_| "the writer failed".to_string())?;
        self.changed();
        r.and(w)
    }
}

/// A port that is open for one turn, and for one more.
struct Door {
    port: u16,
    socket: Arc<TcpListener>,
}

impl Door {
    fn open(n: &Arc<Node>) -> Res<Door> {
        let t = Arc::new(TcpListener::bind("0.0.0.0:0").map_err(err)?);
        let port = t.local_addr().map_err(err)?.port();
        let (n, l) = (n.clone(), t.clone());
        std::thread::spawn(move || {
            while let Ok((s, a)) = l.accept() {
                if !near(a.ip()) || !n.enter(a.ip()) {
                    continue;
                }
                let n = n.clone();
                std::thread::spawn(move || {
                    let _ = n.accept(s, a.ip());
                    n.leave(a.ip());
                });
            }
        });
        Ok(Door { port, socket: t })
    }
}

impl Drop for Door {
    fn drop(&mut self) {
        // SAFETY: the socket is open as long as `self`. This ends the thread that waits for guests.
        unsafe { libc::shutdown(self.socket.as_raw_fd(), libc::SHUT_RDWR) };
    }
}

/// The outside process of a turn.
struct Outside(Child);

impl Outside {
    fn find(n: &Arc<Node>, port: u16) -> Res<Outside> {
        let mut c = outside::start("find")?;
        let o = BufReader::new(c.stdout.take().ok_or("no pipe")?);
        writeln!(c.stdin.as_mut().ok_or("no pipe")?, "announce {port}").map_err(err)?;
        let n = Arc::downgrade(n);
        std::thread::spawn(move || {
            for l in o.take(1 << 24).lines().map_while(Result::ok) {
                let w: Vec<&str> = l.split(' ').collect();
                let [what, ip, port] = w[..] else { break };
                let Some(n) = n.upgrade() else { break };
                let Ok(at) = format!("{ip}:{port}").parse() else { break };
                match what {
                    "seen" => n.saw(at),
                    "gone" => n.lost(at),
                    _ => break,
                }
            }
        });
        Ok(Outside(c))
    }
    fn ended(&mut self) -> bool {
        !matches!(self.0.try_wait(), Ok(None))
    }
}

impl Drop for Outside {
    /// Closing its input lets it say goodbye. It gets a moment for that.
    fn drop(&mut self) {
        drop(self.0.stdin.take());
        for _ in 0..50 {
            if self.ended() {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
