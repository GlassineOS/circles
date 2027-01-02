// SPDX-License-Identifier: GPL-2.0-or-later
//! One conversation between two linked accounts (sections 6 and 8): frames in, frames out.
//! What has to outlive it is in the store.

use crate::cbor::{message, open, Value, Value::*};
use crate::files::{self, Part};
use crate::proposals::Arrived;
use crate::store::{name_in, now, Cap, Id, Ring, Store, QUESTIONS};
use crate::{err, hash, Res};
use rusqlite::{params, OptionalExtension, Transaction};
use std::collections::{HashMap, HashSet};
use std::os::unix::fs::FileExt;

const CHUNK: usize = 60_000;
/// Asked for at once. At most 256 KiB are allowed.
const WINDOW: u64 = 240_000;
const MOST_WANTED: u64 = 262_144;
const IDS_IN_ONE: usize = 2000;
/// A sender has at most 1000 waiting.
const MOST_IDS: usize = 1000;
const MOST_MESSAGES: u32 = 10_000;
const TRIES: u32 = 3;
const ABOUT: usize = 1024;

type Roles = HashMap<(String, u64), (bool, bool)>;

pub struct Talk {
    link: i64,
    first: bool,
    /// what each side named in its `hello`, by id and major: does it send, does it receive?
    ours: Roles,
    theirs: Roles,
    /// the kinds of proposals that our `hello` said are on
    kinds: String,
    met: bool,
    /// offered by us and not answered yet
    open_here: HashSet<Id>,
    /// offered to us and not fetched yet, with its length
    offered: HashMap<Id, u64>,
    /// being fetched, up to where we asked
    now: Option<(Id, u64)>,
    named: HashSet<Id>,
    /// every id that came up
    known: HashSet<Id>,
    /// its last `outstanding` is here
    named_all: bool,
    said_idle: bool,
    heard_idle: bool,
    count: u32,
    /// Something new is in the inbox, or (true) a file is asked about: its capability.
    pub news: Vec<(String, bool)>,
}

fn refused(id: &Id, why: &str) -> Vec<u8> {
    message("refused", vec![("id", Bytes(id.to_vec())), ("why", Text(why.into()))])
}
fn ack(id: &Id, hash: &[u8; 32]) -> Vec<u8> {
    message("ack", vec![("id", Bytes(id.to_vec())), ("hash", Bytes(hash.to_vec()))])
}

impl Talk {
    /// `first`: this side connected. Its `hello` goes out at once.
    pub fn new(db: &Store, link: i64, first: bool) -> Res<(Talk, Vec<Vec<u8>>)> {
        let mut t = Talk {
            link,
            first,
            ours: HashMap::new(),
            theirs: HashMap::new(),
            kinds: String::new(),
            met: false,
            open_here: HashSet::new(),
            offered: HashMap::new(),
            now: None,
            named: HashSet::new(),
            known: HashSet::new(),
            named_all: false,
            said_idle: false,
            heard_idle: false,
            count: 0,
            news: vec![],
        };
        let out = if first { vec![t.hello(db)?] } else { vec![] };
        Ok((t, out))
    }

    /// The other side's `hello` was read: it is who we think it is, now.
    pub fn met(&self) -> bool {
        self.met
    }
    pub fn over(&self) -> bool {
        self.said_idle && self.heard_idle
    }

    /// Do both have it, each in its role? A message that refers to another goes either way.
    fn goes(&self, cap: &(String, u64), answer: bool, out: bool) -> bool {
        let (Some(a), Some(b)) = (self.ours.get(cap), self.theirs.get(cap)) else { return false };
        answer || if out { a.0 && b.1 } else { a.1 && b.0 }
    }

    fn hello(&mut self, db: &Store) -> Res<Vec<u8>> {
        let l = db.link(self.link)?.ok_or("no such link")?;
        let mut caps = vec![];
        for c in &db.caps {
            let on = db.is_on(self.link, &c.id)?;
            let send = if c.kind.is_some() { db.speaks(self.link, &c.id)? } else { on };
            if send || on {
                self.ours.insert((c.id.clone(), c.major), (send, on));
                let roles = [(send, "send"), (on, "receive")];
                let roles = Array(roles.iter().filter(|r| r.0).map(|r| Text(r.1.into())).collect());
                caps.push(Map(vec![
                    ("id".into(), Text(c.id.clone())),
                    ("major".into(), Uint(c.major)),
                    ("roles".into(), roles),
                ]));
            }
        }
        self.kinds = db.kinds_on(self.link)?;
        Ok(message("hello", vec![("v", Uint(1)), ("ring", Text(l.ring.name().into())), ("caps", Array(caps))]))
    }

    /// The other side's `hello`. The announcer answers with its own. Then every open id, and an
    /// offer for each message the other side takes, small ones first.
    fn greet(&mut self, db: &Store, m: &Value) -> Res<Vec<Vec<u8>>> {
        if m.uint("v")? == 0 {
            return Err("bad v".into());
        }
        let ring = Ring::from_name(m.text("ring")?).ok_or("bad ring")?;
        let caps = m.list("caps")?;
        if caps.len() > 64 {
            return Err("too many capabilities".into());
        }
        let mut takes = HashSet::new();
        for c in caps {
            let (id, major, roles) = (c.text("id")?, c.uint("major")?, c.list("roles")?);
            if id.is_empty() || id.len() > 128 {
                return Err("bad id of a capability".into());
            }
            let has = |r: &str| roles.iter().any(|x| matches!(x, Text(t) if t == r));
            if has("receive") {
                takes.insert((id.to_string(), major));
            }
            if db.cap(id, major).is_some() {
                self.theirs.insert((id.to_string(), major), (has("send"), has("receive")));
            }
        }
        // the answer has the ring this person picked, before both are put together
        let mut out = if self.first { vec![] } else { vec![self.hello(db)?] };
        db.met(self.link, ring)?;
        db.heard_theirs(self.link, &takes)?;
        self.met = true;
        let mut ids: Vec<Value> = vec![];
        let (mut offers, mut forms) = (vec![], vec![]);
        let q = "SELECT id,cap,major,len,hash,about,re,form FROM outbox WHERE link=? AND state='waiting' ORDER BY len,rowid";
        let mut s = db.db.prepare(q).map_err(err)?;
        let mut rows = s.query([self.link]).map_err(err)?;
        while let Some(r) = rows.next().map_err(err)? {
            let id: Id = r.get(0).map_err(err)?;
            let (cap, major): (String, u64) = (r.get(1).map_err(err)?, r.get(2).map_err(err)?);
            let (len, hash): (u64, Vec<u8>) = (r.get(3).map_err(err)?, r.get(4).map_err(err)?);
            let about: Option<Vec<u8>> = r.get(5).map_err(err)?;
            let about = about.map_or(Ok(Map(vec![])), |a| Value::read(&a))?;
            ids.push(Bytes(id.to_vec()));
            let (re, form): (Option<Id>, bool) = (r.get(6).map_err(err)?, r.get(7).map_err(err)?);
            if self.goes(&(cap.clone(), major), form && re.is_some(), true) {
                self.open_here.insert(id);
                if form {
                    forms.push(id);
                }
                let mut v = vec![
                    ("id", Bytes(id.to_vec())),
                    ("cap", Text(cap)),
                    ("major", Uint(major)),
                    ("len", Uint(len)),
                    ("hash", Bytes(hash)),
                    ("about", about),
                ];
                v.extend(re.map(|r| ("ref", Bytes(r.to_vec()))));
                offers.push(message("offer", v));
            }
        }
        // from now on the other side may have heard of them
        for id in forms {
            db.db.execute("UPDATE outbox SET offered=1 WHERE id=? AND NOT offered", [id]).map_err(err)?;
        }
        let n = ids.len().div_ceil(IDS_IN_ONE).max(1);
        for i in 0..n {
            let some = ids.iter().skip(i * IDS_IN_ONE).take(IDS_IN_ONE).cloned().collect();
            out.push(message("outstanding", vec![("ids", Array(some)), ("last", Bool(i + 1 == n))]));
        }
        out.extend(offers);
        Ok(out)
    }

    /// One message in, any number out. An error ends the conversation.
    pub fn read(&mut self, db: &Store, frame: &[u8]) -> Res<Vec<Vec<u8>>> {
        db.step()?;
        self.count += 1;
        if self.count > MOST_MESSAGES {
            return Err("too many messages".into());
        }
        let (kind, m) = open(frame)?;
        if db.link(self.link)?.is_none() {
            return Err("the link was removed".into());
        }
        if !self.met {
            return if kind == "hello" { self.greet(db, &m) } else { Err("no hello".into()) };
        }
        let mut out = match kind.as_str() {
            "hello" => return Err("a second hello".into()),
            "outstanding" => self.outstanding(db, &m)?,
            "offer" => self.offer(db, &m)?,
            "want" => self.want(db, &m)?,
            "chunk" => self.chunk(db, &m)?,
            "ack" => self.acked(db, &m)?,
            "refused" => self.was_refused(db, &m)?,
            "later" => {
                // the other side comes back to it when its person has answered
                let id: Id = m.fixed("id")?;
                self.open_here.remove(&id);
                db.db
                    .execute("UPDATE outbox SET later=1 WHERE link=? AND id=?", params![self.link, id])
                    .map_err(err)?;
                vec![]
            }
            "gone" => self.gone(db, &m.fixed("id")?)?,
            "idle" => {
                self.heard_idle = true;
                vec![]
            }
            _ => vec![], // a later version's
        };
        // Only what was offered in this conversation counts. What came into the outbox since then
        // takes the next one.
        if !self.said_idle
            && self.named_all
            && self.now.is_none()
            && self.offered.is_empty()
            && self.open_here.is_empty()
        {
            self.said_idle = true;
            out.push(message("idle", vec![]));
        }
        Ok(out)
    }

    fn know(&mut self, id: Id) -> Res<()> {
        self.known.insert(id);
        if self.known.len() > MOST_IDS {
            return Err("too many ids".into());
        }
        Ok(())
    }

    fn outstanding(&mut self, db: &Store, m: &Value) -> Res<Vec<Vec<u8>>> {
        if self.named_all {
            return Err("outstanding after the last".into());
        }
        let ids = m.list("ids")?;
        if ids.len() > IDS_IN_ONE {
            return Err("too many ids".into());
        }
        let mut out = vec![];
        for x in ids {
            let Bytes(b) = x else { return Err("bad ids".into()) };
            let id: Id = b.as_slice().try_into().map_err(|_| "bad ids")?;
            self.know(id)?;
            self.named.insert(id);
            if let Some(h) = self.stored(db, &id)? {
                out.push(ack(&id, &h));
            }
        }
        if m.flag("last")? {
            self.named_all = true;
            // what the sender doesn't name, it will never offer again
            let t = db.db.unchecked_transaction().map_err(err)?;
            for table in ["stored", "coming", "declined"] {
                let ids: Vec<Id> = {
                    let mut s = t.prepare(&format!("SELECT id FROM {table} WHERE link=?")).map_err(err)?;
                    let v = s.query_map([self.link], |r| r.get(0)).map_err(err)?;
                    v.collect::<Result<_, _>>().map_err(err)?
                };
                for id in ids.iter().filter(|i| !self.named.contains(*i)) {
                    t.execute(&format!("DELETE FROM {table} WHERE link=? AND id=?"), params![self.link, id])
                        .map_err(err)?;
                }
            }
            db.step()?;
            t.commit().map_err(err)?;
            db.sweep();
            // it goes on, so it has read our `hello`
            db.said(self.link, &self.kinds)?;
        }
        Ok(out)
    }

    fn stored(&self, db: &Store, id: &Id) -> Res<Option<[u8; 32]>> {
        let q = "SELECT hash FROM stored WHERE link=? AND id=?";
        db.db.query_row(q, params![self.link, id], |r| r.get(0)).optional().map_err(err)
    }

    fn offer(&mut self, db: &Store, m: &Value) -> Res<Vec<Vec<u8>>> {
        let (id, hash): (Id, [u8; 32]) = (m.fixed("id")?, m.fixed("hash")?);
        let (cap, major, len) = (m.text("cap")?.to_string(), m.uint("major")?, m.uint("len")?);
        let re: Option<Id> = m.get("ref").is_ok().then(|| m.fixed("ref")).transpose()?;
        let Map(about) = m.get("about")? else { return Err("bad about".into()) };
        let mut kept = vec![];
        Map(about.clone()).write(&mut kept);
        if about.len() > 64 || kept.len() > ABOUT {
            return Err("bad about".into());
        }
        if self.heard_idle {
            return Err("an offer after idle".into());
        }
        self.know(id)?;
        let q = "SELECT cap,len,hash,1 FROM stored WHERE link=?1 AND id=?2
            UNION ALL SELECT cap,len,hash,0 FROM coming WHERE link=?1 AND id=?2";
        let f = |r: &rusqlite::Row| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?));
        let known: Option<(String, u64, [u8; 32], bool)> =
            db.db.query_row(q, params![self.link, id], f).optional().map_err(err)?;
        if let Some((c, l, h, there)) = known {
            if (c, l, h) != (cap.clone(), len, hash) {
                return Err("a known id with other content".into());
            }
            if there {
                return Ok(vec![ack(&id, &hash)]);
            }
        }
        let c = db.cap(&cap, major);
        let form = c.is_some_and(|c| c.kind.is_some());
        // an answer to a proposal is taken also where new ones aren't
        let answer = form && re.is_some();
        let Some(c) = c.filter(|_| self.goes(&(cap.clone(), major), answer, false)) else {
            return Ok(vec![refused(&id, "off")]);
        };
        if !answer && !db.is_on(self.link, &cap)? {
            return Ok(vec![refused(&id, "off")]);
        }
        if !(c.least..=c.most).contains(&len) {
            return Ok(vec![refused(&id, if len > c.most { "too-big" } else { "damaged" })]);
        }
        let at = params![self.link, id];
        if db.db.execute("UPDATE declined SET told=1 WHERE link=? AND id=?", at).map_err(err)? > 0 {
            return Ok(vec![refused(&id, "declined")]);
        }
        let q = "SELECT yes,have FROM coming WHERE link=? AND id=?";
        let f = |r: &rusqlite::Row| Ok((r.get(0)?, r.get(1)?));
        let row: Option<(bool, u64)> = db.db.query_row(q, at, f).optional().map_err(err)?;
        let later = || Ok(vec![message("later", vec![("id", Bytes(id.to_vec()))])]);
        if row.is_some_and(|(yes, _)| !yes) {
            return later();
        }
        let ring = db.link(self.link)?.ok_or("no such link")?.ring;
        let ask = row.is_none() && db.asks(c, ring, len)?;
        // where there is no room, the person hears of it with the question
        if c.file && !ask && db.room()?.0 < len - row.map_or(0, |r| r.1).min(len) {
            db.db.execute("DELETE FROM coming WHERE link=? AND id=?", at).map_err(err)?;
            db.sweep();
            return Ok(vec![refused(&id, "no-room")]);
        }
        if ask {
            let q = "SELECT count(*) FROM coming WHERE link=? AND NOT yes";
            if db.db.query_row(q, [self.link], |r| r.get::<_, u32>(0)).map_err(err)? >= QUESTIONS {
                return Ok(vec![refused(&id, "too-many")]);
            }
        }
        if form && !answer && row.is_none() && db.too_many_open(self.link)? {
            return Ok(vec![refused(&id, "too-many")]);
        }
        let q = "INSERT OR IGNORE INTO coming(link,id,cap,len,hash,bad,about,made,yes,re,form)
            VALUES(?,?,?,?,?,0,?,?,?,?,?)";
        let about = c.file.then_some(kept);
        db.db.execute(q, params![self.link, id, cap, len, hash, about, now(), !ask, re, form]).map_err(err)?;
        db.step()?;
        if ask {
            self.news.push((cap, true));
            return later();
        }
        if self.now.is_none_or(|(n, _)| n != id) {
            self.offered.insert(id, len);
        }
        if self.now.is_some() {
            Ok(vec![])
        } else {
            self.next(db)
        }
    }

    /// The capability of what is coming, if its content is a file.
    fn file<'a>(&self, db: &'a Store, id: &Id) -> Res<Option<&'a Cap>> {
        let q = "SELECT cap FROM coming WHERE link=? AND id=?";
        let cap: String = db.db.query_row(q, params![self.link, id], |r| r.get(0)).map_err(err)?;
        Ok(db.caps.iter().find(|c| c.id == cap && c.file))
    }

    /// Opens what is there of a file, if it isn't open.
    fn part(&self, db: &Store, id: &Id) -> Res<u64> {
        let f = db.files.as_ref().ok_or("no files")?;
        let mut p = db.part.borrow_mut();
        if let Some(p) = p.as_ref().filter(|p| p.of == (self.link, *id)) {
            return Ok(p.have);
        }
        *p = None;
        let q = "SELECT have,len FROM coming WHERE link=? AND id=?";
        let (have, len) = db
            .db
            .query_row(q, params![self.link, id], |r| Ok((r.get::<_, u64>(0)?, r.get::<_, u64>(1)?)))
            .map_err(err)?;
        let new = Part::open(&f.part(self.link, id), (self.link, *id), have, len)?;
        files::sync_folder(&f.into)?;
        let have = new.have;
        *p = Some(new);
        Ok(have)
    }

    fn have(&self, db: &Store, id: &Id) -> Res<u64> {
        if self.file(db, id)?.is_some() {
            return match self.moved(db, id)? {
                Some((_, len)) => Ok(len),
                None => self.part(db, id),
            };
        }
        let q = "SELECT coalesce(sum(length(data)),0) FROM part WHERE link=? AND id=?";
        db.db.query_row(q, params![self.link, id], |r| r.get(0)).map_err(err)
    }

    /// A file that got its name before the power failed, but isn't in the inbox: where, and its length.
    fn moved(&self, db: &Store, id: &Id) -> Res<Option<(String, u64)>> {
        let f = db.files.as_ref().ok_or("no files")?;
        let q = "SELECT target,len,hash FROM coming WHERE link=? AND id=?";
        let g = |r: &rusqlite::Row| Ok((r.get(0)?, r.get(1)?, r.get(2)?));
        let (to, len, want): (Option<String>, u64, [u8; 32]) =
            db.db.query_row(q, params![self.link, id], g).map_err(err)?;
        let Some(to) = to.filter(|_| !f.part(self.link, id).exists()) else { return Ok(None) };
        let p = f.into.join(&to);
        let there = std::fs::symlink_metadata(&p).is_ok_and(|m| m.is_file() && m.len() == len);
        Ok((there && files::hash_of(&p, len)? == want).then_some((to, len)))
    }

    /// Asks for the next piece: of what is being fetched, else of the smallest offered. One message
    /// at a time, so that a small one doesn't wait behind a big one for long.
    fn next(&mut self, db: &Store) -> Res<Vec<Vec<u8>>> {
        let mut out = vec![];
        loop {
            let id = match self.now {
                Some((id, _)) => id,
                None => {
                    let Some(id) = self.offered.iter().min_by_key(|(i, l)| (**l, **i)).map(|(i, _)| *i) else {
                        return Ok(out);
                    };
                    self.offered.remove(&id);
                    id
                }
            };
            let q = "SELECT len FROM coming WHERE link=? AND id=?";
            let len: u64 = db.db.query_row(q, params![self.link, id], |r| r.get(0)).map_err(err)?;
            let have = self.have(db, &id)?;
            if have < len {
                let l = WINDOW.min(len - have);
                self.now = Some((id, have + l));
                out.push(message("want", vec![("id", Bytes(id.to_vec())), ("from", Uint(have)), ("len", Uint(l))]));
                return Ok(out);
            }
            self.now = None;
            match self.finish(db, &id)? {
                Some(f) => out.push(f),
                None => {
                    self.offered.insert(id, len);
                }
            }
        }
    }

    fn want(&mut self, db: &Store, m: &Value) -> Res<Vec<Vec<u8>>> {
        let (id, from, len): (Id, u64, u64) = (m.fixed("id")?, m.uint("from")?, m.uint("len")?);
        if len == 0 || len > MOST_WANTED {
            return Err("bad want".into());
        }
        let q = "SELECT cap, coalesce(substr(body,?,?),x''), body IS NULL
            FROM outbox WHERE link=? AND id=? AND state='waiting'";
        let f = |r: &rusqlite::Row| Ok((r.get::<_, String>(0)?, r.get::<_, Vec<u8>>(1)?, r.get::<_, bool>(2)?));
        let row = db.db.query_row(q, params![from + 1, len, self.link, id], f).optional().map_err(err)?;
        let row = row.map(|(c, data, file)| {
            if !file {
                return (c, data);
            }
            let mut b = vec![0; len as usize];
            let p = db.files.as_ref().map(|f| f.sent(&id)).unwrap_or_default();
            let r = std::fs::File::open(p).and_then(|f| f.read_exact_at(&mut b, from));
            (c, r.map(|_| b).unwrap_or_default())
        });
        let Some((cap, data)) = row.filter(|(c, _)| db.kind(c).is_some() || db.is_on(self.link, c).unwrap_or(false))
        else {
            self.open_here.remove(&id);
            return Ok(vec![message("gone", vec![("id", Bytes(id.to_vec()))])]);
        };
        if data.len() as u64 != len || !self.ours.keys().any(|k| k.0 == cap && self.theirs.contains_key(k)) {
            return Err("bad want".into());
        }
        db.moves(&id, from + len);
        let q = "UPDATE outbox SET later=0 WHERE link=? AND id=? AND later";
        db.db.execute(q, params![self.link, id]).map_err(err)?;
        let f = |(i, c): (usize, &[u8])| {
            let at = from + (i * CHUNK) as u64;
            message("chunk", vec![("id", Bytes(id.to_vec())), ("from", Uint(at)), ("data", Bytes(c.to_vec()))])
        };
        Ok(data.chunks(CHUNK).enumerate().map(f).collect())
    }

    fn chunk(&mut self, db: &Store, m: &Value) -> Res<Vec<Vec<u8>>> {
        let (id, from, data): (Id, u64, &[u8]) = (m.fixed("id")?, m.uint("from")?, m.bytes("data")?);
        let Some((now, to)) = self.now else { return Err("a chunk nobody asked for".into()) };
        let have = self.have(db, &id)?;
        let end = have + data.len() as u64;
        if id != now || from != have || data.is_empty() || data.len() > CHUNK || end > to {
            return Err("a chunk nobody asked for".into());
        }
        if self.file(db, &id)?.is_some() {
            let mut p = db.part.borrow_mut();
            let p = p.as_mut().filter(|p| p.of == (self.link, id)).ok_or("no such file")?;
            p.add(data)?;
            db.step()?;
            if end == to {
                // first the bytes, then how many
                p.sync()?;
                let q = "UPDATE coming SET have=? WHERE link=? AND id=?";
                db.db.execute(q, params![end, self.link, id]).map_err(err)?;
            }
            db.moves(&id, end);
        } else {
            db.db.execute("INSERT INTO part VALUES(?,?,?,?)", params![self.link, id, from, data]).map_err(err)?;
        }
        db.step()?;
        if end == to {
            self.next(db)
        } else {
            Ok(vec![])
        }
    }

    fn gone(&mut self, db: &Store, id: &Id) -> Res<Vec<Vec<u8>>> {
        db.db.execute("DELETE FROM coming WHERE link=? AND id=?", params![self.link, id]).map_err(err)?;
        db.sweep();
        self.offered.remove(id);
        if self.now.is_some_and(|(n, _)| n == *id) {
            self.now = None;
            return self.next(db);
        }
        Ok(vec![])
    }

    /// The other side has it. Only the sender can say with what hash.
    fn acked(&mut self, db: &Store, m: &Value) -> Res<Vec<Vec<u8>>> {
        let (id, hash): (Id, [u8; 32]) = (m.fixed("id")?, m.fixed("hash")?);
        let q = "SELECT hash FROM outbox WHERE link=? AND id=? AND state='waiting'";
        let ours: Option<[u8; 32]> =
            db.db.query_row(q, params![self.link, id], |r| r.get(0)).optional().map_err(err)?;
        if ours.is_some_and(|h| h != hash) {
            return Err("an ack for other content".into());
        }
        self.settle(db, &id, "delivered", None)
    }

    fn was_refused(&mut self, db: &Store, m: &Value) -> Res<Vec<Vec<u8>>> {
        let why = m.text("why")?;
        self.settle(db, &m.fixed("id")?, "refused", Some(why).filter(|w| w.len() < 32))
    }

    /// It leaves the outbox; how it went stays for the person to see.
    fn settle(&mut self, db: &Store, id: &Id, state: &str, why: Option<&str>) -> Res<Vec<Vec<u8>>> {
        let t = db.db.unchecked_transaction().map_err(err)?;
        if !db.settled(&t, self.link, id, state, why)? {
            let q = "UPDATE outbox SET state=?, why=?, body=NULL, made=? WHERE link=? AND id=? AND state='waiting'";
            t.execute(q, params![state, why, now(), self.link, id]).map_err(err)?;
        }
        t.commit().map_err(err)?;
        self.open_here.remove(id);
        db.step()?;
        db.sweep();
        Ok(vec![])
    }

    /// All bytes are there: checks and stores, in one transaction. `None`: fetch it again.
    fn finish(&mut self, db: &Store, id: &Id) -> Res<Option<Vec<u8>>> {
        if self.file(db, id)?.is_some() {
            return self.finish_file(db, id);
        }
        let at = params![self.link, id];
        let q = "SELECT cap,len,hash,bad,re FROM coming WHERE link=? AND id=?";
        let f = |r: &rusqlite::Row| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?));
        let (cap, len, want, bad, re): (String, u64, [u8; 32], u32, Option<Id>) =
            db.db.query_row(q, at, f).map_err(err)?;
        let mut data = Vec::with_capacity(len as usize);
        {
            let mut s = db.db.prepare("SELECT data FROM part WHERE link=? AND id=? ORDER BY at").map_err(err)?;
            let mut rows = s.query(at).map_err(err)?;
            while let Some(r) = rows.next().map_err(err)? {
                data.extend(r.get_ref(0).map_err(err)?.as_blob().map_err(err)?);
            }
        }
        let t = db.db.unchecked_transaction().map_err(err)?;
        let good = hash(&[&data]) == want;
        if !good && bad + 1 < TRIES {
            t.execute("DELETE FROM part WHERE link=? AND id=?", at).map_err(err)?;
            t.execute("UPDATE coming SET bad=bad+1 WHERE link=? AND id=?", at).map_err(err)?;
            t.commit().map_err(err)?;
            return Ok(None);
        }
        t.execute("DELETE FROM coming WHERE link=? AND id=?", at).map_err(err)?;
        let form = db.kind(&cap).is_some();
        let on = form && re.is_some() || db.is_on(self.link, &cap)?;
        let (mut fits, mut news) = (good && on, true);
        if fits && form {
            match db.arrived(&t, self.link, id, &cap, re, &data)? {
                Arrived::Unfit => fits = false,
                Arrived::Reply => news = false,
                Arrived::Proposal => {}
            }
        }
        let answer = if fits {
            if form {
                self.remember(&t, id, (&cap, len, &want))?;
            } else {
                self.keep(db, &t, id, (&cap, len, &want), &data)?;
            }
            ack(id, &want)
        } else {
            refused(id, if on { "damaged" } else { "off" })
        };
        db.step()?; // the transaction is dropped here: it never was
        t.commit().map_err(err)?;
        if fits && news {
            self.news.push((cap, false));
        }
        db.step()?; // stored, but the other side doesn't hear of it
        Ok(Some(answer))
    }

    /// The id, so that nothing appears twice.
    fn remember(&self, t: &Transaction, id: &Id, (cap, len, hash): (&str, u64, &[u8; 32])) -> Res<()> {
        t.execute("INSERT INTO stored VALUES(?,?,?,?,?)", params![self.link, id, cap, len, hash]).map_err(err)?;
        Ok(())
    }

    fn keep(&self, db: &Store, t: &Transaction, id: &Id, of: (&str, u64, &[u8; 32]), body: &[u8]) -> Res<()> {
        let (cap, len, _) = of;
        let q = "INSERT INTO inbox(id,link,cap,made,seen,body,len) VALUES(?,?,?,?,0,?,?)";
        t.execute(q, params![id, self.link, cap, now(), body, len]).map_err(err)?;
        self.remember(t, id, of)?;
        let keep = db.caps.iter().find(|c| c.id == cap).map_or(u32::MAX, |c| c.keep);
        let q = "DELETE FROM inbox WHERE rowid IN
            (SELECT rowid FROM inbox WHERE link=? AND cap=? ORDER BY rowid DESC LIMIT -1 OFFSET ?)";
        t.execute(q, params![self.link, cap, keep]).map_err(err)?;
        Ok(())
    }

    /// The same for a file. The name it will get is written down before it gets it: so a file that has
    /// its name when the power fails is found again, and doesn't come twice.
    fn finish_file(&mut self, db: &Store, id: &Id) -> Res<Option<Vec<u8>>> {
        let at = params![self.link, id];
        let f = db.files.as_ref().ok_or("no files")?;
        let q = "SELECT cap,len,hash,bad,about FROM coming WHERE link=? AND id=?";
        let g = |r: &rusqlite::Row| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?));
        let (cap, len, want, bad, about): (String, u64, [u8; 32], u32, Option<Vec<u8>>) =
            db.db.query_row(q, at, g).map_err(err)?;
        let on = db.is_on(self.link, &cap)?;
        let mut to = self.moved(db, id)?.map(|m| m.0);
        if to.is_none() {
            self.part(db, id)?;
            let p = db.part.borrow_mut().take().ok_or("no such file")?;
            if p.hash() != want || !on {
                let again = on && bad + 1 < TRIES;
                let q = if again {
                    "UPDATE coming SET bad=bad+1, have=0 WHERE link=? AND id=?"
                } else {
                    "DELETE FROM coming WHERE link=? AND id=?"
                };
                db.db.execute(q, at).map_err(err)?;
                db.sweep();
                return Ok((!again).then(|| refused(id, if on { "damaged" } else { "off" })));
            }
            p.sync()?;
            let name = name_in(&about.unwrap_or_default());
            for i in 0..10_000 {
                let n = files::candidate(&name, i);
                if std::fs::symlink_metadata(f.into.join(&n)).is_ok() {
                    continue;
                }
                let q = "UPDATE coming SET target=? WHERE link=? AND id=?";
                db.db.execute(q, params![n, self.link, id]).map_err(err)?;
                db.step()?;
                if files::move_new(&f.part(self.link, id), &f.into.join(&n))? {
                    to = Some(n);
                    break;
                }
            }
            db.step()?;
        }
        let to = to.ok_or("no free name")?;
        files::sync_folder(&f.into)?;
        let t = db.db.unchecked_transaction().map_err(err)?;
        t.execute("DELETE FROM coming WHERE link=? AND id=?", at).map_err(err)?;
        self.keep(db, &t, id, (&cap, len, &want), to.as_bytes())?;
        db.step()?;
        t.commit().map_err(err)?;
        self.news.push((cap, false));
        db.step()?;
        Ok(Some(ack(id, &want)))
    }
}
