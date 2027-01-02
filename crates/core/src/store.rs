// SPDX-License-Identifier: GPL-2.0-or-later
//! What an account keeps: its key, its links, what it has sent and what it was sent. Everything
//! that belongs to a link goes with it (section 7).

use crate::cbor::Value;
use crate::files::{self, Files, Part, Ready};
use crate::proposals::Kind;
use crate::{err, hash, hex, link, random, Keys, Res};
use rusqlite::{params, Connection, OptionalExtension, Row};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub type Id = [u8; 16];

/// A capability, as its declaration has it (spec 001 FR-011). The protocol gives none a meaning.
#[derive(Clone, Debug)]
pub struct Cap {
    pub id: String,
    pub major: u64,
    /// the sizes it takes
    pub least: u64,
    pub most: u64,
    /// how long a message may wait
    pub days: u32,
    /// how many received ones are kept for each link
    pub keep: u32,
    /// switched on for a new link, and for those there are when an update brings it
    pub on: bool,
    /// Its content is a file, which `about` names. What comes goes into the person's folder.
    pub file: bool,
    /// The person is asked first: always if it comes from a friend, from "me" only if it is big.
    pub ask: bool,
    /// Its messages are proposals and the answers to them. Being switched on means to take proposals.
    pub kind: Option<Kind>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ring {
    Me,
    Friend,
}

impl Ring {
    pub fn name(self) -> &'static str {
        match self {
            Ring::Me => "me",
            Ring::Friend => "friend",
        }
    }
    pub fn from_name(s: &str) -> Option<Ring> {
        match s {
            "me" => Some(Ring::Me),
            "friend" => Some(Ring::Friend),
            _ => None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Link {
    pub id: i64,
    pub key: [u8; 32],
    /// what the other account calls itself
    pub name: String,
    /// what this person calls it
    pub own_name: Option<String>,
    pub ring: Ring,
    /// the other person confirmed too
    pub active: bool,
    /// when it was made, by this device's clock
    pub made: i64,
}

#[derive(Clone, Debug)]
pub struct Sent {
    pub id: Id,
    pub link: i64,
    pub cap: String,
    pub made: i64,
    /// `waiting`, `delivered`, `refused` or `ended`
    pub state: String,
    /// of a file
    pub name: Option<String>,
    pub len: u64,
    /// why it was refused
    pub why: Option<String>,
    /// the other person was asked and hasn't answered
    pub asked: bool,
    /// how much went over, while it is being sent
    pub moved: Option<u64>,
}

#[derive(Clone, Debug)]
pub struct Received {
    pub id: Id,
    pub link: i64,
    pub cap: String,
    pub made: i64,
    pub seen: bool,
    pub len: u64,
}

/// A file that is asked about, or on its way.
#[derive(Clone, Debug)]
pub struct Coming {
    pub id: Id,
    pub link: i64,
    pub cap: String,
    pub made: i64,
    pub name: String,
    pub len: u64,
    pub have: u64,
    pub accepted: bool,
    /// bytes are coming right now
    pub moving: bool,
}

/// At most so many files of one link are asked about.
pub(crate) const QUESTIONS: u32 = 20;
/// A file of more than this is asked about even if it comes from "me".
const BIG: u64 = 1 << 30;
pub const MOST_WAITING: u32 = 1000;
pub(crate) const DAY: i64 = 86_400;
const MOVING: Duration = Duration::from_secs(15);

pub struct Store {
    pub(crate) db: Connection,
    pub(crate) caps: Vec<Cap>,
    /// For tests: after this many steps the "power" fails, until the store is opened again.
    pub fuse: Cell<Option<u32>>,
    pub(crate) files: Option<Files>,
    /// the file that is coming
    pub(crate) part: RefCell<Option<Part>>,
    /// what moves right now: how far it is, and since when
    pub(crate) moves: RefCell<HashMap<Id, (u64, Instant)>>,
}

const TABLES: &str = "
    PRAGMA journal_mode=WAL;
    PRAGMA synchronous=FULL;
    PRAGMA foreign_keys=ON;
    PRAGMA secure_delete=ON;
    CREATE TABLE IF NOT EXISTS me(k TEXT PRIMARY KEY, v BLOB) WITHOUT ROWID;
    CREATE TABLE IF NOT EXISTS link(
        id INTEGER PRIMARY KEY AUTOINCREMENT, key BLOB UNIQUE NOT NULL, name TEXT NOT NULL, own_name TEXT,
        ring TEXT NOT NULL, active INTEGER NOT NULL, made INTEGER NOT NULL);
    CREATE TABLE IF NOT EXISTS switch(
        link INTEGER NOT NULL REFERENCES link ON DELETE CASCADE, cap TEXT NOT NULL, is_on INTEGER NOT NULL,
        PRIMARY KEY(link, cap)) WITHOUT ROWID;
    CREATE TABLE IF NOT EXISTS outbox(
        id BLOB PRIMARY KEY, link INTEGER NOT NULL REFERENCES link ON DELETE CASCADE, cap TEXT NOT NULL,
        major INTEGER NOT NULL, len INTEGER NOT NULL, hash BLOB NOT NULL, left INTEGER NOT NULL,
        made INTEGER NOT NULL, state TEXT NOT NULL, body BLOB);
    CREATE TABLE IF NOT EXISTS inbox(
        id BLOB NOT NULL, link INTEGER NOT NULL REFERENCES link ON DELETE CASCADE, cap TEXT NOT NULL,
        made INTEGER NOT NULL, seen INTEGER NOT NULL, body BLOB NOT NULL, PRIMARY KEY(link, id));
    CREATE TABLE IF NOT EXISTS stored(
        link INTEGER NOT NULL REFERENCES link ON DELETE CASCADE, id BLOB NOT NULL, cap TEXT NOT NULL,
        len INTEGER NOT NULL, hash BLOB NOT NULL, PRIMARY KEY(link, id)) WITHOUT ROWID;
    CREATE TABLE IF NOT EXISTS coming(
        link INTEGER NOT NULL REFERENCES link ON DELETE CASCADE, id BLOB NOT NULL, cap TEXT NOT NULL,
        len INTEGER NOT NULL, hash BLOB NOT NULL, bad INTEGER NOT NULL, PRIMARY KEY(link, id)) WITHOUT ROWID;
    CREATE TABLE IF NOT EXISTS part(
        link INTEGER NOT NULL, id BLOB NOT NULL, at INTEGER NOT NULL, data BLOB NOT NULL, PRIMARY KEY(link, id, at),
        FOREIGN KEY(link, id) REFERENCES coming ON DELETE CASCADE);";

/// What version 2 added: files, and the question before one is taken.
const SECOND: &str = "
    BEGIN;
    ALTER TABLE outbox ADD COLUMN about BLOB;
    ALTER TABLE outbox ADD COLUMN later INTEGER NOT NULL DEFAULT 0;
    ALTER TABLE outbox ADD COLUMN why TEXT;
    ALTER TABLE inbox ADD COLUMN len INTEGER NOT NULL DEFAULT 0;
    ALTER TABLE coming ADD COLUMN about BLOB;
    ALTER TABLE coming ADD COLUMN made INTEGER NOT NULL DEFAULT 0;
    ALTER TABLE coming ADD COLUMN yes INTEGER NOT NULL DEFAULT 1;
    ALTER TABLE coming ADD COLUMN have INTEGER NOT NULL DEFAULT 0;
    ALTER TABLE coming ADD COLUMN target TEXT;
    CREATE TABLE declined(
        link INTEGER NOT NULL REFERENCES link ON DELETE CASCADE, id BLOB NOT NULL, cap TEXT NOT NULL,
        told INTEGER NOT NULL, PRIMARY KEY(link, id)) WITHOUT ROWID;
    PRAGMA user_version=2;
    COMMIT;";

/// What version 3 added: a message can refer to another (`re`), and proposals (`form`).
const THIRD: &str = "
    BEGIN;
    ALTER TABLE outbox ADD COLUMN re BLOB;
    ALTER TABLE outbox ADD COLUMN form INTEGER NOT NULL DEFAULT 0;
    ALTER TABLE outbox ADD COLUMN offered INTEGER NOT NULL DEFAULT 0;
    ALTER TABLE coming ADD COLUMN re BLOB;
    ALTER TABLE coming ADD COLUMN form INTEGER NOT NULL DEFAULT 0;
    ALTER TABLE link ADD COLUMN said TEXT NOT NULL DEFAULT '';
    CREATE TABLE theirs(
        link INTEGER NOT NULL REFERENCES link ON DELETE CASCADE, cap TEXT NOT NULL, major INTEGER NOT NULL,
        PRIMARY KEY(link, cap, major)) WITHOUT ROWID;
    CREATE TABLE proposal(
        id BLOB NOT NULL, link INTEGER NOT NULL REFERENCES link ON DELETE CASCADE, mine INTEGER NOT NULL,
        cap TEXT NOT NULL, made INTEGER NOT NULL, left INTEGER NOT NULL, fields BLOB NOT NULL, state TEXT NOT NULL,
        seen INTEGER NOT NULL, mark BLOB NOT NULL, given BLOB, plan TEXT, reply BLOB, told TEXT, why TEXT, note TEXT,
        withdrawn INTEGER NOT NULL DEFAULT 0, hidden INTEGER NOT NULL DEFAULT 0, PRIMARY KEY(link, id, mine));
    PRAGMA user_version=3;
    COMMIT;";

/// The time of this device, for what the person reads only. Nothing in the protocol depends on it.
pub fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

fn link_row(r: &Row) -> rusqlite::Result<Link> {
    Ok(Link {
        id: r.get(0)?,
        key: r.get(1)?,
        name: r.get(2)?,
        own_name: r.get(3)?,
        ring: Ring::from_name(&r.get::<_, String>(4)?).unwrap_or(Ring::Friend),
        active: r.get(5)?,
        made: r.get(6)?,
    })
}

impl Store {
    pub fn open(path: &Path, caps: Vec<Cap>) -> Res<Store> {
        Store::with(Connection::open(path).map_err(err)?, caps)
    }

    pub fn in_memory(caps: Vec<Cap>) -> Res<Store> {
        Store::with(Connection::open_in_memory().map_err(err)?, caps)
    }

    fn with(db: Connection, caps: Vec<Cap>) -> Res<Store> {
        db.busy_timeout(std::time::Duration::from_secs(5)).map_err(err)?;
        let v: i64 = db.query_row("PRAGMA user_version", [], |r| r.get(0)).map_err(err)?;
        if v > 3 {
            return Err("the store is a newer version's".into());
        }
        db.execute_batch(TABLES).map_err(err)?;
        if v < 2 {
            db.execute_batch(SECOND).map_err(err)?;
        }
        if v < 3 {
            db.execute_batch(THIRD).map_err(err)?;
        }
        for c in caps.iter().filter(|c| c.on) {
            db.execute("INSERT OR IGNORE INTO switch SELECT id,?,1 FROM link", [&c.id]).map_err(err)?;
        }
        let (part, moves) = (RefCell::default(), RefCell::default());
        Ok(Store { db, caps, fuse: Cell::new(None), files: None, part, moves })
    }

    /// Without this, nothing that is a file can be sent or taken. `out` belongs to the store alone,
    /// `into` is the person's folder.
    pub fn with_files(mut self, out: PathBuf, into: PathBuf) -> Res<Store> {
        std::fs::create_dir_all(&out).map_err(err)?;
        for f in std::fs::read_dir(&out).map_err(err)?.flatten() {
            if f.file_name().to_string_lossy().starts_with("new-") {
                let _ = std::fs::remove_file(f.path());
            }
        }
        self.files = Some(Files { out, into });
        self.sweep();
        Ok(self)
    }

    pub(crate) fn step(&self) -> Res<()> {
        match self.fuse.get() {
            Some(0) => Err("power".into()),
            Some(n) => {
                self.fuse.set(Some(n - 1));
                Ok(())
            }
            None => Ok(()),
        }
    }

    pub fn cap(&self, id: &str, major: u64) -> Option<&Cap> {
        self.caps.iter().find(|c| c.id == id && c.major == major)
    }

    // ---- the account ----

    fn get<T: rusqlite::types::FromSql>(&self, k: &str) -> Res<Option<T>> {
        self.db.query_row("SELECT v FROM me WHERE k=?", [k], |r| r.get(0)).optional().map_err(err)
    }
    fn set(&self, k: &str, v: impl rusqlite::ToSql) -> Res<()> {
        self.db
            .execute("INSERT INTO me VALUES(?,?) ON CONFLICT(k) DO UPDATE SET v=excluded.v", params![k, v])
            .map_err(err)?;
        Ok(())
    }

    /// The account's keys, made on the first call.
    pub fn keys(&self) -> Res<Keys> {
        if let Some(k) = self.get::<[u8; 32]>("private")? {
            return Ok(Keys::from(k));
        }
        let k = Keys::new();
        self.set("private", k.private)?;
        Ok(k)
    }

    pub fn name(&self) -> Res<Option<String>> {
        self.get("name")
    }
    pub fn set_name(&self, n: &str) -> Res<()> {
        if !link::good_name(n) {
            return Err("bad name".into());
        }
        self.set("name", n)
    }
    pub fn hidden(&self) -> Res<bool> {
        Ok(self.get("hidden")?.unwrap_or(false))
    }
    pub fn set_hidden(&self, on: bool) -> Res<()> {
        self.set("hidden", on)
    }

    // ---- links ----

    pub fn links(&self) -> Res<Vec<Link>> {
        let mut s =
            self.db.prepare("SELECT id,key,name,own_name,ring,active,made FROM link ORDER BY id").map_err(err)?;
        let v = s.query_map([], link_row).map_err(err)?.collect::<Result<_, _>>().map_err(err)?;
        Ok(v)
    }

    pub fn link(&self, id: i64) -> Res<Option<Link>> {
        let q = "SELECT id,key,name,own_name,ring,active,made FROM link WHERE id=?";
        self.db.query_row(q, [id], link_row).optional().map_err(err)
    }

    /// A link that waits for the other person. `None`: that account is linked already.
    pub fn add_link(&self, peer: &link::Peer, ring: Ring) -> Res<Option<i64>> {
        let t = self.db.unchecked_transaction().map_err(err)?;
        let n: usize = t.query_row("SELECT count(*) FROM link", [], |r| r.get(0)).map_err(err)?;
        if n >= crate::channel::LINKS {
            return Err("too many links".into());
        }
        let q = "INSERT OR IGNORE INTO link(key,name,ring,active,made) VALUES(?,?,?,0,?)";
        if t.execute(q, params![peer.key, peer.name, ring.name(), now()]).map_err(err)? == 0 {
            return Ok(None);
        }
        let id = t.last_insert_rowid();
        for c in &self.caps {
            t.execute("INSERT INTO switch VALUES(?,?,?)", params![id, c.id, c.on]).map_err(err)?;
        }
        t.commit().map_err(err)?;
        Ok(Some(id))
    }

    /// The other side's `hello` was read. The ring is "me" only if both said so.
    pub(crate) fn met(&self, id: i64, theirs: Ring) -> Res<()> {
        let q = "UPDATE link SET active=1, ring=CASE WHEN ?='me' THEN ring ELSE 'friend' END WHERE id=? AND active=0";
        self.db.execute(q, params![theirs.name(), id]).map_err(err)?;
        Ok(())
    }

    /// Links that the other person never confirmed end with the service, and after their time.
    pub fn drop_unconfirmed(&self, id: Option<i64>) -> Res<()> {
        self.db.execute("DELETE FROM link WHERE active=0 AND (?1 IS NULL OR id=?1)", [id]).map_err(err)?;
        Ok(())
    }

    pub fn remove_link(&self, id: i64) -> Res<()> {
        self.db.execute("DELETE FROM link WHERE id=?", [id]).map_err(err)?;
        self.sweep();
        Ok(())
    }

    pub fn name_link(&self, id: i64, name: Option<&str>) -> Res<()> {
        if name.is_some_and(|n| !link::good_name(n)) {
            return Err("bad name".into());
        }
        self.db.execute("UPDATE link SET own_name=? WHERE id=?", params![name, id]).map_err(err)?;
        Ok(())
    }

    pub fn is_on(&self, link: i64, cap: &str) -> Res<bool> {
        let q = "SELECT is_on FROM switch WHERE link=? AND cap=?";
        Ok(self.db.query_row(q, params![link, cap], |r| r.get(0)).optional().map_err(err)?.unwrap_or(false))
    }

    pub fn switch(&self, link: i64, cap: &str, on: bool) -> Res<()> {
        if !self.caps.iter().any(|c| c.id == cap) {
            return Err("no such capability".into());
        }
        let q = "INSERT INTO switch VALUES(?,?,?) ON CONFLICT(link,cap) DO UPDATE SET is_on=excluded.is_on";
        let t = self.db.unchecked_transaction().map_err(err)?;
        self.db.execute(q, params![link, cap, on]).map_err(err)?;
        if !on {
            self.close_kind(link, cap)?;
        }
        t.commit().map_err(err)
    }

    // ---- sending ----

    /// Puts a copy for one link into the outbox. Only then is it sent.
    pub fn send(&self, link: i64, cap: &str, body: &[u8]) -> Res<Id> {
        if self.kind(cap).is_some() {
            return Err("no such content".into());
        }
        let id: Id = random();
        self.put(id, link, cap, body.len() as u64, hash(&[body]), Some(body), None, None)?;
        Ok(id)
    }

    /// A proposal, or an answer to the one that `re` names.
    pub(crate) fn put_message(&self, id: Id, link: i64, cap: &str, body: &[u8], re: Option<&Id>) -> Res<()> {
        self.put(id, link, cap, body.len() as u64, hash(&[body]), Some(body), None, re)
    }

    #[allow(clippy::too_many_arguments)]
    fn put(
        &self,
        id: Id,
        link: i64,
        cap: &str,
        len: u64,
        hash: [u8; 32],
        body: Option<&[u8]>,
        about: Option<Vec<u8>>,
        re: Option<&Id>,
    ) -> Res<()> {
        let c = self.caps.iter().find(|c| c.id == cap).ok_or("no such capability")?;
        if c.file != body.is_none() {
            return Err("no such content".into());
        }
        if !(c.least..=c.most).contains(&len) {
            return Err("size".into());
        }
        if c.kind.is_none() && !self.is_on(link, cap)? {
            return Err("off".into());
        }
        if self.waiting(link)? >= MOST_WAITING {
            return Err("full".into());
        }
        let q = "INSERT INTO outbox(id,link,cap,major,len,hash,left,made,state,body,about,re,form)
            VALUES(?,?,?,?,?,?,?,?,'waiting',?,?,?,?)";
        let left = c.days.min(30) as i64 * DAY;
        let form = c.kind.is_some();
        self.db
            .execute(q, params![id, link, cap, c.major, len, hash, left, now(), body, about, re, form])
            .map_err(err)?;
        Ok(())
    }

    /// Puts a file for one link into the outbox. The copy can be used for several.
    pub fn send_file(&self, link: i64, cap: &str, name: &str, copy: &Ready) -> Res<Id> {
        let f = self.files.as_ref().ok_or("no files")?;
        let id: Id = random();
        let mut about = vec![];
        Value::Map(vec![("name".into(), Value::Text(files::clean_name(name)))]).write(&mut about);
        std::fs::hard_link(&copy.path, f.sent(&id)).map_err(err)?;
        let r = files::sync_folder(&f.out)
            .and_then(|_| self.put(id, link, cap, copy.len, copy.hash, None, Some(about), None));
        if r.is_err() {
            let _ = std::fs::remove_file(f.sent(&id));
        }
        r.map(|_| id)
    }

    /// Deletes the files that no row speaks of any more. Errors leave them for the next time.
    pub(crate) fn sweep(&self) {
        let Some(f) = &self.files else { return };
        let all = |q: &str| -> Res<HashSet<String>> {
            let mut s = self.db.prepare(q).map_err(err)?;
            let v = s.query_map([], |r| r.get(0)).map_err(err)?.collect::<Result<_, _>>().map_err(err)?;
            Ok(v)
        };
        let Ok(sent) = all("SELECT lower(hex(id)) FROM outbox WHERE state='waiting'") else { return };
        let Ok(coming) = all("SELECT '.circles-'||link||'-'||lower(hex(id))||'.part' FROM coming") else { return };
        let ours = |n: &str| n.len() == 32 && n.bytes().all(|c| c.is_ascii_hexdigit());
        let part = |n: &str| {
            let x = n.strip_prefix(".circles-").and_then(|n| n.strip_suffix(".part")).and_then(|n| n.split_once('-'));
            x.is_some_and(|(l, i)| l.parse::<i64>().is_ok() && ours(i))
        };
        for (dir, keep, mine) in
            [(&f.out, &sent, &ours as &dyn Fn(&str) -> bool), (&f.into, &coming, &part as &dyn Fn(&str) -> bool)]
        {
            for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
                let n = e.file_name().to_string_lossy().into_owned();
                if mine(&n) && !keep.contains(&n) {
                    let _ = std::fs::remove_file(e.path());
                }
            }
        }
        let mut p = self.part.borrow_mut();
        if p.as_ref().is_some_and(|p| !f.part(p.of.0, &p.of.1).exists()) {
            *p = None;
        }
    }

    pub(crate) fn moves(&self, id: &Id, to: u64) {
        let mut m = self.moves.borrow_mut();
        m.retain(|_, (_, t)| t.elapsed() < MOVING);
        m.insert(*id, (to, Instant::now()));
    }
    fn moved(&self, id: &Id) -> Option<u64> {
        self.moves.borrow().get(id).filter(|(_, t)| t.elapsed() < MOVING).map(|(n, _)| *n)
    }

    /// Would a file of this size from this ring be asked about?
    pub(crate) fn asks(&self, c: &Cap, ring: Ring, len: u64) -> Res<bool> {
        if !c.ask || ring != Ring::Me || len > BIG {
            return Ok(c.ask);
        }
        let (free, tenth) = self.room()?;
        Ok(free.saturating_sub(len) < tenth)
    }

    /// What is free where files go, and a tenth of the whole.
    pub(crate) fn room(&self) -> Res<(u64, u64)> {
        let f = self.files.as_ref().ok_or("no files")?;
        std::fs::create_dir_all(&f.into).map_err(err)?;
        files::room(&f.into)
    }

    /// Files that are asked about or on their way, newest first.
    pub fn coming(&self) -> Res<Vec<Coming>> {
        let q = "SELECT id,link,cap,made,about,len,have,yes FROM coming WHERE about IS NOT NULL ORDER BY made DESC, id";
        let mut s = self.db.prepare(q).map_err(err)?;
        let f = |r: &Row| {
            let id: Id = r.get(0)?;
            let moved = self.moved(&id);
            Ok(Coming {
                id,
                link: r.get(1)?,
                cap: r.get(2)?,
                made: r.get(3)?,
                name: name_in(&r.get::<_, Vec<u8>>(4)?),
                len: r.get(5)?,
                have: moved.unwrap_or(0).max(r.get(6)?),
                accepted: r.get(7)?,
                moving: moved.is_some(),
            })
        };
        let v = s.query_map([], f).map_err(err)?.collect::<Result<_, _>>().map_err(err)?;
        Ok(v)
    }

    /// The person's answer about a file. Yes fails with `room` if there is none.
    pub fn answer(&self, link: i64, id: &Id, yes: bool) -> Res<()> {
        let at = params![link, id];
        let q = "SELECT len FROM coming WHERE link=? AND id=? AND yes=0";
        let len: u64 = self.db.query_row(q, at, |r| r.get(0)).optional().map_err(err)?.ok_or("gone")?;
        if yes {
            if self.room()?.0 < len {
                return Err("room".into());
            }
            self.db.execute("UPDATE coming SET yes=1 WHERE link=? AND id=?", at).map_err(err)?;
            return Ok(());
        }
        self.refuse(link, id)
    }

    /// Stops a file that was accepted or is asked about. The sender is told.
    pub fn refuse(&self, link: i64, id: &Id) -> Res<()> {
        let at = params![link, id];
        let t = self.db.unchecked_transaction().map_err(err)?;
        let q = "INSERT OR IGNORE INTO declined SELECT link,id,cap,0 FROM coming WHERE link=? AND id=?";
        t.execute(q, at).map_err(err)?;
        t.execute("DELETE FROM coming WHERE link=? AND id=?", at).map_err(err)?;
        t.commit().map_err(err)?;
        self.sweep();
        Ok(())
    }

    pub fn waiting(&self, link: i64) -> Res<u32> {
        let q = "SELECT count(*) FROM outbox WHERE link=? AND state='waiting'";
        self.db.query_row(q, [link], |r| r.get(0)).map_err(err)
    }

    /// Is there anything to do with this link: to confirm, to send, or to go on fetching?
    pub fn has_work(&self, link: i64) -> Res<bool> {
        let q = "SELECT EXISTS(SELECT 1 FROM link WHERE id=?1 AND active=0)
            OR EXISTS(SELECT 1 FROM outbox JOIN switch USING(link,cap) WHERE link=?1 AND state='waiting' AND is_on
                AND NOT later AND NOT form)
            OR EXISTS(SELECT 1 FROM coming JOIN switch USING(link,cap) WHERE link=?1 AND is_on AND yes AND NOT form)
            OR EXISTS(SELECT 1 FROM declined JOIN switch USING(link,cap) WHERE link=?1 AND is_on AND NOT told)";
        if self.db.query_row(q, [link], |r| r.get(0)).map_err(err)? {
            return Ok(true);
        }
        // the other side hasn't heard which kinds are on here
        let said: Option<String> =
            self.db.query_row("SELECT said FROM link WHERE id=?", [link], |r| r.get(0)).optional().map_err(err)?;
        if said.is_some_and(|s| self.kinds_on(link).is_ok_and(|k| k != s)) {
            return Ok(true);
        }
        // proposals only while the other side takes them, answers always
        let mut s = self
            .db
            .prepare("SELECT DISTINCT cap,major,re IS NOT NULL FROM outbox WHERE link=? AND form AND state='waiting'")
            .map_err(err)?;
        let v = s.query_map([link], |r| Ok((r.get::<_, String>(0)?, r.get::<_, u64>(1)?, r.get::<_, bool>(2)?)));
        for x in v.map_err(err)? {
            let (cap, major, answer) = x.map_err(err)?;
            if self.cap(&cap, major).is_some() && (answer || self.takes_there(link, &cap, major)?) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Newest first.
    pub fn outbox(&self) -> Res<Vec<Sent>> {
        let q = "SELECT id,link,cap,made,state,about,len,why,later FROM outbox WHERE NOT form ORDER BY rowid DESC";
        let mut s = self.db.prepare(q).map_err(err)?;
        let f = |r: &Row| {
            let (id, state): (Id, String) = (r.get(0)?, r.get(4)?);
            Ok(Sent {
                id,
                link: r.get(1)?,
                cap: r.get(2)?,
                made: r.get(3)?,
                name: r.get::<_, Option<Vec<u8>>>(5)?.map(|a| name_in(&a)),
                len: r.get(6)?,
                why: r.get(7)?,
                asked: r.get::<_, bool>(8)? && state == "waiting",
                moved: self.moved(&id).filter(|_| state == "waiting"),
                state,
            })
        };
        let v = s.query_map([], f).map_err(err)?.collect::<Result<_, _>>().map_err(err)?;
        Ok(v)
    }

    pub fn withdraw(&self, id: &Id) -> Res<()> {
        self.db.execute("DELETE FROM outbox WHERE id=? AND NOT form", [id]).map_err(err)?;
        self.sweep();
        Ok(())
    }

    /// Forgets how messages went, all or those older than a week.
    pub fn forget_outcomes(&self, all: bool) -> Res<()> {
        let before = if all { i64::MAX } else { now() - 7 * DAY };
        self.db.execute("DELETE FROM outbox WHERE state<>'waiting' AND made<?", [before]).map_err(err)?;
        Ok(())
    }

    /// So many seconds have passed. True if a message ended.
    pub fn age(&self, secs: u64) -> Res<bool> {
        let t = self.db.unchecked_transaction().map_err(err)?;
        t.execute("UPDATE outbox SET left=left-? WHERE state='waiting'", [secs as i64]).map_err(err)?;
        let p = self.age_proposals(&t, secs)?;
        let q = "UPDATE outbox SET state='ended', body=NULL, made=? WHERE state='waiting' AND left<=0";
        let n = t.execute(q, [now()]).map_err(err)?;
        t.commit().map_err(err)?;
        if n > 0 {
            self.sweep();
        }
        Ok(p || n > 0)
    }

    // ---- received ----

    /// Newest first.
    pub fn inbox(&self) -> Res<Vec<Received>> {
        let mut s = self.db.prepare("SELECT id,link,cap,made,seen,len FROM inbox ORDER BY rowid DESC").map_err(err)?;
        let f = |r: &Row| {
            let (id, link, cap) = (r.get(0)?, r.get(1)?, r.get(2)?);
            Ok(Received { id, link, cap, made: r.get(3)?, seen: r.get(4)?, len: r.get(5)? })
        };
        let v = s.query_map([], f).map_err(err)?.collect::<Result<_, _>>().map_err(err)?;
        Ok(v)
    }
    // An id is the sender's to choose, so what is received is named by link and id together.
    /// Of a file, this is where it went.
    pub fn content(&self, link: i64, id: &Id) -> Res<Option<Vec<u8>>> {
        let q = "SELECT body FROM inbox WHERE link=? AND id=?";
        self.db.query_row(q, params![link, id], |r| r.get(0)).optional().map_err(err)
    }
    pub fn mark_seen(&self, link: i64, id: &Id) -> Res<()> {
        self.db.execute("UPDATE inbox SET seen=1 WHERE link=? AND id=?", params![link, id]).map_err(err)?;
        Ok(())
    }
    pub fn delete(&self, link: i64, id: &Id) -> Res<()> {
        self.db.execute("DELETE FROM inbox WHERE link=? AND id=?", params![link, id]).map_err(err)?;
        Ok(())
    }

    /// For tests: rows that only a broken transfer leaves.
    pub fn leftovers(&self) -> u32 {
        let q = "SELECT (SELECT count(*) FROM coming)+(SELECT count(*) FROM part)";
        self.db.query_row(q, [], |r| r.get(0)).unwrap_or(u32::MAX)
    }
    /// For tests: ids that are remembered so that nothing appears twice.
    pub fn remembered(&self) -> u32 {
        self.db.query_row("SELECT count(*) FROM stored", [], |r| r.get(0)).unwrap_or(u32::MAX)
    }
}

/// The name in what a sender says about a file.
pub(crate) fn name_in(about: &[u8]) -> String {
    let v = Value::read(about);
    files::clean_name(v.as_ref().ok().and_then(|v| v.text("name").ok()).unwrap_or_default())
}

/// A name for an id in a file, a log or the app's contract.
pub fn id_name(link: i64, id: &Id) -> String {
    format!("{link}-{}", hex(id))
}
