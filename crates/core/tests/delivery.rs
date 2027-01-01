// SPDX-License-Identifier: GPL-2.0-or-later
//! Delivery between two stores, cut at every step (sections 6 to 8). The capabilities are made up:
//! the protocol knows none by name.
use circles_core::cbor::{message, Value};
use circles_core::link::Peer;
use circles_core::store::{Cap, Ring, Store};
use circles_core::talk::Talk;
use circles_core::{random, Keys, Res};
use std::collections::VecDeque;

fn cap(id: &str, least: u64, most: u64, keep: u32, on: bool) -> Cap {
    Cap { id: id.into(), major: 1, least, most, days: 30, keep, on }
}
fn caps() -> Vec<Cap> {
    vec![cap("test.any", 1, 1 << 20, 1000, true), cap("test.few", 1, 100, 3, true), cap("test.off", 1, 100, 9, false)]
}
fn store(caps: Vec<Cap>) -> (Store, i64) {
    let s = Store::in_memory(caps).unwrap();
    let id = s.add_link(&Peer { name: "Lena".into(), key: Keys::new().public }, Ring::Friend).unwrap().unwrap();
    (s, id)
}

/// One conversation. `cut`: the connection ends after so many frames.
fn talk(a: (&Store, i64), b: (&Store, i64), cut: Option<u32>) -> Res<u32> {
    let (mut x, out) = Talk::new(a.0, a.1, true)?;
    let (mut y, _) = Talk::new(b.0, b.1, false)?;
    let (mut to_y, mut to_x) = (VecDeque::from(out), VecDeque::new());
    let mut n = 0;
    while !(x.over() && y.over()) {
        if cut == Some(n) {
            return Err("cut".into());
        }
        // in any order
        let left = random::<1>()[0] & 1 == 0;
        if let Some(f) = if left { to_y.pop_front() } else { None } {
            assert!(f.len() < 65_000);
            to_x.extend(y.read(b.0, &f)?);
        } else if let Some(f) = to_x.pop_front() {
            to_y.extend(x.read(a.0, &f)?);
        } else if to_y.is_empty() {
            return Err("both wait".into());
        } else {
            continue;
        }
        n += 1;
    }
    Ok(n)
}

#[test]
fn both_ways_and_the_link_becomes_active() {
    let ((a, la), (b, lb)) = (store(caps()), store(caps()));
    assert!(!a.link(la).unwrap().unwrap().active && a.has_work(la).unwrap());
    let big = vec![7; 524_288];
    for s in [(&a, la), (&b, lb)] {
        s.0.send(s.1, "test.any", &big).unwrap();
        s.0.send(s.1, "test.few", b"hello").unwrap();
    }
    talk((&a, la), (&b, lb), None).unwrap();
    for (s, l) in [(&a, la), (&b, lb)] {
        assert!(s.link(l).unwrap().unwrap().active && !s.has_work(l).unwrap());
        let i = s.inbox().unwrap();
        assert_eq!(i.len(), 2);
        assert_eq!(s.content(l, &i[0].id).unwrap().unwrap(), big, "the small one came first");
        assert!(s.outbox().unwrap().iter().all(|m| m.state == "delivered"));
        assert_eq!(s.leftovers(), 0);
    }
    talk((&b, lb), (&a, la), None).unwrap();
    assert_eq!((a.remembered(), b.remembered()), (0, 0), "nothing is open, so nothing is remembered");
}

#[test]
fn the_ring_is_me_only_if_both_say_so() {
    for (x, y, want) in
        [(Ring::Me, Ring::Me, Ring::Me), (Ring::Me, Ring::Friend, Ring::Friend), (Ring::Friend, Ring::Me, Ring::Friend)]
    {
        let (a, b) = (Store::in_memory(caps()).unwrap(), Store::in_memory(caps()).unwrap());
        let p = |n: &str| Peer { name: n.into(), key: Keys::new().public };
        let la = a.add_link(&p("B"), x).unwrap().unwrap();
        let lb = b.add_link(&p("A"), y).unwrap().unwrap();
        talk((&a, la), (&b, lb), None).unwrap();
        assert_eq!((a.link(la).unwrap().unwrap().ring, b.link(lb).unwrap().unwrap().ring), (want, want));
    }
}

/// 1000 deliveries with cuts and power failures at random steps: each message once, unharmed.
#[test]
fn nothing_is_lost_or_doubled() {
    let ((a, la), (b, lb)) = (store(caps()), store(caps()));
    let (mut sent, mut cuts) = (vec![], 0);
    for round in 0..250 {
        for (s, l, tag) in [(&a, la, 0u8), (&b, lb, 1)] {
            for _ in 0..2 {
                let n = u32::from_be_bytes(random()) as usize % if round % 10 == 0 { 400_000 } else { 3000 } + 20;
                let mut m = vec![tag; n];
                m[..16].copy_from_slice(&random::<16>());
                s.send(l, "test.any", &m).unwrap();
                sent.push((tag, m));
            }
        }
        for _ in 0..random::<1>()[0] % 12 {
            let r = u32::from_be_bytes(random());
            match r % 3 {
                0 => a.fuse.set(Some(r / 3 % 30)),
                1 => b.fuse.set(Some(r / 3 % 30)),
                _ => {}
            }
            let (x, y) = ((&a, la), (&b, lb));
            let (x, y) = if r & 64 == 0 { (x, y) } else { (y, x) };
            cuts += talk(x, y, Some(r / 90 % 40)).is_err() as u32;
            a.fuse.set(None);
            b.fuse.set(None);
        }
    }
    talk((&a, la), (&b, lb), None).unwrap();
    assert!(cuts > 300, "only {cuts} cuts");
    for (s, l, from) in [(&b, lb, 0u8), (&a, la, 1)] {
        let mut got: Vec<_> = s.inbox().unwrap().iter().map(|r| s.content(l, &r.id).unwrap().unwrap()).collect();
        let mut want: Vec<_> = sent.iter().filter(|(t, _)| *t == from).map(|(_, m)| m.clone()).collect();
        got.sort();
        want.sort();
        assert_eq!(got.len(), want.len());
        assert!(got == want);
        assert_eq!(s.leftovers(), 0);
    }
}

#[test]
fn a_lost_ack_doesnt_bring_it_twice_however_late() {
    let ((a, la), (b, lb)) = (store(caps()), store(caps()));
    talk((&a, la), (&b, lb), None).unwrap();
    a.send(la, "test.any", b"once").unwrap();
    let mut n = 0;
    while b.inbox().unwrap().is_empty() {
        let _ = talk((&a, la), (&b, lb), Some(n));
        n += 1;
    }
    b.delete(lb, &b.inbox().unwrap()[0].id).unwrap(); // the person deleted it meanwhile
    if a.waiting(la).unwrap() == 1 {
        assert_eq!(b.remembered(), 1);
    }
    talk((&a, la), (&b, lb), None).unwrap();
    assert_eq!((a.waiting(la).unwrap(), b.inbox().unwrap().len()), (0, 0));
}

#[test]
fn switches_are_checked_where_it_arrives() {
    let ((a, la), (b, lb)) = (store(caps()), store(caps()));
    a.send(la, "test.any", b"x").unwrap();
    b.switch(lb, "test.any", false).unwrap();
    talk((&a, la), (&b, lb), None).unwrap();
    assert_eq!((a.waiting(la).unwrap(), b.inbox().unwrap().len()), (1, 0), "it waits until it is on again");
    assert!(a.send(la, "test.off", b"x").is_err() && a.send(la, "no.such", b"x").is_err());
    b.switch(lb, "test.any", true).unwrap();
    talk((&b, lb), (&a, la), None).unwrap();
    assert_eq!((a.waiting(la).unwrap(), b.inbox().unwrap().len()), (0, 1));
}

#[test]
fn another_version_doesnt_matter() {
    let mut newer = caps();
    newer.push(cap("test.new", 1, 9, 9, true));
    let ((a, la), (b, lb)) = (store(newer), store(caps()));
    a.send(la, "test.new", b"new").unwrap();
    a.send(la, "test.any", b"old").unwrap();
    talk((&a, la), (&b, lb), None).unwrap();
    assert_eq!((a.waiting(la).unwrap(), b.inbox().unwrap().len()), (1, 1));
}

#[test]
fn only_the_newest_are_kept_and_sizes_hold() {
    let ((a, la), (b, lb)) = (store(caps()), store(caps()));
    for i in 0..5u8 {
        a.send(la, "test.few", &[i]).unwrap();
        talk((&a, la), (&b, lb), None).unwrap();
    }
    let left: Vec<_> = b.inbox().unwrap().iter().map(|r| b.content(lb, &r.id).unwrap().unwrap()[0]).collect();
    assert_eq!(left, [4, 3, 2]);
    assert!(a.send(la, "test.few", &[0; 101]).is_err() && a.send(la, "test.few", &[]).is_err());
}

#[test]
fn a_message_ends_and_disappears_on_both_sides() {
    let ((a, la), (b, lb)) = (store(caps()), store(caps()));
    a.send(la, "test.any", &vec![1; 500_000]).unwrap();
    let _ = talk((&a, la), (&b, lb), Some(8)); // half of it is there
    assert!(!a.age(29 * 86_400).unwrap() && a.age(86_400).unwrap());
    assert_eq!(a.outbox().unwrap()[0].state, "ended");
    assert!(!a.has_work(la).unwrap());
    talk((&a, la), (&b, lb), None).unwrap();
    assert_eq!((b.leftovers(), b.inbox().unwrap().len()), (0, 0));
}

#[test]
fn removing_takes_everything_along() {
    let ((a, la), (b, lb)) = (store(caps()), store(caps()));
    a.send(la, "test.any", &vec![1; 500_000]).unwrap();
    b.send(lb, "test.few", b"to a").unwrap();
    let _ = talk((&a, la), (&b, lb), Some(9));
    a.remove_link(la).unwrap();
    b.remove_link(lb).unwrap();
    for s in [&a, &b] {
        assert!(s.links().unwrap().is_empty() && s.outbox().unwrap().is_empty() && s.inbox().unwrap().is_empty());
        assert_eq!((s.leftovers(), s.remembered()), (0, 0));
    }
    assert!(Talk::new(&a, la, true).is_err());
}

#[test]
fn full_says_so() {
    let (a, la) = store(caps());
    for _ in 0..1000 {
        a.send(la, "test.few", b"x").unwrap();
    }
    assert_eq!(a.send(la, "test.few", b"x").unwrap_err(), "full");
    let (b, lb) = store(caps());
    talk((&a, la), (&b, lb), None).unwrap();
    assert_eq!(a.waiting(la).unwrap(), 0);
}

/// What a linked account could send to do harm.
#[test]
fn a_hostile_link_gets_nowhere() {
    let bytes = |n: usize| Value::Bytes(vec![9; n]);
    let hello = || {
        let c = |id: &str| {
            let roles = Value::Array(vec![Value::Text("send".into()), Value::Text("receive".into())]);
            Value::Map(vec![
                ("id".into(), Value::Text(id.into())),
                ("major".into(), Value::Uint(1)),
                ("roles".into(), roles),
            ])
        };
        let all = Value::Array(vec![c("test.any"), c("test.off")]);
        message("hello", vec![("v", Value::Uint(1)), ("ring", Value::Text("me".into())), ("caps", all)])
    };
    let offer = |cap: &str, len: u64| {
        let about = Value::Map(vec![]);
        let v = vec![
            ("id", bytes(16)),
            ("cap", Value::Text(cap.into())),
            ("major", Value::Uint(1)),
            ("len", Value::Uint(len)),
            ("hash", bytes(32)),
            ("about", about),
        ];
        message("offer", v)
    };
    let chunk = |from: u64, n: usize| {
        message("chunk", vec![("id", bytes(16)), ("from", Value::Uint(from)), ("data", bytes(n))])
    };
    let want = |len: u64| message("want", vec![("id", bytes(16)), ("from", Value::Uint(0)), ("len", Value::Uint(len))]);
    let cases: Vec<(&str, Vec<Vec<u8>>)> = vec![
        ("no hello", vec![offer("test.any", 5)]),
        ("two hellos", vec![hello(), hello()]),
        ("a chunk nobody asked for", vec![hello(), chunk(0, 5)]),
        ("too much", vec![hello(), offer("test.any", 5), chunk(0, 6)]),
        ("not in order", vec![hello(), offer("test.any", 50), chunk(5, 5)]),
        ("empty", vec![hello(), offer("test.any", 5), chunk(0, 0)]),
        ("another length for a known id", vec![hello(), offer("test.any", 5), offer("test.any", 6)]),
        ("a huge want", vec![hello(), want(1 << 40)]),
        ("rubbish", vec![hello(), vec![0xff; 30]]),
    ];
    for (what, frames) in cases {
        let (b, lb) = store(caps());
        let (mut t, _) = Talk::new(&b, lb, false).unwrap();
        let n = frames.len();
        for (i, f) in frames.iter().enumerate() {
            assert_eq!(t.read(&b, f).is_err(), i + 1 == n, "{what}, message {i}");
        }
        assert!(b.inbox().unwrap().is_empty());
    }
    // refused, and the conversation goes on
    let (b, lb) = store(caps());
    let (mut t, _) = Talk::new(&b, lb, false).unwrap();
    t.read(&b, &hello()).unwrap();
    for (c, l) in [("test.off", 5), ("no.such", 5), ("test.any", 1 << 40)] {
        let out = t.read(&b, &offer(c, l)).unwrap();
        assert_eq!(circles_core::cbor::open(&out[0]).unwrap().0, "refused", "{c}");
    }
    // content that isn't what was promised: three times, then no more
    let mut out = t.read(&b, &offer("test.any", 5)).unwrap();
    for _ in 0..3 {
        assert_eq!(circles_core::cbor::open(&out[0]).unwrap().0, "want");
        out = t.read(&b, &chunk(0, 5)).unwrap();
    }
    assert_eq!(circles_core::cbor::open(&out[0]).unwrap().0, "refused");
    assert!(b.inbox().unwrap().is_empty() && b.leftovers() == 0);
}
