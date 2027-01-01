// SPDX-License-Identifier: GPL-2.0-or-later
//! A received doodle, shown whole.

use super::{ago, Frame};
use crate::model::Model;
use crate::state::State;
use crate::ui::{row, Action, Btn, Builder, Colour, FontKind, Measure, Page, Rect, Scene, GAP, PAD};

pub fn view(m: &mut dyn Measure, md: &Model, s: &State, id: &str, f: Frame) -> Scene {
    let window = Rect::new(0.0, 0.0, f.w, f.h);
    let mut b = Builder::new(m, f.tap);
    b.fill(window);
    let cw = (f.w - 2.0 * PAD).min(900.0);
    let x = ((f.w - cw) / 2.0).floor();
    let Some(d) = s.doodles.iter().find(|d| d.id == id) else {
        Page::header(&mut b, x, cw, true, "", None);
        return Scene { items: b.items, hits: b.hits, window, ..Scene::default() };
    };
    let top = Page::header(&mut b, x, cw, true, &tr!("From {name}", name = s.title(&d.link)), None);
    let reply = s.takers().any(|l| l.id == d.link);
    let footer = if md.asking_delete {
        vec![Btn::primary(tr!("Delete"), Action::DeleteYes), Btn::new(tr!("Keep"), Action::DeleteNo)]
    } else {
        vec![
            Btn::new(tr!("Newer"), Action::Prev).when(md.neighbour(-1).is_some()),
            Btn::new(tr!("Older"), Action::Next).when(md.neighbour(1).is_some()),
            Btn::primary(tr!("Reply"), Action::Reply).when(reply),
            Btn::new(tr!("Delete"), Action::Delete),
        ]
    };
    let fh = row(&mut b, x, None, cw, &footer);
    let fy = f.h - PAD - fh;
    row(&mut b, x, Some(fy), cw, &footer);
    let lh = b.lh(FontKind::Small);
    let when = if md.asking_delete { tr!("Delete this doodle?").to_string() } else { ago(d.secs) };
    let side = (fy - top - lh - 2.0 * GAP).min(cw).floor().max(16.0);
    let r =
        Rect::new(((f.w - side) / 2.0).floor(), top + ((fy - top - lh - side - 2.0 * GAP) / 2.0).max(0.0), side, side);
    match &md.full {
        Some((full, g)) if full == id => b.doodle(r, g.clone()),
        _ => {
            b.text(f.w / 2.0, r.y + side / 2.0, tr!("One moment…"), FontKind::Body, Colour::Sub, true, side);
        }
    }
    b.frame(r.grow(2.0), 2.0, Colour::Ink);
    b.text(f.w / 2.0, r.bottom() + GAP, &when, FontKind::Small, Colour::Ink, true, cw);
    Scene { items: b.items, hits: b.hits, window, canvas: None, wanted: Vec::new(), page: (0, 1) }
}
