// SPDX-License-Identifier: GPL-2.0-or-later
//! The page on which files to send are picked.

use super::Frame;
use crate::model::Model;
use crate::state::{file_name, middle, size, State};
use crate::ui::{Action, Btn, Colour, FontKind, Measure, Page, Rect, Scene};

const MARK: f64 = 22.0;

pub fn pick(m: &mut dyn Measure, md: &Model, s: &State, f: Frame) -> Scene {
    let mut p = Page::new(m, f.tap, f.w, f.h);
    let k = &md.pick;
    if let Some(n) = &md.notice {
        p.para(n, FontKind::Body, Colour::Ink);
    }
    let here = k.dir.file_name().map_or("/".into(), |n| file_name(&n.to_string_lossy()));
    p.para(&tr!("Folder: {name}", name = here), FontKind::Small, Colour::Sub);
    if let Some(up) = k.dir.parent().and_then(|d| d.to_str()) {
        p.buttons(vec![Btn::new(tr!("One folder up"), Action::Folder(up.into()))]);
    }
    if k.closed {
        p.para(tr!("This folder can't be opened."), FontKind::Body, Colour::Ink);
    } else if k.entries.is_empty() {
        p.para(tr!("Nothing in here."), FontKind::Body, Colour::Ink);
    }
    for e in &k.entries {
        let on = k.chosen.contains(&e.path);
        p.block(|b, x, w| {
            let (lh, sh) = (b.lh(FontKind::Body), b.lh(FontKind::Small));
            let h = (lh + sh + 12.0).max(b.tap);
            let r = Rect::new(x, 0.0, w, h);
            let under = e.size.map_or(tr!("Folder").to_string(), size);
            let top = (h - lh - sh) / 2.0;
            let mut left = x + 12.0;
            if e.size.is_some() {
                let c = Rect::new(left, (h - MARK) / 2.0, MARK, MARK);
                b.frame(c, 2.0, Colour::Ink);
                if on {
                    b.bar(c.grow(-5.0), Colour::Ink);
                }
                left += MARK + 12.0;
            }
            let room = x + w - 12.0 - left;
            let (mut name, mut most) = (file_name(&e.name), 60);
            while most > 8 && b.m.width(FontKind::Body, &name) > room {
                most -= 2;
                name = middle(&e.name, most);
            }
            b.text(left, top, &name, FontKind::Body, Colour::Ink, false, room);
            b.text(left, top + lh, &under, FontKind::Small, Colour::Sub, false, room);
            b.frame(r, if on { 3.0 } else { 1.0 }, if on { Colour::Ink } else { Colour::Sub });
            b.hit(r, if e.size.is_some() { Action::Mark(e.path.clone()) } else { Action::Folder(e.path.clone()) });
            h
        });
    }
    let label = match (md.sending_files.is_some(), k.chosen.len()) {
        (true, _) => tr!("One moment…").to_string(),
        (_, 0 | 1) => tr!("Send").to_string(),
        (_, n) => tr!("Send {n} files", n = n),
    };
    let can = !k.chosen.is_empty() && md.sending_files.is_none();
    let footer = vec![Btn::primary(label, Action::SendFiles).when(can)];
    p.finish(true, &tr!("Files for {name}", name = s.title(&k.to)), None, footer, md.body_page)
}
