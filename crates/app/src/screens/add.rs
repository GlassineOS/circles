// SPDX-License-Identifier: GPL-2.0-or-later
//! "Add someone": who is there, the seven pictures one person shows and the other taps, the
//! choice of the ring.

use super::home::card;
use super::{word, Frame};
use crate::model::Model;
use crate::pictures;
use crate::state::{Stage, State, Why};
use crate::ui::{wrap, Action, BoxKind, Btn, Builder, Colour, FontKind, Measure, Page, Rect, Scene, GAP, PAD};

const SLOTS: usize = 7;
const COLS: usize = 4;
/// between the cells of the grid: less than elsewhere, so that the pictures are large
const TIGHT: f64 = 8.0;

pub fn add(m: &mut dyn Measure, md: &Model, s: &State, f: Frame) -> Scene {
    let title = tr!("Add someone");
    let mut p = Page::new(m, f.tap, f.w, f.h);
    let Some(add) = &s.add else {
        if !md.add.seen {
            p.para(tr!("One moment…"), FontKind::Body, Colour::Ink);
            return p.finish(true, title, None, Vec::new(), 0);
        }
        p.para(tr!("This page closed because nothing happened for a while."), FontKind::Body, Colour::Ink);
        let footer = vec![Btn::primary(tr!("Open again"), Action::AddAgain)];
        return p.finish(true, title, None, footer, 0);
    };
    let name = add.name.as_str();
    match &add.stage {
        Stage::Looking { found, asks, .. } => {
            for (id, who) in asks {
                let lines = [(tr!("{name} wants to connect with you.", name = who), FontKind::Body, Colour::Ink)];
                let btns = vec![
                    Btn::primary(tr!("Yes"), Action::Accept(id.clone())),
                    Btn::new(tr!("No"), Action::Decline(id.clone())),
                ];
                p.block(|b, x, w| card(b, x, w, &lines, btns, None));
            }
            let both =
                tr!("Sit together, so that you can see each other's screens. Open “Add someone” on both devices.");
            p.para(both, FontKind::Body, Colour::Ink);
            let seen = [(tr!("Others see you as {name}", name = name), FontKind::Body, Colour::Ink)];
            p.block(|b, x, w| card(b, x, w, &seen, vec![Btn::new(tr!("Change name"), Action::MyName)], None));
            for (id, who) in found {
                let lines = [(who.clone(), FontKind::Title, Colour::Ink)];
                let btns = vec![Btn::primary(tr!("Connect"), Action::Connect(id.clone()))];
                p.block(|b, x, w| card(b, x, w, &lines, btns, None));
            }
            if found.is_empty() && asks.is_empty() {
                p.para(tr!("Nobody found yet."), FontKind::Body, Colour::Sub);
                if md.add.hint {
                    let t = tr!("Check that both devices are on the same Wi-Fi. Some networks, often guest networks, keep devices apart.");
                    p.para(t, FontKind::Body, Colour::Ink);
                }
            }
            p.finish(true, title, None, Vec::new(), md.body_page)
        }
        Stage::Asking => {
            p.para(&tr!("Waiting for {name} to say yes.", name = name), FontKind::Body, Colour::Ink);
            p.para(tr!("Ask them to look at their screen."), FontKind::Body, Colour::Ink);
            p.finish(true, title, None, Vec::new(), 0)
        }
        Stage::Show(pics) => show(m, name, pics, f),
        Stage::Tap(grid) => tap(m, name, grid, &md.add.taps, f),
        Stage::Confirm => confirm(p, md, name),
        Stage::Failed(why) => {
            let t = match why {
                Why::Pictures => tr!("The pictures didn't match, or one was missing. Nothing was connected. Check that you picked the right device."),
                Why::Time => tr!("It took too long. Nothing was connected."),
                Why::Network => tr!("The connection was lost. Check that both devices are on the same Wi-Fi."),
                Why::Same => tr!("You are already connected with this device."),
            };
            p.para(t, FontKind::Body, Colour::Ink);
            let footer = vec![Btn::primary(tr!("Try again"), Action::AddAgain)];
            p.finish(true, title, None, footer, 0)
        }
        Stage::Other => word(m, f, tr!("One moment…"), Some(Btn::new(tr!("Back"), Action::Back))),
    }
}

fn confirm(mut p: Page, md: &Model, name: &str) -> Scene {
    p.para(&tr!("Who is {name}?", name = name), FontKind::Title, Colour::Ink);
    let choices = [
        (false, tr!("Friend"), tr!("You can send each other doodles.").to_string()),
        (
            true,
            tr!("Me"),
            tr!("My own device. You can send doodles both ways. This only counts if it is picked on both.").to_string(),
        ),
    ];
    for (me, label, what) in choices {
        let chosen = md.add.ring == Some(me);
        let mark = if chosen { tr!("Chosen") } else { tr!("Tap to choose") };
        let lines = [
            (label.to_string(), FontKind::Title, Colour::Ink),
            (what, FontKind::Body, Colour::Ink),
            (mark.to_string(), FontKind::Small, Colour::Sub),
        ];
        p.block(|b, x, w| {
            let h = card(b, x, w, &lines, Vec::new(), Some(Action::Ring(me)));
            if chosen {
                b.frame(Rect::new(x, 0.0, w, h), 5.0, Colour::Ink);
            }
            h
        });
    }
    let mut footer = Vec::new();
    if md.add.confirmed {
        p.para(&tr!("Waiting for {name}…", name = name), FontKind::Body, Colour::Ink);
    } else {
        footer.push(Btn::primary(tr!("Confirm"), Action::Confirm).when(md.add.ring.is_some()));
    }
    p.finish(true, tr!("Add someone"), None, footer, md.body_page)
}

/// The lines of a picture's name in a cell `w` wide.
fn name_lines(b: &mut Builder, i: u8, w: f64) -> Vec<String> {
    wrap(b.m, FontKind::Small, pictures::name(i), w - 4.0)
}

/// A picture with its name under it, as large as the cell and its own name allow.
fn cell(b: &mut Builder, r: Rect, i: u8) {
    let names = name_lines(b, i, r.w).len();
    let lh = b.lh(FontKind::Small);
    let side = (r.w - 12.0).min(r.h - names as f64 * lh - 10.0).max(8.0);
    let top = r.y + ((r.h - side - 4.0 - names as f64 * lh) / 2.0).max(0.0);
    b.picture(Rect::new(r.x + (r.w - side) / 2.0, top, side, side), i, Colour::Ink);
    for (k, l) in name_lines(b, i, r.w).iter().enumerate() {
        b.text(r.x + r.w / 2.0, top + side + 4.0 + k as f64 * lh, l, FontKind::Small, Colour::Ink, true, r.w);
    }
}

fn most_lines(b: &mut Builder, pics: &[u8], w: f64) -> usize {
    pics.iter().map(|&i| name_lines(b, i, w).len()).max().unwrap_or(1)
}

fn scene(b: Builder, window: Rect) -> Scene {
    Scene { items: b.items, hits: b.hits, window, canvas: None, wanted: Vec::new(), page: (0, 1) }
}

fn show(m: &mut dyn Measure, name: &str, pics: &[u8; 7], f: Frame) -> Scene {
    let window = Rect::new(0.0, 0.0, f.w, f.h);
    let mut b = Builder::new(m, f.tap);
    b.fill(window);
    let cw = (f.w - 2.0 * PAD).min(900.0);
    let x = ((f.w - cw) / 2.0).floor();
    let mut y = Page::header(&mut b, x, cw, true, &tr!("Show this to {name}", name = name), None);
    let t = tr!("Look at each other's screens. They tap these pictures on their screen, in this order.");
    y += b.para(x, y, cw, t, FontKind::Body, Colour::Ink, false) + GAP;
    // four and three
    let w = ((cw - GAP * 3.0) / 4.0).floor();
    let small = b.lh(FontKind::Small);
    let names = most_lines(&mut b, pics, w);
    let head = small + 2.0;
    let h = ((f.h - PAD - y - GAP) / 2.0).min(w + names as f64 * small + head + 12.0).floor();
    let top = y + ((f.h - PAD - y - 2.0 * h - GAP) / 3.0).max(0.0);
    for (k, &i) in pics.iter().enumerate() {
        let (row, col) = (k / 4, k % 4);
        let shift = if row == 1 { (w + GAP) / 2.0 } else { 0.0 };
        let r = Rect::new(x + shift + col as f64 * (w + GAP), top + row as f64 * (h + GAP), w, h);
        b.boxed(r, BoxKind::Card);
        b.text(r.x + 8.0, r.y + 2.0, &format!("{}.", k + 1), FontKind::Small, Colour::Ink, false, w);
        cell(&mut b, Rect::new(r.x, r.y + head, r.w, r.h - head), i);
    }
    scene(b, window)
}

fn tap(m: &mut dyn Measure, name: &str, grid: &[u8; 16], taps: &[u8], f: Frame) -> Scene {
    let window = Rect::new(0.0, 0.0, f.w, f.h);
    let mut b = Builder::new(m, f.tap);
    b.fill(window);
    let wide = f.w > f.h * 1.1;
    let cw = f.w - 2.0 * PAD;
    let cw = if wide { cw } else { cw.min(720.0) };
    let x = ((f.w - cw) / 2.0).floor();
    let top = Page::header(&mut b, x, cw, true, &tr!("Tap {name}'s pictures", name = name), None);
    // beside the grid in a wide window, above and below it in a tall one
    let side = if wide { (cw * 0.38).floor() } else { cw };
    let sx = if wide { x + cw - side } else { x };
    let gw = if wide { cw - side - 2.0 * GAP } else { cw };
    let cellw = ((gw - TIGHT * (COLS - 1) as f64) / COLS as f64).floor();
    let how = tr!("Look at their screen. Tap their seven pictures in the same order. A picture can come twice.");
    let mut y = top;
    y += b.para(sx, y, side, how, FontKind::Small, Colour::Ink, false) + GAP;

    // the seven places
    let slot = ((side - 6.0 * 4.0) / SLOTS as f64).floor().min(72.0);
    let x0 = sx + ((side - 7.0 * slot - 6.0 * 4.0) / 2.0).floor();
    for k in 0..SLOTS {
        let r = Rect::new(x0 + k as f64 * (slot + 4.0), y, slot, slot);
        b.frame(r, if k < taps.len() { 3.0 } else { 1.0 }, Colour::Ink);
        match taps.get(k) {
            Some(&i) => b.picture(r.grow(-slot * 0.12), i, Colour::Ink),
            None => {
                let lh = b.lh(FontKind::Small);
                let at = format!("{}", k + 1);
                b.text(r.x + slot / 2.0, r.y + (slot - lh) / 2.0, &at, FontKind::Small, Colour::Sub, true, slot);
            }
        }
    }
    y += slot + GAP;

    let take = tr!("Take back");
    let missing = tr!("A picture is missing");
    let names = most_lines(&mut b, grid, cellw);
    let small = b.lh(FontKind::Small);
    let want = cellw + names as f64 * small + 4.0;
    let (take_r, grid_y, cellh, missing_r);
    if wide {
        grid_y = top;
        cellh = ((f.h - PAD - grid_y - 3.0 * TIGHT) / 4.0).min(want).floor();
        take_r = Rect::new(sx, y, side, f.tap);
        let mh = cellh.max(f.tap);
        missing_r = Rect::new(sx, (y + f.tap + GAP).max(f.h - PAD - mh), side, mh);
    } else {
        grid_y = y;
        // the grid's four rows, and one more with the two buttons, as high as a picture
        let free = f.h - PAD - grid_y - 4.0 * TIGHT;
        cellh = (free / 5.0).min(want).floor();
        let after = grid_y + 4.0 * (cellh + TIGHT);
        let half = ((cw - GAP) / 2.0).floor();
        let bh = cellh.max(f.tap);
        take_r = Rect::new(x, after, half, bh);
        missing_r = Rect::new(x + cw - half, after, half, bh);
    }
    for (k, &i) in grid.iter().enumerate() {
        let (row, col) = (k / COLS, k % COLS);
        let r = Rect::new(x + col as f64 * (cellw + TIGHT), grid_y + row as f64 * (cellh + TIGHT), cellw, cellh);
        b.boxed(r, BoxKind::Button);
        cell(&mut b, r, i);
        b.hit(r, Action::Tap(k));
    }
    let can = !taps.is_empty() && taps.len() < SLOTS;
    b.button(take_r, take, false, can.then_some(Action::TakeBack));
    if taps.len() == SLOTS {
        let t = tr!("Sent. Wait for {name}.", name = name);
        b.button(missing_r, &t, false, None);
    } else {
        b.button(missing_r, missing, false, Some(Action::Missing));
    }
    scene(b, window)
}
