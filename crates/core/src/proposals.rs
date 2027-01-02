// SPDX-License-Identifier: GPL-2.0-or-later
//! Proposals (docs/proposals.md): a linked person proposes something, and nothing is done before the
//! other one accepts. What a kind means is the declaration's business: this knows fields, states and
//! the order in which things are written down. Nothing here runs a program.

use crate::cbor::Value;
use crate::store::{now, Id, Store, DAY};
use crate::{err, random, Res};
use rusqlite::{params, OptionalExtension, Row, Transaction};
use std::collections::{BTreeMap, HashSet};

/// The most that the fields of one proposal take, encoded. The rest of a message is small.
const FIELDS: usize = 16_000;
/// The size a capability of this sort takes.
pub const MOST: u64 = 16_384;
/// Open ones that one link, and all together, can have here.
const OPEN_OF_ONE: u32 = 20;
const OPEN_IN_ALL: u32 = 100;
/// What is over is kept as long as a late answer can come: the other side's end, and 30 days under way.
const KEEP: i64 = 45 * DAY;
const WEEK: i64 = 7 * DAY;
/// What JSON can hold exactly.
const LARGEST: i64 = 1 << 53;

#[derive(Clone, Debug, PartialEq)]
pub enum What {
    Text { max: u32 },
    Day,
    Moment,
    DayOrMoment,
    Number { min: i64, max: i64 },
    YesNo,
    Choice(Vec<String>),
}

#[derive(Clone, Debug)]
pub struct Field {
    pub name: String,
    pub what: What,
    pub required: bool,
}

/// What can be proposed, as the declaration of an installed app has it.
#[derive(Clone, Debug)]
pub struct Kind {
    pub fields: Vec<Field>,
    /// how long one stays open after it has arrived
    pub days: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Filled {
    Text(String),
    Number(i64),
    YesNo(bool),
}
pub type Fields = BTreeMap<String, Filled>;

/// One line, and none of it turns the text around.
pub fn plain(s: &str) -> bool {
    !s.chars().any(|c| {
        c.is_control()
            || matches!(c, '\u{61c}' | '\u{200e}' | '\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
    })
}

/// `2027-01-05`
fn is_day(s: &str) -> bool {
    let b = s.as_bytes();
    let digits = |r: std::ops::Range<usize>| b[r].iter().all(u8::is_ascii_digit);
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' || !(digits(0..4) && digits(5..7) && digits(8..10)) {
        return false;
    }
    let n = |r: std::ops::Range<usize>| s[r].parse::<u32>().unwrap_or(0);
    let (y, m, d) = (n(0..4), n(5..7), n(8..10));
    let leap = y % 4 == 0 && (y % 100 != 0 || y % 400 == 0);
    let last = match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => 28 + leap as u32,
        _ => 0,
    };
    (1971..9000).contains(&y) && (1..=last).contains(&d)
}

/// `2027-01-05T10:30+01:00`
fn is_moment(s: &str) -> bool {
    let b = s.as_bytes();
    if b.len() != 22 || !s.is_ascii() || !is_day(&s[..10]) || b[10] != b'T' || !matches!(b[16], b'+' | b'-') {
        return false;
    }
    let time = |t: &str, most: u32| {
        let b = t.as_bytes();
        let n =
            |i: usize| (b[i].is_ascii_digit() && b[i + 1].is_ascii_digit()).then(|| t[i..i + 2].parse().unwrap_or(99));
        b[2] == b':' && n(0).is_some_and(|h: u32| h <= most) && n(3).is_some_and(|m| m < 60)
    };
    time(&s[11..16], 23) && time(&s[17..], 14)
}

impl What {
    fn takes(&self, v: &Filled) -> bool {
        match (self, v) {
            (What::Text { max }, Filled::Text(s)) => {
                !s.trim().is_empty() && plain(s) && s.chars().count() <= *max as usize
            }
            (What::Day, Filled::Text(s)) => is_day(s),
            (What::Moment, Filled::Text(s)) => is_moment(s),
            (What::DayOrMoment, Filled::Text(s)) => is_day(s) || is_moment(s),
            (What::Number { min, max }, Filled::Number(n)) => {
                (*min..=*max).contains(n) && (-LARGEST..=LARGEST).contains(n)
            }
            (What::YesNo, Filled::YesNo(_)) => true,
            (What::Choice(c), Filled::Text(s)) => c.contains(s),
            _ => false,
        }
    }
}

/// As it is sent and kept: numbers are text, since the protocol's encoding has no negative ones.
fn encode(f: &Fields) -> Value {
    let one = |v: &Filled| match v {
        Filled::Text(s) => Value::Text(s.clone()),
        Filled::Number(n) => Value::Text(n.to_string()),
        Filled::YesNo(b) => Value::Bool(*b),
    };
    Value::Map(f.iter().map(|(k, v)| (k.clone(), one(v))).collect())
}

fn bytes(v: &Value) -> Vec<u8> {
    let mut b = vec![];
    v.write(&mut b);
    b
}

impl Kind {
    /// Nothing is repaired: what doesn't fit is refused.
    pub fn check(&self, f: &Fields) -> Res<()> {
        for (k, v) in f {
            let d = self.fields.iter().find(|d| d.name == *k).ok_or("no such field")?;
            if !d.what.takes(v) {
                return Err(format!("bad {k}"));
            }
        }
        if let Some(d) = self.fields.iter().find(|d| d.required && !f.contains_key(&d.name)) {
            return Err(format!("no {}", d.name));
        }
        if bytes(&encode(f)).len() > FIELDS {
            return Err("size".into());
        }
        Ok(())
    }

    fn decode(&self, v: &Value) -> Res<Fields> {
        let Value::Map(m) = v else { return Err("bad fields".into()) };
        let mut f = Fields::new();
        for (k, v) in m {
            let number = self.fields.iter().any(|d| d.name == *k && matches!(d.what, What::Number { .. }));
            let v = match v {
                Value::Text(s) if number => {
                    let n: i64 = s.parse().map_err(|_| "bad number")?;
                    if n.to_string() != *s {
                        return Err("bad number".into());
                    }
                    Filled::Number(n)
                }
                Value::Text(s) => Filled::Text(s.clone()),
                Value::Bool(b) => Filled::YesNo(*b),
                _ => return Err("bad fields".into()),
            };
            f.insert(k.clone(), v);
        }
        self.check(&f)?;
        Ok(f)
    }
}

fn reply(word: &str, fields: Option<&Fields>) -> Vec<u8> {
    let mut m = vec![("reply".to_string(), Value::Text(word.into()))];
    m.extend(fields.map(|f| ("fields".to_string(), encode(f))));
    bytes(&Value::Map(m))
}

/// Ours: `waiting`, `open`, `withdrawing`, `accepted`, `declined`, `withdrawn`, `ended`, `refused`.
/// Theirs: `open`, `away`, `doing`, `done`. Everything else that can become of theirs is that it is gone.
#[derive(Clone, Debug)]
pub struct Proposal {
    pub id: Id,
    pub link: i64,
    pub mine: bool,
    pub cap: String,
    /// when it got here, or how it is now
    pub made: i64,
    pub state: String,
    pub seen: bool,
    pub fields: Fields,
    /// as it was accepted
    pub given: Option<Fields>,
    /// of `done`: does the sender know? `waiting`, `told` or `not`
    pub told: Option<String>,
    /// of `refused` the protocol's word; of `open`, after a try: `stale` or `failed`
    pub why: Option<String>,
    /// what the app said about it
    pub note: Option<String>,
    /// the sender took it back, but it was accepted already
    pub withdrawn: bool,
    /// the same for every try, so that the app does it once
    pub mark: [u8; 16],
    pub plan: Option<String>,
}

pub(crate) enum Arrived {
    /// it doesn't fit the declaration
    Unfit,
    Proposal,
    Reply,
}

const COLUMNS: &str = "id,link,mine,cap,made,state,seen,fields,given,told,why,note,withdrawn,mark,plan";

impl Store {
    pub fn kind(&self, cap: &str) -> Option<&Kind> {
        self.caps.iter().find(|c| c.id == cap).and_then(|c| c.kind.as_ref())
    }

    fn proposal_row(&self, r: &Row) -> rusqlite::Result<Option<Proposal>> {
        let cap: String = r.get(3)?;
        let Some(k) = self.kind(&cap) else { return Ok(None) };
        let read = |b: Vec<u8>| Value::read(&b).and_then(|v| k.decode(&v)).ok();
        // an update of the app may take other fields than the ones that are kept
        let Some(fields) = read(r.get(7)?) else { return Ok(None) };
        Ok(Some(Proposal {
            id: r.get(0)?,
            link: r.get(1)?,
            mine: r.get(2)?,
            cap,
            made: r.get(4)?,
            state: r.get(5)?,
            seen: r.get(6)?,
            fields,
            given: r.get::<_, Option<Vec<u8>>>(8)?.and_then(read),
            told: r.get(9)?,
            why: r.get(10)?,
            note: r.get(11)?,
            withdrawn: r.get(12)?,
            mark: r.get(13)?,
            plan: r.get(14)?,
        }))
    }

    fn proposals_where(&self, q: &str, p: impl rusqlite::Params) -> Res<Vec<Proposal>> {
        let mut s = self.db.prepare(&format!("SELECT {COLUMNS} FROM proposal WHERE {q}")).map_err(err)?;
        let v = s.query_map(p, |r| self.proposal_row(r)).map_err(err)?;
        let v: Vec<Option<Proposal>> = v.collect::<Result<_, _>>().map_err(err)?;
        Ok(v.into_iter().flatten().collect())
    }

    /// For the person, newest first.
    pub fn proposals(&self) -> Res<Vec<Proposal>> {
        self.proposals_where("NOT hidden ORDER BY made DESC, rowid DESC", [])
    }

    pub fn proposal(&self, link: i64, id: &Id, mine: bool) -> Res<Option<Proposal>> {
        Ok(self.proposals_where("link=? AND id=? AND mine=?", params![link, id, mine])?.pop())
    }

    /// Accepted, and the app hasn't said how it went.
    pub fn doing(&self) -> Res<Vec<Proposal>> {
        self.proposals_where("NOT mine AND state='doing' ORDER BY rowid", [])
    }

    /// The kinds the other person switched on for us, as far as we know, and that are installed here too.
    pub fn can_propose(&self, link: i64) -> Res<Vec<String>> {
        let mut v = vec![];
        for c in self.caps.iter().filter(|c| c.kind.is_some()) {
            if self.takes_there(link, &c.id, c.major)? {
                v.push(c.id.clone());
            }
        }
        Ok(v)
    }

    pub(crate) fn takes_there(&self, link: i64, cap: &str, major: u64) -> Res<bool> {
        let q = "SELECT EXISTS(SELECT 1 FROM theirs WHERE link=? AND cap=? AND major=?)";
        self.db.query_row(q, params![link, cap, major], |r| r.get(0)).map_err(err)
    }

    /// Written only if it is something new, since each conversation begins with it.
    pub(crate) fn heard_theirs(&self, link: i64, now: &HashSet<(String, u64)>) -> Res<()> {
        let before: HashSet<(String, u64)> = {
            let mut s = self.db.prepare("SELECT cap,major FROM theirs WHERE link=?").map_err(err)?;
            let v = s.query_map([link], |r| Ok((r.get(0)?, r.get(1)?))).map_err(err)?;
            v.collect::<Result<_, _>>().map_err(err)?
        };
        if before == *now {
            return Ok(());
        }
        let t = self.db.unchecked_transaction().map_err(err)?;
        t.execute("DELETE FROM theirs WHERE link=?", [link]).map_err(err)?;
        for (c, m) in now {
            t.execute("INSERT INTO theirs VALUES(?,?,?)", params![link, c, m]).map_err(err)?;
        }
        t.commit().map_err(err)
    }

    /// The kinds that are switched on for this link, in one text: whether the other side has heard it.
    pub(crate) fn kinds_on(&self, link: i64) -> Res<String> {
        let mut v = vec![];
        for c in self.caps.iter().filter(|c| c.kind.is_some()) {
            if self.is_on(link, &c.id)? {
                v.push(format!("{}/{}", c.id, c.major));
            }
        }
        v.sort();
        Ok(v.join(" "))
    }

    pub(crate) fn said(&self, link: i64, what: &str) -> Res<()> {
        let q = "UPDATE link SET said=?2 WHERE id=?1 AND said<>?2";
        self.db.execute(q, params![link, what]).map_err(err)?;
        Ok(())
    }

    /// Is there something of this kind that can still get an answer, or is an answer under way? Only
    /// then does the other side hear that it is installed here.
    pub(crate) fn speaks(&self, link: i64, cap: &str) -> Res<bool> {
        let q = "SELECT EXISTS(SELECT 1 FROM proposal WHERE link=?1 AND cap=?2 AND mine
                AND state IN ('waiting','open','withdrawing','withdrawn','ended'))
            OR EXISTS(SELECT 1 FROM outbox WHERE link=?1 AND cap=?2 AND state='waiting')";
        self.db.query_row(q, params![link, cap], |r| r.get(0)).map_err(err)
    }

    /// No room for one more from this link? What is on its way counts.
    pub(crate) fn too_many_open(&self, link: i64) -> Res<bool> {
        let q = "SELECT count(*) FILTER (WHERE link=?), count(*) FROM (
            SELECT link FROM proposal WHERE NOT mine AND state IN ('open','away','doing')
            UNION ALL SELECT link FROM coming WHERE form AND re IS NULL)";
        let (one, all): (u32, u32) = self.db.query_row(q, [link], |r| Ok((r.get(0)?, r.get(1)?))).map_err(err)?;
        Ok(one >= OPEN_OF_ONE || all >= OPEN_IN_ALL)
    }

    // ---- the one who proposes ----

    pub fn propose(&self, link: i64, cap: &str, fields: &Fields) -> Res<Id> {
        let k = self.kind(cap).ok_or("no such kind")?;
        k.check(fields)?;
        if !self.can_propose(link)?.iter().any(|c| c == cap) {
            return Err("off".into());
        }
        let q = "SELECT count(*) FROM proposal WHERE link=? AND mine AND state IN ('waiting','open','withdrawing')";
        if self.db.query_row(q, [link], |r| r.get::<_, u32>(0)).map_err(err)? >= OPEN_OF_ONE {
            return Err("too-many".into());
        }
        let id: Id = random();
        let t = self.db.unchecked_transaction().map_err(err)?;
        let body = bytes(&Value::Map(vec![("fields".into(), encode(fields))]));
        self.put_message(id, link, cap, &body, None)?;
        let q = "INSERT INTO proposal(id,link,mine,cap,made,left,fields,state,seen,mark) VALUES(?,?,1,?,?,?,?,'waiting',1,?)";
        t.execute(q, params![id, link, cap, now(), KEEP, bytes(&encode(fields)), random::<16>()]).map_err(err)?;
        self.step()?;
        t.commit().map_err(err)?;
        Ok(id)
    }

    /// If the other device can't know of it, it is gone at once.
    pub fn take_back(&self, link: i64, id: &Id) -> Res<()> {
        let p = self.proposal(link, id, true)?.filter(|p| matches!(&*p.state, "waiting" | "open")).ok_or("gone")?;
        let t = self.db.unchecked_transaction().map_err(err)?;
        let at = params![link, id];
        let q = "SELECT offered FROM outbox WHERE link=? AND id=?";
        let offered: Option<bool> = t.query_row(q, at, |r| r.get(0)).optional().map_err(err)?;
        t.execute("DELETE FROM outbox WHERE link=? AND id=?", at).map_err(err)?;
        if offered == Some(false) {
            t.execute("DELETE FROM proposal WHERE link=? AND id=? AND mine", at).map_err(err)?;
        } else {
            let r: Id = random();
            self.put_message(r, link, &p.cap, &reply("withdrawn", None), Some(id))?;
            let q = "UPDATE proposal SET state='withdrawing', made=?, reply=? WHERE link=? AND id=? AND mine";
            t.execute(q, params![now(), r, link, id]).map_err(err)?;
        }
        self.step()?;
        t.commit().map_err(err)
    }

    // ---- the one who decides ----

    pub fn see(&self, link: i64, id: &Id) -> Res<()> {
        let q = "UPDATE proposal SET seen=1 WHERE link=? AND id=? AND NOT mine";
        self.db.execute(q, params![link, id]).map_err(err)?;
        Ok(())
    }

    /// Away from the list without an answer, or back.
    pub fn put_away(&self, link: i64, id: &Id, away: bool) -> Res<()> {
        let (from, to) = if away { ("open", "away") } else { ("away", "open") };
        let q = "UPDATE proposal SET state=? WHERE link=? AND id=? AND NOT mine AND state=?";
        self.one(self.db.execute(q, params![to, link, id, from]))
    }

    fn one(&self, r: rusqlite::Result<usize>) -> Res<()> {
        if r.map_err(err)? == 0 {
            return Err("gone".into());
        }
        Ok(())
    }

    pub fn decline(&self, link: i64, id: &Id) -> Res<()> {
        let p = self.proposal(link, id, false)?.filter(|p| matches!(&*p.state, "open" | "away")).ok_or("gone")?;
        let t = self.db.unchecked_transaction().map_err(err)?;
        t.execute("DELETE FROM proposal WHERE link=? AND id=? AND NOT mine", params![link, id]).map_err(err)?;
        self.put_message(random(), link, &p.cap, &reply("declined", None), Some(id))?;
        self.step()?;
        t.commit().map_err(err)
    }

    /// Writes down that the person accepted, and what. Only then may the app be asked to do it.
    pub fn accept(&self, link: i64, id: &Id, fields: &Fields, plan: &str) -> Res<()> {
        let p = self.proposal(link, id, false)?.filter(|p| matches!(&*p.state, "open" | "away")).ok_or("gone")?;
        self.kind(&p.cap).ok_or("no such kind")?.check(fields)?;
        self.step()?;
        let q = "UPDATE proposal SET state='doing', given=?, plan=?, why=NULL, note=NULL, seen=1
            WHERE link=? AND id=? AND NOT mine";
        self.one(self.db.execute(q, params![bytes(&encode(fields)), plan, link, id]))?;
        self.step()
    }

    /// The app has done it. The answer goes out with the same stroke. If the link is gone by now, there is
    /// nobody to tell.
    pub fn done(&self, link: i64, id: &Id) -> Res<()> {
        let Some(p) = self.proposal(link, id, false)?.filter(|p| p.state == "doing") else { return Ok(()) };
        self.step()?;
        let t = self.db.unchecked_transaction().map_err(err)?;
        let r: Id = random();
        // a full outbox doesn't undo what was done
        let sent = self.put_message(r, link, &p.cap, &reply("accepted", p.given.as_ref()), Some(id)).is_ok();
        let q = "UPDATE proposal SET state='done', made=?, left=?, plan=NULL, reply=?, told=?
            WHERE link=? AND id=? AND NOT mine";
        t.execute(q, params![now(), KEEP, r, if sent { "waiting" } else { "not" }, link, id]).map_err(err)?;
        self.step()?;
        t.commit().map_err(err)?;
        self.step()
    }

    /// The app is sure that nothing was done: it is open again, unless the sender has taken it back.
    pub fn not_done(&self, link: i64, id: &Id, why: &str, note: &str) -> Res<()> {
        let t = self.db.unchecked_transaction().map_err(err)?;
        let at = params![link, id];
        let now_what = "link=? AND id=? AND NOT mine AND state='doing'";
        t.execute(&format!("DELETE FROM proposal WHERE {now_what} AND withdrawn"), at).map_err(err)?;
        let q = "UPDATE proposal SET state='open', plan=NULL, given=NULL, why=?3, note=?4
            WHERE link=?1 AND id=?2 AND NOT mine AND state='doing'";
        t.execute(q, params![link, id, why, note]).map_err(err)?;
        t.commit().map_err(err)
    }

    /// Off the list. A late answer to one of ours brings it back.
    pub fn hide_proposal(&self, link: i64, id: &Id, mine: bool) -> Res<()> {
        let q = "UPDATE proposal SET hidden=1 WHERE link=? AND id=? AND mine=?
            AND state IN ('accepted','declined','withdrawn','ended','refused','done')";
        self.one(self.db.execute(q, params![link, id, mine]))
    }

    // ---- by themselves ----

    /// Switching a kind off closes what is open. What was accepted stays.
    pub(crate) fn close_kind(&self, link: i64, cap: &str) -> Res<()> {
        let q = "DELETE FROM proposal WHERE link=? AND cap=? AND NOT mine AND state IN ('open','away')";
        self.db.execute(q, params![link, cap]).map_err(err)?;
        Ok(())
    }

    /// One that came, or an answer to one, in the transaction that stores its id. What doesn't belong to
    /// anything here is dropped.
    pub(crate) fn arrived(
        &self,
        t: &Transaction,
        link: i64,
        id: &Id,
        cap: &str,
        re: Option<Id>,
        body: &[u8],
    ) -> Res<Arrived> {
        let Some(k) = self.kind(cap) else { return Ok(Arrived::Unfit) };
        let Ok(v) = Value::read(body) else { return Ok(Arrived::Unfit) };
        let fields = v.get("fields").and_then(|f| k.decode(f));
        let Some(re) = re else {
            let Ok(f) = fields else { return Ok(Arrived::Unfit) };
            let q = "INSERT INTO proposal(id,link,mine,cap,made,left,fields,state,seen,mark) VALUES(?,?,0,?,?,?,?,'open',0,?)
                ON CONFLICT DO NOTHING";
            let left = k.days as i64 * DAY;
            t.execute(q, params![id, link, cap, now(), left, bytes(&encode(&f)), random::<16>()]).map_err(err)?;
            return Ok(Arrived::Proposal);
        };
        let about = params![link, re, cap];
        match (v.text("reply").unwrap_or_default(), fields) {
            ("withdrawn", _) => {
                let q =
                    "DELETE FROM proposal WHERE link=? AND id=? AND cap=? AND NOT mine AND state IN ('open','away')";
                t.execute(q, about).map_err(err)?;
                let q = "UPDATE proposal SET withdrawn=1, hidden=0 WHERE link=? AND id=? AND cap=? AND NOT mine";
                t.execute(q, about).map_err(err)?;
            }
            // the other device decides, so this counts after an end or a withdrawal too
            (word @ ("accepted" | "declined"), f) => {
                let given = f.ok().map(|f| bytes(&encode(&f)));
                if word == "accepted" && given.is_none() {
                    return Ok(Arrived::Unfit);
                }
                let given = given.filter(|_| word == "accepted");
                let q = "UPDATE proposal SET state=?4, given=?5, made=?6, left=?7, hidden=0 WHERE link=?1 AND id=?2
                    AND cap=?3 AND mine AND state IN ('waiting','open','withdrawing','withdrawn','ended')";
                t.execute(q, params![link, re, cap, word, given, now(), KEEP]).map_err(err)?;
            }
            _ => {} // a later version's
        }
        Ok(Arrived::Reply)
    }

    /// One of these messages leaves the outbox. False: it is another capability's.
    pub(crate) fn settled(&self, t: &Transaction, link: i64, id: &Id, how: &str, why: Option<&str>) -> Res<bool> {
        let q = "SELECT cap,re FROM outbox WHERE link=? AND id=? AND form AND state='waiting'";
        let f = |r: &Row| Ok((r.get::<_, String>(0)?, r.get::<_, Option<Id>>(1)?));
        let Some((cap, re)) = t.query_row(q, params![link, id], f).optional().map_err(err)? else { return Ok(false) };
        t.execute("DELETE FROM outbox WHERE link=? AND id=?", params![link, id]).map_err(err)?;
        let there = how == "delivered";
        if re.is_none() {
            let days = self.kind(&cap).map_or(30, |k| k.days) as i64;
            let (state, left) = if there { ("open", days * DAY) } else { (how, KEEP) };
            let q =
                "UPDATE proposal SET state=?, why=?, left=?, made=? WHERE link=? AND id=? AND mine AND state='waiting'";
            t.execute(q, params![state, why, left, now(), link, id]).map_err(err)?;
            return Ok(true);
        }
        let q = "UPDATE proposal SET state=?, left=?, made=? WHERE link=? AND reply=? AND mine AND state='withdrawing'";
        let state = if there { "withdrawn" } else { "ended" };
        t.execute(q, params![state, KEEP, now(), link, id]).map_err(err)?;
        let q = "UPDATE proposal SET told=? WHERE link=? AND reply=? AND NOT mine";
        t.execute(q, params![if there { "told" } else { "not" }, link, id]).map_err(err)?;
        Ok(true)
    }

    /// So many seconds have passed. True if something ended.
    pub(crate) fn age_proposals(&self, t: &Transaction, secs: u64) -> Res<bool> {
        t.execute("UPDATE proposal SET left=left-?", [secs as i64]).map_err(err)?;
        let over: Vec<(i64, Id)> = {
            let mut s =
                t.prepare("SELECT link,id FROM outbox WHERE form AND state='waiting' AND left<=0").map_err(err)?;
            let v = s.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).map_err(err)?;
            v.collect::<Result<_, _>>().map_err(err)?
        };
        for (link, id) in &over {
            self.settled(t, *link, id, "ended", None)?;
        }
        let q = "DELETE FROM proposal WHERE left<=0 AND (CASE WHEN mine
            THEN state IN ('accepted','declined','withdrawn','ended','refused')
            ELSE state IN ('open','away') OR (state='done' AND told<>'waiting') END)
            OR (state='doing' AND left<-?)";
        let n = t.execute(q, [KEEP]).map_err(err)?;
        let q = "UPDATE proposal SET state='ended', left=?, made=? WHERE mine AND state='open' AND left<=0";
        let m = t.execute(q, params![KEEP, now()]).map_err(err)?;
        Ok(n + m + over.len() > 0)
    }

    /// What has been over for a week, or all of it, leaves the list.
    pub fn hide_old_proposals(&self, all: bool) -> Res<()> {
        let before = if all { i64::MAX } else { now() - WEEK };
        let q = "UPDATE proposal SET hidden=1 WHERE NOT hidden AND made<? AND (CASE WHEN mine
            THEN state IN ('accepted','declined','withdrawn','ended','refused') ELSE state='done' AND told<>'waiting' END)";
        self.db.execute(q, [before]).map_err(err)?;
        Ok(())
    }
}
