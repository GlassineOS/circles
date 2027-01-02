// SPDX-License-Identifier: GPL-2.0-or-later
//! Content that is a file: asked about, copied, cut at every step, and never in the way of another.
use circles_core::files::copy;
use circles_core::link::Peer;
use circles_core::store::{Cap, Ring, Store};
use circles_core::{hex, random, Keys, Res};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

mod common;
use common::talk;

const CAP: &str = "test.file";

struct Dir(PathBuf);
impl Dir {
    fn new() -> Dir {
        let d = std::env::temp_dir().join(format!("circles-{}", hex(&random::<8>())));
        std::fs::create_dir_all(d.join("in")).unwrap();
        Dir(d)
    }
}
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

struct Side {
    d: Dir,
    s: Store,
    l: i64,
}
fn caps() -> Vec<Cap> {
    let c = |id: &str, file| Cap {
        id: id.into(),
        major: 1,
        least: 0,
        most: 1 << 40,
        days: 30,
        keep: 1000,
        on: true,
        file,
        ask: file,
        kind: None,
    };
    vec![c("test.any", false), c(CAP, true)]
}
fn open(d: &Path) -> Store {
    Store::open(&d.join("db"), caps()).unwrap().with_files(d.join("out"), d.join("in")).unwrap()
}
fn side(ring: Ring) -> Side {
    let d = Dir::new();
    let s = open(&d.0);
    let l = s.add_link(&Peer { name: "Lena".into(), key: Keys::new().public }, ring).unwrap().unwrap();
    Side { d, s, l }
}
fn pair(ring: Ring) -> (Side, Side) {
    let (a, b) = (side(ring), side(ring));
    go(&a, &b).unwrap();
    (a, b)
}
fn go(a: &Side, b: &Side) -> Res<u32> {
    talk((&a.s, a.l), (&b.s, b.l), None)
}
impl Side {
    fn send(&self, name: &str, data: &[u8]) {
        let p = self.d.0.join("original");
        std::fs::write(&p, data).unwrap();
        let c = copy(&self.d.0.join("out"), &p).unwrap();
        std::fs::write(&p, b"changed later").unwrap();
        self.s.send_file(self.l, CAP, name, &c).unwrap();
    }
    fn files(&self, dir: &str) -> BTreeMap<String, Vec<u8>> {
        let d = std::fs::read_dir(self.d.0.join(dir)).unwrap().flatten();
        d.map(|e| (e.file_name().into_string().unwrap(), std::fs::read(e.path()).unwrap())).collect()
    }
    /// The service starts again: what wasn't synced can't be told from what was, so only the rows count.
    fn restart(&mut self) {
        self.s = open(&self.d.0);
    }
}
fn noise(n: usize) -> Vec<u8> {
    random::<32>().iter().cycle().take(n).enumerate().map(|(i, b)| b ^ (i >> 5) as u8).collect()
}

#[test]
fn a_friends_file_is_asked_about_and_nothing_comes_before_the_yes() {
    let (a, b) = pair(Ring::Friend);
    let x = noise(700_000);
    a.send("book.epub", &x);
    go(&a, &b).unwrap();
    let q = b.s.coming().unwrap();
    assert_eq!((q.len(), q[0].name.as_str(), q[0].len, q[0].accepted), (1, "book.epub", 700_000, false));
    assert!(b.files("in").is_empty());
    assert!(!a.s.has_work(a.l).unwrap() && !b.s.has_work(b.l).unwrap(), "both wait for the person");
    go(&a, &b).unwrap();
    assert_eq!(b.s.coming().unwrap().len(), 1, "asked once");
    b.s.answer(b.l, &q[0].id, true).unwrap();
    assert!(b.s.has_work(b.l).unwrap());
    go(&b, &a).unwrap();
    assert_eq!(b.files("in"), BTreeMap::from([("book.epub".to_string(), x)]));
    assert!(a.files("out").is_empty() && b.s.coming().unwrap().is_empty());
    let (i, o) = (&b.s.inbox().unwrap()[0], &a.s.outbox().unwrap()[0]);
    assert_eq!((i.len, o.state.as_str(), o.name.as_deref()), (700_000, "delivered", Some("book.epub")));
    assert_eq!(b.s.content(b.l, &i.id).unwrap().unwrap(), b"book.epub");
}

#[test]
fn no_is_told_even_later() {
    let (a, mut b) = pair(Ring::Friend);
    a.send("x", b"1");
    a.send("y", b"2");
    go(&a, &b).unwrap();
    for q in b.s.coming().unwrap() {
        b.s.answer(b.l, &q.id, false).unwrap();
        assert!(b.s.answer(b.l, &q.id, true).is_err(), "answered already");
    }
    b.restart();
    assert!(b.s.has_work(b.l).unwrap());
    go(&b, &a).unwrap();
    assert!(a.s.outbox().unwrap().iter().all(|o| o.state == "refused" && o.why.as_deref() == Some("declined")));
    assert!(!b.s.has_work(b.l).unwrap() && a.files("out").is_empty() && b.files("in").is_empty());
}

#[test]
fn from_me_it_comes_without_a_question_and_replaces_nothing() {
    let (a, b) = pair(Ring::Me);
    std::fs::write(b.d.0.join("in/a.txt"), b"mine").unwrap();
    std::os::unix::fs::symlink("/nowhere", b.d.0.join("in/a (2).txt")).unwrap();
    a.send("../../a.txt", b"one");
    a.send("a.txt", b"");
    go(&a, &b).unwrap();
    std::fs::remove_file(b.d.0.join("in/a (2).txt")).unwrap();
    let f = b.files("in");
    assert_eq!(f.len(), 3, "{:?}", f.keys());
    assert_eq!(f["a.txt"], b"mine");
    assert!(f.contains_key("a (3).txt") && f.contains_key("a (4).txt"));
}

#[test]
fn withdrawn_ended_and_removed_leave_no_file() {
    let (a, b) = pair(Ring::Me);
    for how in 0..3 {
        a.send("big", &noise(900_000));
        let _ = talk((&a.s, a.l), (&b.s, b.l), Some(14));
        assert_eq!((a.files("out").len(), b.files("in").len()), (1, 1), "half of it is there");
        match how {
            0 => a.s.withdraw(&a.s.outbox().unwrap()[0].id).unwrap(),
            1 => assert!(a.s.age(31 * 86_400).unwrap()),
            _ => {
                a.s.remove_link(a.l).unwrap();
                b.s.remove_link(b.l).unwrap();
            }
        }
        if how < 2 {
            go(&a, &b).unwrap();
        }
        assert!(a.files("out").is_empty() && b.files("in").is_empty(), "{how}");
    }
}

#[test]
fn at_most_twenty_questions() {
    let (a, b) = pair(Ring::Friend);
    for i in 0..25 {
        a.send(&format!("{i}"), b"x");
    }
    go(&a, &b).unwrap();
    assert_eq!(b.s.coming().unwrap().len(), 20);
    assert_eq!(a.s.outbox().unwrap().iter().filter(|o| o.why.as_deref() == Some("too-many")).count(), 5);
}

/// Nobody has room for this one: the person is asked all the same, and a yes says why it can't be.
#[test]
fn no_room_is_told_to_the_person() {
    use circles_core::cbor::{message, open, Value::*};
    let (_, b) = pair(Ring::Me);
    let (mut t, _) = circles_core::talk::Talk::new(&b.s, b.l, false).unwrap();
    let roles = Array(vec![Text("send".into()), Text("receive".into())]);
    let c = Map(vec![("id".into(), Text(CAP.into())), ("major".into(), Uint(1)), ("roles".into(), roles)]);
    let v = vec![("v", Uint(1)), ("ring", Text("me".into())), ("caps", Array(vec![c]))];
    t.read(&b.s, &message("hello", v)).unwrap();
    let about = Map(vec![("name".into(), Text("huge".into()))]);
    let v = vec![
        ("id", Bytes(vec![1; 16])),
        ("cap", Text(CAP.into())),
        ("major", Uint(1)),
        ("len", Uint(1 << 40)),
        ("hash", Bytes(vec![1; 32])),
        ("about", about),
    ];
    assert_eq!(open(&t.read(&b.s, &message("offer", v)).unwrap()[0]).unwrap().0, "later");
    let q = b.s.coming().unwrap();
    assert_eq!(b.s.answer(b.l, &q[0].id, true).unwrap_err(), "room");
    assert_eq!(b.s.coming().unwrap().len(), 1, "room can be made, then yes works");
}

#[test]
fn a_missing_file_isnt_sent_and_a_folder_neither() {
    let a = side(Ring::Me);
    let out = a.d.0.join("out");
    for p in ["nothing", "in"] {
        assert_eq!(copy(&out, &a.d.0.join(p)).err().unwrap(), "no-file");
    }
    assert!(a.files("out").is_empty());
}

/// An account of the version before, with a link and a doodle that waits.
#[test]
fn an_older_store_is_brought_up_to_date() {
    let d = Dir::new();
    {
        let c = rusqlite::Connection::open(d.0.join("db")).unwrap();
        c.execute_batch(include_str!("version1.sql")).unwrap();
    }
    let s = open(&d.0);
    assert!(s.is_on(1, CAP).unwrap() && !s.is_on(1, "test.any").unwrap(), "new ones on, a choice stays");
    assert_eq!((s.outbox().unwrap().len(), s.links().unwrap()[0].name.as_str()), (1, "Lena"));
    drop(s);
    open(&d.0);
}

/// Files and small messages both ways, cut and with power failures and restarts at random steps: each
/// arrives once and unharmed.
#[test]
fn nothing_is_lost_or_doubled() {
    std::thread::scope(|s| (0..4).for_each(|_| drop(s.spawn(rounds))));
}

fn rounds() {
    let (mut a, mut b) = pair(Ring::Me);
    let (mut want_a, mut want_b, mut cuts) = (vec![], vec![], 0);
    for round in 0..30 {
        for (s, want) in [(&a, &mut want_b), (&b, &mut want_a)] {
            let big = if round % 8 == 0 { 800_000 } else { 5000 };
            let x = noise(u32::from_be_bytes(random()) as usize % big);
            s.send("same name.bin", &x);
            s.s.send(s.l, "test.any", &random::<16>()).unwrap();
            want.push(x);
        }
        for _ in 0..random::<1>()[0] % 12 {
            let r = u32::from_be_bytes(random());
            match r % 3 {
                0 => a.s.fuse.set(Some(r / 3 % 40)),
                1 => b.s.fuse.set(Some(r / 3 % 40)),
                _ => {}
            }
            let (x, y) = if r & 64 == 0 { (&a, &b) } else { (&b, &a) };
            let failed = talk((&x.s, x.l), (&y.s, y.l), Some(r / 90 % 50)).is_err();
            cuts += failed as u32;
            a.s.fuse.set(None);
            b.s.fuse.set(None);
            if failed && r & 0x3000 == 0 {
                a.restart();
                b.restart();
            }
        }
    }
    go(&a, &b).unwrap();
    assert!(cuts > 25, "only {cuts} cuts");
    for (s, mut want) in [(&a, want_a), (&b, want_b)] {
        let mut got: Vec<_> = s.files("in").into_values().collect();
        got.sort();
        want.sort();
        assert_eq!(got.len(), want.len());
        assert!(got == want);
        assert!(s.files("out").is_empty());
        assert_eq!(s.s.inbox().unwrap().len(), 2 * want.len());
    }
}
