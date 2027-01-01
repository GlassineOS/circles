// SPDX-License-Identifier: GPL-2.0-or-later
//! The drawing page, and who gets the drawing.

use super::home::card;
use super::Frame;
use crate::doodle::WIDTHS;
use crate::model::Model;
use crate::state::State;
use crate::ui::{Action, Btn, Builder, Colour, FontKind, Measure, Page, Rect, Scene, GAP, PAD};

/// One of the tools: a button with a label, or with a dot as wide as a line.
enum Tool {
    Width(usize),
    Button(Btn, bool),
}

fn tools(md: &Model) -> [Tool; 8] {
    let button = |b: Btn, on| Tool::Button(b, on);
    [
        Tool::Width(0),
        Tool::Width(1),
        Tool::Width(2),
        button(Btn::new(tr!("Eraser"), Action::Eraser), md.eraser),
        button(Btn::new(tr!("Back"), Action::Back), false),
        // these three are always there: ink goes onto the canvas without the page being laid out again
        button(Btn::new(tr!("Undo"), Action::Undo), false),
        button(Btn::new(tr!("Clear"), Action::Clear), false),
        button(Btn::primary(tr!("Send"), Action::Choose), false),
    ]
}

fn place(b: &mut Builder, md: &Model, t: &Tool, r: Rect) {
    match t {
        Tool::Width(i) => {
            b.button(r, "", false, Some(Action::Width(*i)));
            let on = !md.eraser && md.width == *i;
            b.dot(r.x + r.w / 2.0, r.y + r.h / 2.0 - 2.0, (WIDTHS[*i] as f64 * 0.8).max(3.0), Colour::Ink);
            if on {
                chosen(b, r);
            }
        }
        Tool::Button(t, on) => {
            b.button(r, &t.label, t.primary, t.action.clone());
            if *on {
                chosen(b, r);
            }
        }
    }
}

/// The tool in use: a thick frame.
fn chosen(b: &mut Builder, r: Rect) {
    b.frame(r, 4.0, Colour::Ink);
}

pub fn draw(m: &mut dyn Measure, md: &Model, f: Frame) -> Scene {
    let window = Rect::new(0.0, 0.0, f.w, f.h);
    let mut b = Builder::new(m, f.tap);
    b.fill(window);
    let tools = tools(md);
    let wide = f.w > f.h;
    let cols = if wide { 2 } else { 4 };
    let rows = tools.len() / cols;
    let bw = if wide {
        let widest = tools.iter().filter_map(|t| match t {
            Tool::Button(x, _) => Some(b.button_w(&x.label)),
            Tool::Width(_) => None,
        });
        widest.fold(f.tap * 1.5, f64::max).min(180.0)
    } else {
        ((f.w.min(720.0) - 2.0 * PAD - 3.0 * GAP) / 4.0).floor()
    };
    let bh = tools
        .iter()
        .map(|t| match t {
            Tool::Button(x, _) => b.button_h(&x.label, bw),
            Tool::Width(_) => f.tap,
        })
        .fold(f.tap, f64::max);
    let (tw, th) = (cols as f64 * (bw + GAP) - GAP, rows as f64 * (bh + GAP) - GAP);
    let (canvas, tx, ty) = if wide {
        let side = (f.h - 2.0 * PAD).min(f.w - 3.0 * PAD - tw).floor();
        let x = ((f.w - side - PAD - tw) / 2.0).floor();
        let y = ((f.h - side) / 2.0).floor();
        (Rect::new(x, y, side, side), x + side + PAD, y + side - th)
    } else {
        let side = (f.w - 2.0 * PAD).min(f.h - 3.0 * PAD - th).floor();
        let y = ((f.h - side - PAD - th) / 2.0).floor();
        (Rect::new(((f.w - side) / 2.0).floor(), y, side, side), ((f.w - tw) / 2.0).floor(), y + side + PAD)
    };
    b.canvas(canvas, md.canvas.version);
    b.frame(canvas.grow(2.0), 2.0, Colour::Ink);
    for (i, t) in tools.iter().enumerate() {
        let r = Rect::new(tx + (i % cols) as f64 * (bw + GAP), ty + (i / cols) as f64 * (bh + GAP), bw, bh);
        place(&mut b, md, t, r);
    }
    Scene { items: b.items, hits: b.hits, window, canvas: Some(canvas), wanted: Vec::new(), page: (0, 1) }
}

pub fn choose(m: &mut dyn Measure, md: &Model, s: &State, f: Frame) -> Scene {
    let mut p = Page::new(m, f.tap, f.w, f.h);
    if let Some(n) = &md.notice {
        p.para(n, FontKind::Body, Colour::Ink);
    }
    if s.takers().next().is_none() {
        let t = tr!("Nobody can get a doodle yet. Add someone first. Your drawing stays here.");
        p.para(t, FontKind::Body, Colour::Ink);
    }
    for l in s.takers() {
        let on = md.chosen.contains(&l.id);
        let mark = if on { tr!("Chosen") } else { tr!("Tap to choose") };
        let lines = [(s.title(&l.id), FontKind::Title, Colour::Ink), (mark.to_string(), FontKind::Small, Colour::Sub)];
        p.block(|b, x, w| {
            let h = card(b, x, w, &lines, Vec::new(), Some(Action::Toggle(l.id.clone())));
            if on {
                b.frame(Rect::new(x, 0.0, w, h), 5.0, Colour::Ink);
            }
            h
        });
    }
    let can = md.sending.is_none() && s.takers().any(|l| md.chosen.contains(&l.id));
    let footer = vec![Btn::primary(tr!("Send"), Action::SendNow).when(can)];
    p.finish(true, tr!("Send to"), None, footer, md.body_page)
}
