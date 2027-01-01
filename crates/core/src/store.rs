// SPDX-License-Identifier: GPL-2.0-or-later
//! What an account keeps: its key, its links, what it has sent and what it was sent. Everything
//! that belongs to a link goes with it (section 7).

use crate::{err, hash, hex, link, random, Keys, Res};
use rusqlite::{params, Connection, OptionalExtension, Row};
use std::cell::Cell;
use std::path::Path;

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
    /// switched on for a new link
    pub on: bool,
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
}

#[derive(Clone, Debug)]
pub struct Received {
    pub id: Id,
    pub link: i64,
    pub cap: String,
    pub made: i64,
    pub seen: bool,
}

pub const MOST_WAITING: u32 = 1000;
const DAY: i64 = 86_400;

pub struct Store {
    pub(crate) db: Connection,
    pub(crate) caps: Vec<Cap>,
    /// For tests: after this many steps the "power" fails, until the store is opened again.
    pub fuse: Cell<Option<u32>>,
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
        FOREIGN KEY(link, id) REFERENCES coming ON DELETE CASCADE);
    PRAGMA user_version=1;";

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
        if v > 1 {
            return Err("the store is a newer version's".into());
        }
        db.execute_batch(TABLES).map_err(err)?;
        Ok(Store { db, caps, fuse: Cell::new(None) })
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
        self.db.execute(q, params![link, cap, on]).map_err(err)?;
        Ok(())
    }

    // ---- sending ----

    /// Puts a copy for one link into the outbox. Only then is it sent.
    pub fn send(&self, link: i64, cap: &str, body: &[u8]) -> Res<Id> {
        let c = self.caps.iter().find(|c| c.id == cap).ok_or("no such capability")?;
        if !(c.least..=c.most).contains(&(body.len() as u64)) {
            return Err("size".into());
        }
        if !self.is_on(link, cap)? {
            return Err("off".into());
        }
        if self.waiting(link)? >= MOST_WAITING {
            return Err("full".into());
        }
        let id: Id = random();
        let q = "INSERT INTO outbox VALUES(?,?,?,?,?,?,?,?,'waiting',?)";
        let left = c.days.min(30) as i64 * DAY;
        self.db
            .execute(q, params![id, link, cap, c.major, body.len(), hash(&[body]), left, now(), body])
            .map_err(err)?;
        Ok(id)
    }

    pub fn waiting(&self, link: i64) -> Res<u32> {
        let q = "SELECT count(*) FROM outbox WHERE link=? AND state='waiting'";
        self.db.query_row(q, [link], |r| r.get(0)).map_err(err)
    }

    /// Is there anything to do with this link: to confirm, to send, or to go on fetching?
    pub fn has_work(&self, link: i64) -> Res<bool> {
        let q = "SELECT EXISTS(SELECT 1 FROM link WHERE id=?1 AND active=0)
            OR EXISTS(SELECT 1 FROM outbox JOIN switch USING(link,cap) WHERE link=?1 AND state='waiting' AND is_on)
            OR EXISTS(SELECT 1 FROM coming JOIN switch USING(link,cap) WHERE link=?1 AND is_on)";
        self.db.query_row(q, [link], |r| r.get(0)).map_err(err)
    }

    /// Newest first.
    pub fn outbox(&self) -> Res<Vec<Sent>> {
        let mut s = self.db.prepare("SELECT id,link,cap,made,state FROM outbox ORDER BY rowid DESC").map_err(err)?;
        let f =
            |r: &Row| Ok(Sent { id: r.get(0)?, link: r.get(1)?, cap: r.get(2)?, made: r.get(3)?, state: r.get(4)? });
        let v = s.query_map([], f).map_err(err)?.collect::<Result<_, _>>().map_err(err)?;
        Ok(v)
    }

    pub fn withdraw(&self, id: &Id) -> Res<()> {
        self.db.execute("DELETE FROM outbox WHERE id=?", [id]).map_err(err)?;
        Ok(())
    }

    /// Forgets how messages went, all or those older than a day.
    pub fn forget_outcomes(&self, all: bool) -> Res<()> {
        let before = if all { i64::MAX } else { now() - DAY };
        self.db.execute("DELETE FROM outbox WHERE state<>'waiting' AND made<?", [before]).map_err(err)?;
        Ok(())
    }

    /// So many seconds have passed. True if a message ended.
    pub fn age(&self, secs: u64) -> Res<bool> {
        let t = self.db.unchecked_transaction().map_err(err)?;
        t.execute("UPDATE outbox SET left=left-? WHERE state='waiting'", [secs as i64]).map_err(err)?;
        let q = "UPDATE outbox SET state='ended', body=NULL, made=? WHERE state='waiting' AND left<=0";
        let n = t.execute(q, [now()]).map_err(err)?;
        t.commit().map_err(err)?;
        Ok(n > 0)
    }

    // ---- received ----

    /// Newest first.
    pub fn inbox(&self) -> Res<Vec<Received>> {
        let mut s = self.db.prepare("SELECT id,link,cap,made,seen FROM inbox ORDER BY rowid DESC").map_err(err)?;
        let f =
            |r: &Row| Ok(Received { id: r.get(0)?, link: r.get(1)?, cap: r.get(2)?, made: r.get(3)?, seen: r.get(4)? });
        let v = s.query_map([], f).map_err(err)?.collect::<Result<_, _>>().map_err(err)?;
        Ok(v)
    }
    // An id is the sender's to choose, so what is received is named by link and id together.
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

/// A name for an id in a file, a log or the app's contract.
pub fn id_name(link: i64, id: &Id) -> String {
    format!("{link}-{}", hex(id))
}
