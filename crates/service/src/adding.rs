// SPDX-License-Identifier: GPL-2.0-or-later
//! "Add someone" (section 4), from opening the page to the confirmed link. The keys of the comparison
//! are here; the outside process only carries messages.

use crate::{outside, Ev};
use circles_core::link::{Attempt, Msg, Peer};
use circles_core::{err, hex, unhex, Res};
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Child, ChildStdin};
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

const UNUSED: Duration = Duration::from_secs(300);
const ATTEMPT: Duration = Duration::from_secs(120);

struct Ask {
    conn: u32,
    attempt: Attempt,
}

enum Stage {
    Looking,
    /// picked; nothing heard yet
    Calling(String),
    /// from `start` on; `bool`: this side picked
    Linking(u32, Box<Attempt>),
    Confirm(Peer),
    Failed(&'static str),
}

pub struct Adding {
    me: Peer,
    child: Child,
    to: Option<ChildStdin>,
    /// Tells the lines of this process from those of one before.
    pub run: u64,
    opened: Instant,
    used: Instant,
    began: Instant,
    found: Vec<(u32, String)>,
    asks: Vec<Ask>,
    hashes: Vec<(u32, [u8; 32])>,
    stage: Stage,
}

impl Adding {
    pub fn open(me: Peer, run: u64, ev: Sender<Ev>) -> Res<Adding> {
        let mut child = outside::start("link")?;
        let mut to = child.stdin.take().ok_or("no pipe")?;
        writeln!(to, "name {}", hex(me.name.as_bytes())).map_err(err)?;
        let o = BufReader::new(child.stdout.take().ok_or("no pipe")?);
        std::thread::spawn(move || {
            for l in o.take(1 << 22).lines().map_while(Result::ok) {
                if ev.send(Ev::Outside(run, l)).is_err() {
                    return;
                }
            }
            let _ = ev.send(Ev::Outside(run, "ended".into()));
        });
        let now = Instant::now();
        Ok(Adding {
            me,
            child,
            to: Some(to),
            run,
            opened: now,
            used: now,
            began: now,
            found: vec![],
            asks: vec![],
            hashes: vec![],
            stage: Stage::Looking,
        })
    }

    fn say(&mut self, l: String) {
        if let Some(t) = &mut self.to {
            let _ = writeln!(t, "{l}");
        }
    }
    fn send(&mut self, conn: u32, m: &Msg) {
        self.say(format!("out {conn} {}", hex(&m.pack())));
    }

    /// The end of this attempt. The process goes with it; the next try gets a new one.
    fn fail(&mut self, why: &'static str) {
        self.stage = Stage::Failed(why);
        self.to = None;
        self.found.clear();
        self.asks.clear();
    }

    pub fn state(&self) -> Value {
        match &self.stage {
            Stage::Looking => {
                let found: Vec<_> = self.found.iter().map(|(i, n)| json!({"id": i.to_string(), "name": n})).collect();
                let asks: Vec<_> =
                    self.asks.iter().map(|a| json!({"id": a.conn.to_string(), "name": a.attempt.name()})).collect();
                let secs = self.opened.elapsed().as_secs();
                json!({"stage": "looking", "name": self.me.name, "found": found, "asks": asks, "secs": secs})
            }
            Stage::Calling(n) => json!({"stage": "asking", "name": n}),
            Stage::Linking(_, a) if a.pictures().is_none() => json!({"stage": "asking", "name": a.name()}),
            Stage::Linking(_, a) if a.may_choose() => json!({"stage": "tap", "name": a.name(), "grid": a.grid()}),
            Stage::Linking(_, a) => json!({"stage": "show", "name": a.name(), "pictures": a.pictures()}),
            Stage::Confirm(p) => json!({"stage": "confirm", "name": p.name}),
            Stage::Failed(why) => json!({"stage": "failed", "why": why}),
        }
    }

    /// True if the page closes by itself.
    pub fn tick(&mut self) -> bool {
        let trying = matches!(self.stage, Stage::Calling(_) | Stage::Linking(..));
        if trying && self.began.elapsed() > ATTEMPT {
            self.fail("time");
        }
        self.used.elapsed() > UNUSED
    }

    // ---- the person ----

    pub fn pick(&mut self, id: u32) -> Res<()> {
        let Stage::Looking = self.stage else { return Err("not now".into()) };
        let name = self.found.iter().find(|f| f.0 == id).ok_or("gone")?.1.clone();
        (self.used, self.began) = (Instant::now(), Instant::now());
        self.stage = Stage::Calling(name);
        self.say(format!("pick {id}"));
        Ok(())
    }

    pub fn accept(&mut self, conn: u32) -> Res<()> {
        if !matches!(self.stage, Stage::Looking) {
            return Err("not now".into());
        }
        let i = self.asks.iter().position(|a| a.conn == conn).ok_or("gone")?;
        let a = self.asks.remove(i);
        self.take(a)
    }

    fn take(&mut self, mut a: Ask) -> Res<()> {
        (self.used, self.began) = (Instant::now(), Instant::now());
        for o in std::mem::take(&mut self.asks) {
            self.say(format!("close {}", o.conn));
        }
        let m = a.attempt.accept()?;
        self.send(a.conn, &m);
        self.stage = Stage::Linking(a.conn, Box::new(a.attempt));
        Ok(())
    }

    pub fn decline(&mut self, conn: u32) {
        self.used = Instant::now();
        self.asks.retain(|a| a.conn != conn);
        self.say(format!("close {conn}"));
    }

    pub fn tap(&mut self, taps: &[u8]) -> Res<()> {
        self.used = Instant::now();
        let Stage::Linking(conn, a) = &mut self.stage else { return Err("not now".into()) };
        let conn = *conn;
        match a.choose(taps) {
            Ok(m) => {
                self.send(conn, &m);
                self.finished();
                Ok(())
            }
            Err(_) => {
                self.fail("pictures");
                Ok(())
            }
        }
    }

    pub fn missing(&mut self) {
        if let Stage::Linking(..) = self.stage {
            self.used = Instant::now();
            self.fail("pictures");
        }
    }

    fn finished(&mut self) {
        if let Stage::Linking(_, a) = &self.stage {
            if let Some(p) = a.peer() {
                self.stage = Stage::Confirm(p.clone());
            }
        }
    }

    /// Whom the person is about to confirm, and when the attempt's time started.
    pub fn confirming(&self) -> Option<&Peer> {
        match &self.stage {
            Stage::Confirm(p) => Some(p),
            _ => None,
        }
    }
    pub fn same(&mut self) {
        self.fail("same");
    }

    // ---- the outside process ----

    pub fn heard(&mut self, l: &str) {
        let mut w = l.split(' ');
        let (what, id, rest) = (w.next().unwrap_or(""), w.next().and_then(|i| i.parse::<u32>().ok()), w.next());
        let r = match (what, id, rest) {
            ("ended", ..) => {
                if !matches!(self.stage, Stage::Confirm(_) | Stage::Failed(_)) {
                    self.fail("network");
                }
                Ok(())
            }
            ("found", Some(id), Some(n)) => self.was_found(id, n),
            ("lost", Some(id), _) => {
                self.found.retain(|f| f.0 != id);
                Ok(())
            }
            ("open", Some(id), Some(h)) => self.was_opened(id, h),
            ("in", Some(id), Some(m)) => unhex(m).and_then(|b| Msg::unpack(&b)).and_then(|m| self.message(id, m)),
            ("closed", Some(id), _) => {
                self.asks.retain(|a| a.conn != id);
                let ours = match &self.stage {
                    Stage::Calling(_) => id == 0,
                    Stage::Linking(c, _) => *c == id,
                    _ => false,
                };
                if ours {
                    self.fail("network");
                }
                Ok(())
            }
            _ => Err("bad line".into()),
        };
        if let Err(e) = r {
            eprintln!("linking: {e}");
        }
    }

    fn was_found(&mut self, id: u32, n: &str) -> Res<()> {
        let n = String::from_utf8(unhex(n)?).map_err(err)?;
        if !circles_core::link::good_name(&n) || self.found.len() >= 64 {
            return Err("bad name".into());
        }
        self.found.push((id, n));
        Ok(())
    }

    fn was_opened(&mut self, id: u32, h: &str) -> Res<()> {
        let h: [u8; 32] = unhex(h)?.try_into().map_err(|_| "bad hash")?;
        if id != 0 {
            self.hashes.retain(|x| x.0 != id);
            self.hashes.push((id, h));
            if self.hashes.len() > 100 {
                self.hashes.remove(0);
            }
            return Ok(());
        }
        let Stage::Calling(name) = &self.stage else { return Err("nobody was picked".into()) };
        let (a, m) = Attempt::first(self.me.clone(), h, name)?;
        self.stage = Stage::Linking(0, Box::new(a));
        self.send(0, &m);
        // they may have picked us at the same moment
        if let Some(i) = self.crossed() {
            let a = self.asks.remove(i);
            self.say("close 0".into());
            return self.take(a);
        }
        Ok(())
    }

    /// Both picked each other, so both said yes already. The attempt with the lower number goes on:
    /// the index of theirs, if it is that one. By name only, which decides nothing but the order:
    /// the pictures are compared all the same.
    fn crossed(&self) -> Option<usize> {
        let Stage::Linking(0, mine) = &self.stage else { return None };
        if mine.pictures().is_some() {
            return None;
        }
        self.asks.iter().position(|a| a.attempt.name() == mine.name() && a.attempt.id < mine.id)
    }

    fn message(&mut self, id: u32, m: Msg) -> Res<()> {
        if let Stage::Linking(conn, a) = &mut self.stage {
            if *conn == id {
                match a.read(m) {
                    Ok(Some(m)) => self.send(id, &m),
                    Ok(None) => {}
                    Err(e) => {
                        self.fail("network");
                        return Err(e);
                    }
                }
                self.finished();
                return Ok(());
            }
        }
        let i = self.hashes.iter().position(|h| h.0 == id).ok_or("not open")?;
        let (_, hash) = self.hashes.remove(i);
        let attempt = Attempt::second(self.me.clone(), hash, &m)?;
        self.asks.push(Ask { conn: id, attempt });
        if let Some(i) = self.crossed() {
            let a = self.asks.remove(i);
            self.say("close 0".into());
            self.take(a)?;
        }
        Ok(())
    }
}

impl Drop for Adding {
    /// What was said last still goes out: the process reads to the end of its input.
    fn drop(&mut self) {
        self.to = None;
        for _ in 0..50 {
            if !matches!(self.child.try_wait(), Ok(None)) {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
