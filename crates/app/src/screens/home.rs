// SPDX-License-Identifier: GPL-2.0-or-later
//! The first page: my name, what happened to what was sent, my people, the doodles that came.

use super::Frame;
use crate::model::Model;
use crate::state::{Link, OutState, State};
use crate::ui::{Action, BoxKind, Btn, Builder, Colour, FontKind, Measure, Page, Rect, Scene, GAP};

const INSIDE: f64 = 12.0;
/// the side a small doodle likes to have
const THUMB: f64 = 140.0;

/// What happened to what was sent, a line for each person and kind.
fn news(s: &State) -> Vec<String> {
    let mut kinds: Vec<(OutState, &str, usize)> = Vec::new();
    for o in s.outbox.iter().filter(|o| o.state != OutState::Waiting) {
        match kinds.iter_mut().find(|k| k.0 == o.state && k.1 == o.link) {
            Some(k) => k.2 += 1,
            None => kinds.push((o.state, &o.link, 1)),
        }
    }
    kinds.iter().map(|&(state, link, n)| outcome(state, &s.title(link), n)).collect()
}

/// How `n` doodles for `name` went, in words.
pub fn outcome(state: OutState, name: &str, n: usize) -> String {
    match (state, n) {
        (OutState::Delivered, 1) => tr!("Delivered to {name}.", name = name),
        (OutState::Delivered, _) => tr!("{n} doodles delivered to {name}.", n = n, name = name),
        (OutState::Refused, 1) => tr!("{name} didn't accept a doodle.", name = name),
        (OutState::Refused, _) => tr!("{name} didn't accept {n} doodles.", name = name, n = n),
        (OutState::Ended, 1) => {
            tr!("A doodle for {name} waited too long and was dropped. It may have arrived.", name = name)
        }
        (OutState::Ended, _) => {
            tr!("{n} doodles for {name} waited too long and were dropped. They may have arrived.", n = n, name = name)
        }
        (OutState::Waiting, _) => waits(name),
    }
}

pub fn waits(name: &str) -> String {
    tr!("{name} will get this when you're next on the same Wi-Fi", name = name)
}

/// A card around `lines` (text, font, colour) with buttons under them.
pub fn card(
    b: &mut Builder,
    x: f64,
    w: f64,
    lines: &[(String, FontKind, Colour)],
    btns: Vec<Btn>,
    tap: Option<Action>,
) -> f64 {
    let iw = w - 2.0 * INSIDE;
    let lay = |b: &mut Builder| {
        let mut y = INSIDE;
        for (s, font, colour) in lines {
            // a name is cut, a sentence wraps
            y += if *font == FontKind::Title {
                b.text(x + INSIDE, y, s, *font, *colour, false, iw) + 2.0
            } else {
                b.para(x + INSIDE, y, iw, s, *font, *colour, false) + 2.0
            };
        }
        if !btns.is_empty() {
            y += GAP - 2.0;
            y += crate::ui::row(b, x + INSIDE, Some(y), iw, &btns);
        }
        (y + INSIDE).max(b.tap)
    };
    let mut probe = Builder::new(b.m, b.tap);
    let h = lay(&mut probe);
    let r = Rect::new(x, 0.0, w, h);
    b.boxed(r, BoxKind::Card);
    lay(b);
    if let Some(a) = tap {
        b.hit(r, a);
    }
    h
}

fn person(p: &mut Page, s: &State, l: &Link) {
    let name = s.title(&l.id);
    let mut tags = vec![if l.me { tr!("Me") } else { tr!("Friend") }];
    if l.here {
        tags.push(tr!("Here"));
    }
    if l.new {
        tags.push(tr!("New"));
    }
    let mut lines =
        vec![(name.clone(), FontKind::Title, Colour::Ink), (tags.join(" · "), FontKind::Small, Colour::Sub)];
    let mut btns = Vec::new();
    if !l.active {
        lines.push((tr!("Waiting for {name} to confirm", name = name), FontKind::Body, Colour::Ink));
        btns.push(Btn::new(tr!("Withdraw"), Action::Withdraw(l.id.clone())));
    } else if l.waiting > 0 {
        lines.push((waits(&name), FontKind::Small, Colour::Ink));
    }
    // one that isn't usable yet has its button only
    let open = l.active.then(|| Action::Person(l.id.clone()));
    p.block(|b, x, w| card(b, x, w, &lines, btns, open));
}

fn doodles(p: &mut Page, md: &Model, s: &State) {
    let n = (((p.cw + GAP) / (THUMB + GAP)).floor() as usize).max(2);
    let side = ((p.cw - GAP * (n - 1) as f64) / n as f64).floor();
    for (k, chunk) in s.doodles.chunks(n).enumerate() {
        p.block(|b, x, w| {
            let mut y = 0.0;
            if k == 0 {
                y += b.para(x, y, w, tr!("Doodles"), FontKind::Small, Colour::Sub, false) + 4.0;
            }
            let lh = b.lh(FontKind::Small);
            for (i, d) in chunk.iter().enumerate() {
                let r = Rect::new(x + i as f64 * (side + GAP), y, side, side);
                match md.thumbs.get(&d.id) {
                    Some(g) => b.doodle(r, g.clone()),
                    None => b.wanted.push(d.id.clone()),
                }
                b.frame(r.grow(1.0), if d.seen { 1.0 } else { 4.0 }, if d.seen { Colour::Sub } else { Colour::Ink });
                let mut under = s.title(&d.link);
                if !d.seen {
                    under = tr!("New: {name}", name = under);
                }
                b.text(r.x + side / 2.0, r.bottom() + 4.0, &under, FontKind::Small, Colour::Ink, true, side);
                b.hit(Rect::new(r.x, r.y, side, side + 4.0 + lh), Action::OpenDoodle(d.id.clone()));
            }
            y + side + 4.0 + lh
        });
    }
}

pub fn home(m: &mut dyn Measure, md: &Model, s: &State, f: Frame) -> Scene {
    let mut p = Page::new(m, f.tap, f.w, f.h);
    if let Some(n) = &md.notice {
        p.para(n, FontKind::Body, Colour::Ink);
    }
    if s.hidden {
        let lines = [(tr!("You are hidden. Nothing is sent or received.").to_string(), FontKind::Body, Colour::Ink)];
        p.block(|b, x, w| card(b, x, w, &lines, vec![Btn::new(tr!("Stop hiding"), Action::ShowAgain)], None));
    }
    if s.new_keys {
        let t = tr!("This device has new keys, so earlier connections are gone. Add your people again.");
        let lines = [(t.to_string(), FontKind::Body, Colour::Ink)];
        p.block(|b, x, w| card(b, x, w, &lines, Vec::new(), None));
    }
    let news = news(s);
    if !news.is_empty() {
        let lines: Vec<_> = news.into_iter().map(|t| (t, FontKind::Body, Colour::Ink)).collect();
        p.block(|b, x, w| card(b, x, w, &lines, vec![Btn::new(tr!("OK"), Action::NewsOk)], None));
    }
    if s.links.is_empty() {
        let t = tr!("Connect with someone who sits next to you. Then you can send each other doodles. Start with “Add someone” on both devices.");
        p.para(t, FontKind::Body, Colour::Ink);
    }
    for l in &s.links {
        person(&mut p, s, l);
    }
    doodles(&mut p, md, s);
    let footer = vec![
        Btn::primary(tr!("Draw a doodle"), Action::OpenDraw).when(s.takers().next().is_some()),
        Btn::new(tr!("Add someone"), Action::OpenAdd),
    ];
    let me = Btn::new(tr!("Name: {name}", name = s.name), Action::MyName);
    p.finish(false, tr!("Circles"), Some(me), footer, md.body_page)
}
