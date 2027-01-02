// SPDX-License-Identifier: GPL-2.0-or-later
//! Linking, with someone on the network who changes, repeats and replaces messages (section 10).
use circles_core::link::{good_name, Attempt, Msg, Peer, Pipe};
use circles_core::{random, Keys, Res};

fn peer(name: &str) -> Peer {
    Peer { name: name.into(), key: Keys::new().public }
}

fn pipes() -> (Pipe, Pipe) {
    let (mut a, m1) = Pipe::new(true).unwrap();
    let (mut b, _) = Pipe::new(false).unwrap();
    let m2 = b.shake(&m1.unwrap()).unwrap().unwrap();
    a.shake(&m2).unwrap();
    assert_eq!(a.hash, b.hash);
    (a, b)
}

/// Both persons tap what the other screen shows. `harm` may change a message on its way.
fn run(hash: [[u8; 32]; 2], mut harm: impl FnMut(usize, Msg) -> Msg) -> [Res<Option<Peer>>; 2] {
    let (clara, lena) = (peer("Clara"), peer("Lena"));
    let (mut a, start) = Attempt::first(clara, hash[0], "Lena").unwrap();
    let mut b = match Attempt::second(lena, hash[1], &harm(1, start)) {
        Ok(b) => b,
        Err(e) => return [Ok(None), Err(e)],
    };
    let mut go = || -> Res<()> {
        let m2 = b.accept()?;
        let m3 = a.read(harm(2, m2))?.ok_or("no key")?;
        let m4 = b.read(harm(3, m3))?.ok_or("no key")?;
        a.read(harm(4, m4))?;
        let (pa, pb) = (a.pictures().unwrap(), b.pictures().unwrap());
        assert!(!a.may_choose(), "the first side taps last");
        let taps: Vec<u8> = pa.iter().copied().filter(|x| b.grid().contains(x)).collect();
        let m5 = b.choose(&taps)?;
        a.read(harm(5, m5))?;
        let taps: Vec<u8> = pb.iter().copied().filter(|x| a.grid().contains(x)).collect();
        let m6 = a.choose(&taps)?;
        b.read(harm(6, m6))?;
        Ok(())
    };
    let r = go();
    let f = |p: Option<&Peer>| match (p, &r) {
        (None, Err(e)) => Err(e.clone()),
        (p, _) => Ok(p.cloned()),
    };
    [f(a.peer()), f(b.peer())]
}

#[test]
fn two_people_link() {
    let (mut a, mut b) = pipes();
    let [x, y] = run([a.hash, b.hash], |_, m| {
        // through the outer channel, both ways
        let over = a.seal(&m).unwrap();
        let back = b.open(&over).unwrap();
        let over = b.seal(&back).unwrap();
        a.open(&over).unwrap()
    });
    assert_eq!((x.unwrap().unwrap().name, y.unwrap().unwrap().name), ("Lena".into(), "Clara".into()));
}

#[test]
fn a_changed_message_never_links_to_someone_else() {
    let h = random();
    for n in 1..=6 {
        for _ in 0..200 {
            let mut keys = vec![];
            let r = run([h, h], |i, m| {
                if let Msg::Identity { key, .. } = &m {
                    keys.push(*key);
                }
                if i != n {
                    return m;
                }
                let mut b = m.pack();
                let at = u16::from_be_bytes(random()) as usize % (b.len() - 1) + 1;
                b[at] ^= random::<1>()[0] | 1;
                Msg::unpack(&b).unwrap_or(m)
            });
            for p in r.into_iter().flatten().flatten() {
                assert!(keys.contains(&p.key), "message {n}: linked with a key nobody vouched for");
            }
        }
    }
    // the cases in which something really was changed
    for n in 2..=6 {
        let r = run([h, h], |i, m| match m {
            Msg::Commit(mut c) if i == n => {
                c[0] ^= 1;
                Msg::Commit(c)
            }
            Msg::Key(mut k) if i == n => {
                k[3] ^= 1;
                Msg::Key(k)
            }
            Msg::Identity { name, mut key, mac } if i == n => {
                key[5] ^= 1;
                Msg::Identity { name, key, mac }
            }
            m => m,
        });
        // after message 6 the first side is done: it has the right key, and its link never gets
        // confirmed
        assert!(!matches!(r[1], Ok(Some(_))), "message {n}");
        assert!(n == 6 || !matches!(r[0], Ok(Some(_))), "message {n}");
    }
}

#[test]
fn another_channel_shows_other_pictures() {
    let r = run([random(), random()], |_, m| m);
    assert!(r.iter().all(|x| !matches!(x, Ok(Some(_)))));
}

/// Someone in the middle runs one attempt with each side, with keys of their own. Their pictures are
/// refused every time. That one is missing in the grid is how a person sees it, and nearly always so:
/// all seven are there by chance in about 1 of 16,000 attempts.
#[test]
fn someone_in_the_middle_shows_in_the_grid() {
    let (mut there, mut all) = (0, 0);
    for _ in 0..300 {
        let (ha, hb) = (random(), random());
        let (mut a, s) = Attempt::first(peer("Clara"), ha, "Lena").unwrap();
        let mut ma = Attempt::second(peer("Lena"), ha, &s).unwrap();
        let (mut mb, s) = Attempt::first(peer("Clara"), hb, "Lena").unwrap();
        let mut b = Attempt::second(peer("Lena"), hb, &s).unwrap();
        for (first, second) in [(&mut a, &mut ma), (&mut mb, &mut b)] {
            let m2 = second.accept().unwrap();
            let m3 = first.read(m2).unwrap().unwrap();
            let m4 = second.read(m3).unwrap().unwrap();
            first.read(m4).unwrap();
        }
        let n = a.pictures().unwrap().iter().filter(|x| b.grid().contains(x)).count();
        there += n;
        all += usize::from(n == 7);
        assert!(b.choose(&a.pictures().unwrap()).is_err());
        assert!(b.peer().is_none() && !b.may_choose());
    }
    assert!((300..900).contains(&there), "{there} of 2100 pictures were in the grid");
    assert!(all < 3, "all seven were in the grid {all} times of 300");
}

#[test]
fn the_grid_has_the_right_ones_and_never_says_so() {
    for _ in 0..200 {
        let h = random();
        let (mut a, s) = Attempt::first(peer("Clara"), h, "Lena").unwrap();
        let mut b = Attempt::second(peer("Lena"), h, &s).unwrap();
        let m2 = b.accept().unwrap();
        let m3 = a.read(m2).unwrap().unwrap();
        let m4 = b.read(m3).unwrap().unwrap();
        a.read(m4).unwrap();
        assert_eq!(a.pictures(), b.pictures());
        for g in [a.grid(), b.grid()] {
            let mut u = g.to_vec();
            u.sort_unstable();
            u.dedup();
            assert!(g.len() == 16 && u.len() == 16 && g.iter().all(|x| *x < 64));
            assert!(a.pictures().unwrap().iter().all(|x| g.contains(x)));
        }
        let mut wrong = a.pictures().unwrap();
        wrong.swap(0, 1);
        if wrong != a.pictures().unwrap() {
            assert!(b.choose(&wrong).is_err(), "the order counts");
        }
    }
}

#[test]
fn no_side_vouches_before_its_person_chose() {
    let h = random();
    let (mut a, s) = Attempt::first(peer("Clara"), h, "Lena").unwrap();
    assert!(a.choose(&[0; 7]).is_err() && a.peer().is_none());
    let mut b = Attempt::second(peer("Lena"), h, &s).unwrap();
    assert!(b.read(Msg::Key([7; 32])).is_err(), "a key before the yes");
    assert!(b.accept().is_err(), "an error ends it for good");
}

#[test]
fn names_that_could_mislead_are_refused() {
    for n in ["", " ", "a\nb", "a\u{202e}b", "\u{200b}", "a\u{feff}", "x\u{7}", &"ä".repeat(33)] {
        assert!(!good_name(n), "{n:?}");
    }
    for n in ["Lena", "Lenas Reader 2", "Zoë 🎈", "李雷", &"ä".repeat(32)] {
        assert!(good_name(n), "{n:?}");
    }
    for _ in 0..20_000 {
        let b: [u8; 130] = random();
        for l in [33, 82, 130] {
            let _ = Msg::unpack(&b[..l]);
        }
    }
}

/// Points of low order: with them every exchange gives zeros, whoever has the private key.
#[test]
fn a_key_that_shares_no_secret_is_refused() {
    let low = [
        "0000000000000000000000000000000000000000000000000000000000000000",
        "0100000000000000000000000000000000000000000000000000000000000000",
        "e0eb7a7c3b41b8ae1656e3faf19fc46ada098deb9c32b1fd866205165f49b800",
        "5f9c95bca3508c24b1d0b1559c83ef5b04445cc4581c8e86d8224eddd09f1157",
        "ecffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff7f",
        "edffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff7f",
        "eeffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff7f",
    ];
    for k in low {
        let key: [u8; 32] = circles_core::unhex(k).unwrap().try_into().unwrap();
        let (a, b) = pipes();
        let (mut f, start) = Attempt::first(Peer { name: "Lena".into(), key }, a.hash, "Clara").unwrap();
        let mut s = Attempt::second(peer("Clara"), b.hash, &start).unwrap();
        let commit = s.accept().unwrap();
        let fk = f.read(commit).unwrap().unwrap();
        let sk = s.read(fk).unwrap().unwrap();
        f.read(sk).unwrap();
        let taps = s.pictures().unwrap();
        f.read(s.choose(&taps).unwrap()).unwrap();
        let bad = f.choose(&taps).unwrap();
        assert!(s.read(bad).is_err(), "{k}");
        assert!(s.peer().is_none(), "{k}");
    }
}
