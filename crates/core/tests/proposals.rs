// SPDX-License-Identifier: GPL-2.0-or-later
//! Proposals between two stores (spec 003): every state, whatever is cut off, and no deed without a yes.
use circles_core::cbor::{message, open, Value};
use circles_core::link::Peer;
use circles_core::proposals::{Field, Fields, Filled, Kind, Proposal, What, MOST};
use circles_core::store::{Cap, Id, Ring, Store};
use circles_core::talk::Talk;
use circles_core::{hash, random, Keys, Res};
use std::collections::HashMap;

mod common;
use common::talk;

const CAP: &str = "test.event";
const DAY: u64 = 86_400;

fn kind() -> Kind {
    let f = |name: &str, what, required| Field { name: name.into(), what, required };
    let fields = vec![
        f("title", What::Text { max: 40 }, true),
        f("start", What::DayOrMoment, false),
        f("day", What::Day, false),
        f("at", What::Moment, false),
        f("number", What::Number { min: -5, max: 1000 }, false),
        f("sure", What::YesNo, false),
        f("colour", What::Choice(vec!["red".into(), "blue".into()]), false),
    ];
    Kind { fields, days: 14 }
}
fn cap(id: &str, kind: Option<Kind>) -> Cap {
    let on = kind.is_none();
    let most = if on { 1 << 20 } else { MOST };
    Cap { id: id.into(), major: 1, least: 1, most, days: 30, keep: 1000, on, file: false, ask: false, kind }
}
fn caps() -> Vec<Cap> {
    vec![cap("test.any", None), cap(CAP, Some(kind())), cap("test.other", Some(kind()))]
}
fn text(s: &str) -> Filled {
    Filled::Text(s.into())
}
fn lunch() -> Fields {
    Fields::from([("title".into(), text("Lunch")), ("start".into(), text("2027-01-05T12:00+01:00"))])
}

struct Side {
    s: Store,
    l: i64,
}
impl Side {
    fn new(caps: Vec<Cap>) -> Side {
        let s = Store::in_memory(caps).unwrap();
        let l = s.add_link(&Peer { name: "Lena".into(), key: Keys::new().public }, Ring::Friend).unwrap().unwrap();
        Side { s, l }
    }
    fn propose(&self) -> Id {
        self.s.propose(self.l, CAP, &lunch()).unwrap()
    }
    fn mine(&self, id: &Id) -> Option<Proposal> {
        self.s.proposal(self.l, id, true).unwrap()
    }
    fn theirs(&self, id: &Id) -> Option<Proposal> {
        self.s.proposal(self.l, id, false).unwrap()
    }
    fn reads(&self, id: &Id) -> String {
        self.mine(id).map_or("gone".into(), |p| p.state)
    }
    fn has(&self, id: &Id) -> String {
        self.theirs(id).map_or("gone".into(), |p| p.state)
    }
    fn accept(&self, id: &Id) {
        self.s.accept(self.l, id, &lunch(), "{}").unwrap();
        self.s.done(self.l, id).unwrap();
    }
}
fn go(a: &Side, b: &Side) {
    talk((&a.s, a.l), (&b.s, b.l), None).unwrap();
}
/// Clara and Lena, who has switched the kind on.
fn pair() -> (Side, Side) {
    let (a, b) = (Side::new(caps()), Side::new(caps()));
    go(&a, &b);
    assert!(!b.s.has_work(b.l).unwrap());
    b.s.switch(b.l, CAP, true).unwrap();
    assert!(b.s.has_work(b.l).unwrap(), "Clara has to hear of it");
    assert_eq!(a.s.propose(a.l, CAP, &lunch()).unwrap_err(), "off");
    go(&b, &a);
    assert!(!b.s.has_work(b.l).unwrap() && !a.s.has_work(a.l).unwrap());
    assert_eq!(a.s.can_propose(a.l).unwrap(), [CAP]);
    assert!(b.s.can_propose(b.l).unwrap().is_empty(), "Clara hasn't switched it on");
    (a, b)
}

#[test]
fn a_yes_and_what_was_changed() {
    let (a, b) = pair();
    let id = a.propose();
    assert_eq!(a.reads(&id), "waiting");
    assert!(a.s.has_work(a.l).unwrap());
    go(&a, &b);
    let p = b.theirs(&id).unwrap();
    assert_eq!((a.reads(&id).as_str(), p.state.as_str(), p.seen, &p.fields), ("open", "open", false, &lunch()));
    assert!(a.s.outbox().unwrap().is_empty() && b.s.inbox().unwrap().is_empty());
    let mut other = lunch();
    other.insert("start".into(), text("2027-01-05T13:00+01:00"));
    b.s.accept(b.l, &id, &other, "the plan").unwrap();
    let d = b.s.doing().unwrap();
    assert_eq!((d.len(), d[0].plan.as_deref(), d[0].mark), (1, Some("the plan"), p.mark));
    go(&a, &b);
    assert_eq!(a.reads(&id), "open", "nobody hears of it before it is done");
    assert!(b.s.accept(b.l, &id, &lunch(), "{}").is_err() && b.s.decline(b.l, &id).is_err());
    b.s.done(b.l, &id).unwrap();
    assert_eq!(b.theirs(&id).unwrap().told.as_deref(), Some("waiting"));
    assert!(b.s.has_work(b.l).unwrap());
    go(&b, &a);
    let p = a.mine(&id).unwrap();
    assert_eq!((p.state.as_str(), p.given, p.fields), ("accepted", Some(other), lunch()));
    assert_eq!(b.theirs(&id).unwrap().told.as_deref(), Some("told"));
    assert!(!b.s.has_work(b.l).unwrap() && !a.s.has_work(a.l).unwrap());
}

#[test]
fn a_no_a_try_that_failed_and_putting_away() {
    let (a, b) = pair();
    let id = a.propose();
    go(&a, &b);
    b.s.accept(b.l, &id, &lunch(), "{}").unwrap();
    b.s.not_done(b.l, &id, "stale", "The calendar is gone.").unwrap();
    let p = b.theirs(&id).unwrap();
    assert_eq!((p.state.as_str(), p.why.as_deref(), p.plan, p.given), ("open", Some("stale"), None, None));
    b.s.put_away(b.l, &id, true).unwrap();
    assert_eq!(b.has(&id), "away");
    b.s.put_away(b.l, &id, false).unwrap();
    go(&a, &b);
    assert_eq!(a.reads(&id), "open", "none of this is told");
    b.s.decline(b.l, &id).unwrap();
    assert_eq!(b.has(&id), "gone");
    go(&a, &b);
    assert_eq!((a.reads(&id).as_str(), a.mine(&id).unwrap().given), ("declined", None));
}

#[test]
fn taking_it_back() {
    let (a, b) = pair();
    // the other device never heard of it
    let id = a.propose();
    a.s.take_back(a.l, &id).unwrap();
    assert_eq!(a.reads(&id), "gone");
    assert!(!a.s.has_work(a.l).unwrap());
    // it has it
    let id = a.propose();
    go(&a, &b);
    a.s.take_back(a.l, &id).unwrap();
    assert_eq!(a.reads(&id), "withdrawing");
    go(&a, &b);
    assert_eq!((a.reads(&id).as_str(), b.has(&id).as_str()), ("withdrawn", "gone"));
    // it may have it: the connection broke somewhere
    for cut in 0..14 {
        let id = a.propose();
        let _ = talk((&a.s, a.l), (&b.s, b.l), Some(cut));
        a.s.take_back(a.l, &id).unwrap();
        go(&a, &b);
        assert!(matches!(&*a.reads(&id), "gone" | "withdrawn"), "{}", a.reads(&id));
        assert_eq!(b.has(&id), "gone", "cut after {cut}");
    }
    // the answer was faster, or it is being done
    for doing in [false, true] {
        for yes in [true, false] {
            let id = a.propose();
            go(&a, &b);
            match (yes, doing) {
                (true, false) => b.accept(&id),
                (true, true) => b.s.accept(b.l, &id, &lunch(), "{}").unwrap(),
                _ => b.s.decline(b.l, &id).unwrap(),
            }
            a.s.take_back(a.l, &id).unwrap();
            go(&a, &b);
            if yes {
                assert!(b.theirs(&id).unwrap().withdrawn);
                b.s.done(b.l, &id).unwrap();
            }
            go(&b, &a);
            assert_eq!(a.reads(&id), if yes { "accepted" } else { "declined" });
        }
    }
    // it can't be done after all
    let id = a.propose();
    go(&a, &b);
    b.s.accept(b.l, &id, &lunch(), "{}").unwrap();
    a.s.take_back(a.l, &id).unwrap();
    go(&a, &b);
    b.s.not_done(b.l, &id, "failed", "").unwrap();
    assert_eq!((a.reads(&id).as_str(), b.has(&id).as_str()), ("withdrawn", "gone"));
}

#[test]
fn time_passes() {
    let (a, b) = pair();
    // never delivered
    let id = a.propose();
    assert!(!a.s.age(29 * DAY).unwrap() && a.s.age(DAY).unwrap());
    assert_eq!(a.reads(&id), "ended");
    go(&a, &b);
    assert_eq!(b.has(&id), "gone");
    // no answer
    let (x, y) = (a.propose(), a.propose());
    go(&a, &b);
    b.s.put_away(b.l, &y, true).unwrap();
    b.accept(&x);
    assert!(a.s.age(14 * DAY).unwrap() && b.s.age(14 * DAY).unwrap());
    assert_eq!((a.reads(&x).as_str(), a.reads(&y).as_str(), b.has(&y).as_str()), ("ended", "ended", "gone"));
    // the answer comes late, and counts, also if it was off the list
    a.s.hide_proposal(a.l, &x, true).unwrap();
    assert!(!a.s.proposals().unwrap().iter().any(|p| p.id == x));
    go(&b, &a);
    assert_eq!(a.reads(&x), "accepted");
    assert!(a.s.proposals().unwrap().iter().any(|p| p.id == x));
    // the answer ended on its way
    let z = a.propose();
    go(&a, &b);
    b.accept(&z);
    b.s.age(30 * DAY).unwrap();
    assert_eq!(b.theirs(&z).unwrap().told.as_deref(), Some("not"));
    // a withdrawal that never arrives
    let w = a.propose();
    go(&a, &b);
    a.s.take_back(a.l, &w).unwrap();
    a.s.age(30 * DAY).unwrap();
    assert_eq!(a.reads(&w), "ended");
    // what is over doesn't stay for ever
    for s in [&a, &b] {
        for _ in 0..4 {
            s.s.age(20 * DAY).unwrap();
        }
        assert!(s.s.proposals().unwrap().is_empty());
    }
}

#[test]
fn switched_off_removed_and_not_installed() {
    let (a, b) = pair();
    let (x, y, z) = (a.propose(), a.propose(), a.propose());
    go(&a, &b);
    b.accept(&x);
    b.s.accept(b.l, &y, &lunch(), "{}").unwrap();
    b.s.switch(b.l, CAP, false).unwrap();
    assert_eq!((b.has(&x).as_str(), b.has(&y).as_str(), b.has(&z).as_str()), ("done", "doing", "gone"));
    b.s.done(b.l, &y).unwrap();
    go(&b, &a);
    assert_eq!([&x, &y, &z].map(|i| a.reads(i)), ["accepted", "accepted", "open"], "what was accepted is told");
    assert!(a.s.propose(a.l, CAP, &lunch()).is_err() && a.s.can_propose(a.l).unwrap().is_empty());
    // a device without the app: everything else goes on
    let (a, c) = (Side::new(caps()), Side::new(vec![cap("test.any", None)]));
    a.s.switch(a.l, CAP, true).unwrap();
    a.s.send(a.l, "test.any", b"x").unwrap();
    go(&a, &c);
    assert_eq!(c.s.inbox().unwrap().len(), 1);
    assert!(!a.s.has_work(a.l).unwrap() && a.s.propose(a.l, CAP, &lunch()).is_err());
    // the link goes while it is being done
    let (a, b) = pair();
    let id = a.propose();
    go(&a, &b);
    b.s.accept(b.l, &id, &lunch(), "{}").unwrap();
    b.s.remove_link(b.l).unwrap();
    b.s.done(b.l, &id).unwrap();
    assert!(b.s.proposals().unwrap().is_empty() && b.s.doing().unwrap().is_empty());
}

#[test]
fn twenty_are_open_at_most() {
    let (a, b) = pair();
    let ids: Vec<Id> = (0..20).map(|_| a.propose()).collect();
    assert_eq!(a.s.propose(a.l, CAP, &lunch()).unwrap_err(), "too-many");
    go(&a, &b);
    assert!(ids.iter().all(|i| b.has(i) == "open"));
    // a device that doesn't keep to it
    for i in &ids {
        let (mut t, out) = hostile(&b);
        assert!(out.is_empty());
        let out = t.read(&b.s, &offer(random(), &body(&lunch()), None, CAP)).unwrap();
        assert_eq!(why(&out), "too-many");
        b.s.put_away(b.l, i, true).unwrap(); // putting away makes no room
    }
}

// ---- someone who writes their own messages ----

fn body(f: &Fields) -> Vec<u8> {
    let m = f.iter().map(|(k, v)| {
        let v = match v {
            Filled::Text(s) => Value::Text(s.clone()),
            Filled::Number(n) => Value::Text(n.to_string()),
            Filled::YesNo(b) => Value::Bool(*b),
        };
        (k.clone(), v)
    });
    raw(vec![("fields", Value::Map(m.collect()))])
}
fn raw(m: Vec<(&str, Value)>) -> Vec<u8> {
    let mut b = vec![];
    Value::Map(m.into_iter().map(|(k, v)| (k.to_string(), v)).collect()).write(&mut b);
    b
}
fn offer(id: Id, body: &[u8], re: Option<&[u8]>, cap: &str) -> Vec<u8> {
    let mut v = vec![
        ("id", Value::Bytes(id.to_vec())),
        ("cap", Value::Text(cap.into())),
        ("major", Value::Uint(1)),
        ("len", Value::Uint(body.len() as u64)),
        ("hash", Value::Bytes(hash(&[body]).to_vec())),
        ("about", Value::Map(vec![])),
    ];
    v.extend(re.map(|r| ("ref", Value::Bytes(r.to_vec()))));
    message("offer", v)
}
fn why(out: &[Vec<u8>]) -> String {
    let (k, m) = open(&out[0]).unwrap();
    if k == "refused" {
        m.text("why").unwrap().into()
    } else {
        k
    }
}
/// Past the greeting, with both kinds in both roles.
fn hostile(b: &Side) -> (Talk, Vec<Vec<u8>>) {
    let c = |id: &str| {
        let roles = Value::Array(vec![Value::Text("send".into()), Value::Text("receive".into())]);
        Value::Map(vec![
            ("id".into(), Value::Text(id.into())),
            ("major".into(), Value::Uint(1)),
            ("roles".into(), roles),
        ])
    };
    let caps = Value::Array(vec![c(CAP), c("test.other")]);
    let (mut t, _) = Talk::new(&b.s, b.l, false).unwrap();
    t.read(&b.s, &message("hello", vec![("v", Value::Uint(1)), ("ring", Value::Text("me".into())), ("caps", caps)]))
        .unwrap();
    (t, vec![])
}
/// Sends one whole message, and says what became of it.
fn push(b: &Side, id: Id, body: &[u8], re: Option<Id>, cap: &str) -> String {
    let (mut t, _) = hostile(b);
    let out = t.read(&b.s, &offer(id, body, re.as_ref().map(|r| &r[..]), cap)).unwrap();
    if why(&out) != "want" {
        return why(&out);
    }
    let chunk = [("id", Value::Bytes(id.to_vec())), ("from", Value::Uint(0)), ("data", Value::Bytes(body.to_vec()))];
    why(&t.read(&b.s, &message("chunk", chunk.to_vec())).unwrap())
}

#[test]
fn what_doesnt_fit_is_refused() {
    let (_, b) = pair();
    let with = |k: &str, v: Filled| {
        let mut f = lunch();
        f.insert(k.into(), v);
        f
    };
    let good = [
        lunch(),
        with("number", Filled::Number(-5)),
        with("sure", Filled::YesNo(false)),
        with("colour", text("blue")),
        with("day", text("2028-02-29")),
        with("start", text("2027-12-31")),
        with("at", text("2027-01-05T23:59-04:30")),
        with("title", text("👩‍👩‍👧 Essen; “so” \\n")),
        with("title", text(&"ü".repeat(40))),
    ];
    for f in &good {
        assert_eq!(push(&b, random(), &body(f), None, CAP), "ack", "{f:?}");
    }
    let n = b.s.proposals().unwrap().len();
    assert_eq!(n, good.len());
    assert_eq!(b.s.proposals().unwrap()[n - 1].fields, good[0], "numbers and all come as they were sent");
    let bad = [
        Fields::new(),
        with("title", text("")),
        with("title", text("  ")),
        with("title", text("a\nb")),
        with("title", text("a\u{202e}b")),
        with("title", text(&"x".repeat(41))),
        with("title", Filled::YesNo(true)),
        with("place", text("here")),
        with("number", Filled::Number(1001)),
        with("number", text("07")),
        with("number", text("+7")),
        with("number", text("7.5")),
        with("sure", text("yes")),
        with("colour", text("green")),
        with("day", text("2027-02-29")),
        with("day", text("2027-1-5")),
        with("day", text("2027-13-01")),
        with("day", text("2027-01-05T10:00+01:00")),
        with("start", text("tomorrow")),
        with("start", text("2027-01-05T10:00")),
        with("start", text("2027-01-05T10:00Z")),
        with("start", text("2027-01-05T24:00+01:00")),
        with("start", text("2027-01-05T10:60+01:00")),
        with("start", text("2027-01-05T10:00+15:00")),
        with("start", text("2027-01-05T10:00+0१:0")),
    ];
    for f in &bad {
        assert_eq!(push(&b, random(), &body(f), None, CAP), "damaged", "{f:?}");
    }
    for (what, r) in [
        ("rubbish", vec![0xff; 30]),
        ("no fields", raw(vec![])),
        ("a list", raw(vec![("fields", Value::Array(vec![]))])),
        ("a number", raw(vec![("fields", Value::Map(vec![("title".into(), Value::Uint(1))]))])),
    ] {
        assert_eq!(push(&b, random(), &r, None, CAP), "damaged", "{what}");
    }
    assert_eq!(push(&b, random(), &vec![0; MOST as usize + 1], None, CAP), "too-big");
    assert_eq!(push(&b, random(), &body(&lunch()), None, "test.other"), "off", "it isn't switched on");
    assert_eq!(b.s.proposals().unwrap().len(), n);
}

#[test]
fn answers_count_only_where_they_belong() {
    let (a, b) = pair();
    let (x, y) = (a.propose(), a.propose());
    go(&a, &b);
    let accepted = |f: &Fields| {
        let Value::Map(mut m) = Value::read(&body(f)).unwrap() else { unreachable!() };
        m.push(("reply".into(), Value::Text("accepted".into())));
        let mut b = vec![];
        Value::Map(m).write(&mut b);
        b
    };
    let word = |w: &str| raw(vec![("reply", Value::Text(w.into()))]);
    // from the wrong side, for the other kind, for an unknown one, with an unknown word
    for (s, body, re, cap) in [
        (&b, accepted(&lunch()), x, CAP),
        (&b, word("declined"), x, CAP),
        (&a, word("withdrawn"), x, CAP),
        (&a, word("declined"), x, "test.other"),
        (&b, word("withdrawn"), x, "test.other"),
        (&a, word("declined"), random(), CAP),
        (&a, word("maybe"), x, CAP),
    ] {
        let r = push(s, random(), &body, Some(re), cap);
        assert!(r == "ack" || r == "off", "{r}");
        assert_eq!((a.reads(&x).as_str(), b.has(&x).as_str()), ("open", "open"));
    }
    // an accepted one has to say what was accepted
    assert_eq!(push(&a, random(), &word("accepted"), Some(x), CAP), "damaged");
    // over another link with the same id
    let l = a.s.add_link(&Peer { name: "Jonas".into(), key: Keys::new().public }, Ring::Friend).unwrap().unwrap();
    a.s.switch(l, CAP, true).unwrap();
    let c = Side { s: a.s, l };
    assert_eq!(push(&c, random(), &word("declined"), Some(x), CAP), "ack");
    let a = Side { s: c.s, l: a.l };
    assert_eq!(a.reads(&x), "open");
    // an answer to an answer
    b.s.decline(b.l, &y).unwrap();
    go(&a, &b);
    assert_eq!(a.reads(&y), "declined");
    assert_eq!(push(&a, random(), &accepted(&lunch()), Some(y), CAP), "ack");
    assert_eq!(a.reads(&y), "declined", "the first answer stays");
    // a broken reference ends the conversation
    let (mut t, _) = hostile(&b);
    let bad = offer(random(), b"x", Some(&[1; 15]), CAP);
    assert!(t.read(&b.s, &bad).is_err());
}

/// 1000 proposals with cuts and power failures at random steps, also between the deed and its note:
/// nothing is done twice or without a yes, and no "accepted" is wrong.
#[test]
fn nothing_twice_and_nothing_without_a_yes() {
    let (a, b) = pair();
    // the app: by mark, what it did
    let mut did: HashMap<[u8; 16], Fields> = HashMap::new();
    let (mut yes, mut all, mut back) = (HashMap::<Id, [u8; 16]>::new(), vec![], 0);
    let (mut cuts, mut again) = (0, 0);
    let r = || u32::from_be_bytes(random());
    let app = |did: &mut HashMap<[u8; 16], Fields>, again: &mut u32| {
        for p in b.s.doing().unwrap() {
            match r() % 8 {
                0 => continue, // no answer, and nothing done
                1 if !did.contains_key(&p.mark) => {
                    b.s.not_done(b.l, &p.id, "failed", "").unwrap();
                    continue;
                }
                _ => {}
            }
            if let Some(f) = did.insert(p.mark, p.given.clone().unwrap()) {
                *again += 1;
                assert_eq!(Some(f), p.given, "the same mark with something else");
            }
            b.s.fuse.set((r() % 3 == 0).then(|| r() % 4));
            let _ = b.s.done(b.l, &p.id);
            b.s.fuse.set(None);
        }
    };
    while all.len() < 1000 {
        for _ in 0..r() % 5 {
            let mut f = lunch();
            f.insert("number".into(), Filled::Number((r() % 1000) as i64));
            a.s.fuse.set((r() % 9 == 0).then(|| r() % 3));
            let p: Res<Id> = a.s.propose(a.l, CAP, &f);
            a.s.fuse.set(None);
            all.extend(p);
        }
        for p in b.s.proposals().unwrap().iter().filter(|p| !p.mine && p.state == "open") {
            b.s.fuse.set((r() % 9 == 0).then(|| r() % 3));
            match r() % 6 {
                0 | 1 => {
                    let mut f = p.fields.clone();
                    f.insert("sure".into(), Filled::YesNo(true));
                    let _ = b.s.accept(b.l, &p.id, &f, "{}");
                    yes.insert(p.id, p.mark);
                }
                2 => drop(b.s.decline(b.l, &p.id)),
                _ => {}
            }
            b.s.fuse.set(None);
        }
        for p in a.s.proposals().unwrap().iter().filter(|p| matches!(&*p.state, "waiting" | "open")) {
            if r() % 40 == 0 {
                back += a.s.take_back(a.l, &p.id).is_ok() as u32;
            }
        }
        app(&mut did, &mut again);
        for _ in 0..r() % 4 {
            let n = r();
            match n % 3 {
                0 => a.s.fuse.set(Some(n / 3 % 30)),
                1 => b.s.fuse.set(Some(n / 3 % 30)),
                _ => {}
            }
            let (x, y) = ((&a.s, a.l), (&b.s, b.l));
            let (x, y) = if n & 64 == 0 { (x, y) } else { (y, x) };
            cuts += talk(x, y, Some(n / 90 % 40)).is_err() as u32;
            a.s.fuse.set(None);
            b.s.fuse.set(None);
        }
        for p in a.s.proposals().unwrap().iter().filter(|p| p.state == "accepted") {
            let mark = yes.get(&p.id).expect("accepted without a yes");
            assert_eq!(did.get(mark), p.given.as_ref(), "accepted, but not done like that");
        }
        assert!(did.keys().all(|m| yes.values().any(|y| y == m)));
    }
    while !b.s.doing().unwrap().is_empty() {
        app(&mut did, &mut again);
    }
    go(&a, &b);
    go(&b, &a);
    let n = all.iter().filter(|i| a.reads(i) == "accepted").count();
    assert_eq!(n, did.len(), "whatever was done is known to the one who proposed it");
    for p in b.s.proposals().unwrap() {
        match &*p.state {
            "open" => assert_eq!(a.reads(&p.id), "open"),
            "done" => assert_eq!(p.told.as_deref(), Some("told")),
            s => panic!("{s}"),
        }
    }
    assert!(!a.s.has_work(a.l).unwrap() && !b.s.has_work(b.l).unwrap());
    assert!(cuts > 100 && again > 5 && back > 50 && n > 100, "{cuts} cuts, {again} again, {back} back, {n} done");
}
