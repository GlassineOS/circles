// SPDX-License-Identifier: GPL-2.0-or-later
//! The page of one person, and the page on which a name is written.

use super::home::{card, outcome, waits};
use super::{ago, Frame};
use crate::model::Model;
use crate::state::{OutState, State};
use crate::ui::{Action, Btn, Colour, FontKind, Measure, Page, Rect, Scene};

pub fn person(m: &mut dyn Measure, md: &Model, s: &State, id: &str, f: Frame) -> Scene {
    let mut p = Page::new(m, f.tap, f.w, f.h);
    let name = s.title(id);
    let Some(l) = s.link(id) else { return p.finish(true, &name, None, Vec::new(), 0) };
    if md.asking_remove {
        p.para(&tr!("Remove {name}?", name = name), FontKind::Title, Colour::Ink);
        p.para(tr!("They aren't told. What still waits for them is deleted."), FontKind::Body, Colour::Ink);
        let footer = vec![Btn::primary(tr!("Remove"), Action::RemoveYes), Btn::new(tr!("Keep"), Action::RemoveNo)];
        return p.finish(true, &name, None, footer, 0);
    }
    let ring = if l.me { tr!("Me") } else { tr!("Friend") };
    let mut tags = vec![ring.to_string()];
    if l.here {
        tags.push(tr!("Here").to_string());
    }
    if l.new {
        tags.push(tr!("New").to_string());
    }
    if l.shown != l.name {
        tags.push(tr!("Calls themselves {name}", name = l.name));
    }
    p.para(&tags.join(" · "), FontKind::Small, Colour::Sub);
    let toggle = if l.doodles { tr!("Doodles: on") } else { tr!("Doodles: off") };
    let change = if l.doodles { tr!("Turn off") } else { tr!("Turn on") };
    p.block(|b, x, w| {
        card(
            b,
            x,
            w,
            &[(toggle.to_string(), FontKind::Body, Colour::Ink)],
            vec![Btn::new(change, Action::Doodles(l.id.clone(), !l.doodles))],
            None,
        )
    });
    for o in s.outbox.iter().filter(|o| o.link == l.id) {
        let (text, btns) = if o.state == OutState::Waiting {
            (waits(&name), vec![Btn::new(tr!("Withdraw"), Action::OutWithdraw(o.id.clone()))])
        } else {
            (outcome(o.state, &name, 1), Vec::new())
        };
        let lines = [
            (tr!("A doodle, {when}", when = ago(o.secs)), FontKind::Small, Colour::Sub),
            (text, FontKind::Body, Colour::Ink),
        ];
        p.block(|b, x, w| card(b, x, w, &lines, btns, None));
    }
    let mut footer = Vec::new();
    if l.active && l.doodles {
        footer.push(Btn::primary(tr!("Draw a doodle"), Action::DrawFor(l.id.clone())));
    }
    footer.push(Btn::new(tr!("Rename"), Action::Rename(l.id.clone())));
    footer.push(Btn::new(tr!("Remove"), Action::Remove));
    p.finish(true, &name, None, footer, md.body_page)
}

pub fn name(m: &mut dyn Measure, md: &Model, s: &State, link: Option<&str>, f: Frame) -> Scene {
    let mut p = Page::new(m, f.tap, f.w, f.h);
    let (title, hint) = match link {
        None => (tr!("Your name").to_string(), tr!("Others see this name when you add someone.").to_string()),
        Some(id) => {
            let theirs = s.link(id).map_or("", |l| &l.name);
            (tr!("Rename").to_string(), tr!("Only you see this name. They call themselves {name}.", name = theirs))
        }
    };
    let (text, caret, _) = md.name.shown();
    p.block(|b, x, w| {
        let h = b.tap.max(b.lh(FontKind::Title) + 16.0);
        let r = Rect::new(x, 0.0, w, h);
        b.frame(r, if md.focus { 3.0 } else { 1.0 }, Colour::Ink);
        let lh = b.lh(FontKind::Title);
        let room = w - 32.0;
        // a long name shows from where the cursor can be seen
        let mut from = 0;
        while b.m.width(FontKind::Title, &text[from..caret]) > room {
            from += text[from..].chars().next().map_or(1, char::len_utf8);
        }
        b.text(x + 12.0, (h - lh) / 2.0, &text[from..], FontKind::Title, Colour::Ink, false, room);
        if md.focus {
            let cx = x + 12.0 + b.m.width(FontKind::Title, &text[from..caret]);
            b.bar(Rect::new(cx, (h - lh) / 2.0, 2.0, lh), Colour::Ink);
        }
        b.hit(r, Action::Field);
        h
    });
    p.para(&hint, FontKind::Small, Colour::Sub);
    let mut footer = vec![Btn::primary(tr!("Save"), Action::Save).when(!md.name.is_blank())];
    if let Some(l) = link.and_then(|id| s.link(id)) {
        if l.shown != l.name {
            footer.push(Btn::new(tr!("Use their name"), Action::TheirName(l.id.clone())));
        }
    }
    // the buttons come with the text, so an on-screen keyboard doesn't hide them first
    p.buttons(footer);
    p.finish(true, &title, None, Vec::new(), md.body_page)
}
