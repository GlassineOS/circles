// SPDX-License-Identifier: GPL-2.0-or-later
//! What is on its way and what became of it, in both directions.

use super::home::card;
use super::{ago, Frame};
use crate::model::Model;
use crate::state::{size, File, FileIn, InState, Out, OutState, State};
use crate::ui::{Action, Btn, Colour, FontKind, Measure, Page, Scene};

/// A file by name and size.
pub fn quoted(f: &File) -> String {
    tr!("“{name}” ({size})", name = f.name, size = size(f.size))
}

/// How it stands with something that is still to be delivered.
pub fn how(o: &Out, name: &str) -> String {
    match o.file.as_ref().and_then(File::percent) {
        Some(n) => tr!("On its way: {n} %", n = n),
        None if o.state == OutState::Asked => tr!("{name} is asked whether to take it", name = name),
        None => waits(name),
    }
}

/// How a file or a doodle for `name` went, in words.
fn outcome(o: &Out, name: &str) -> String {
    if let Some(f) = &o.file {
        let file = &f.name;
        return match (o.state, o.why.as_str()) {
            (OutState::Delivered, _) => tr!("“{file}” was delivered to {name}.", file = file, name = name),
            (OutState::Refused, "no-room") => {
                tr!("“{file}” wasn't sent: there isn't enough room on the device of {name}.", file = file, name = name)
            }
            (OutState::Refused, _) => tr!("{name} didn't accept “{file}”.", name = name, file = file),
            (OutState::Ended, _) => tr!(
                "“{file}” for {name} waited too long and was dropped. It may have arrived.",
                file = file,
                name = name
            ),
            _ => how(o, name),
        };
    }
    match o.state {
        OutState::Delivered => tr!("A doodle was delivered to {name}.", name = name),
        OutState::Refused => tr!("{name} didn't accept a doodle.", name = name),
        OutState::Ended => {
            tr!("A doodle for {name} waited too long and was dropped. It may have arrived.", name = name)
        }
        _ => waits(name),
    }
}

pub fn waits(name: &str) -> String {
    tr!("{name} will get this when you're next on the same Wi-Fi", name = name)
}

/// Something for `name` that isn't there yet, with a way to take it back.
pub fn open(p: &mut Page, o: &Out, name: &str) {
    let what = match &o.file {
        Some(f) => format!("{}, {}", quoted(f), ago(o.secs)),
        None => tr!("A doodle, {when}", when = ago(o.secs)),
    };
    let lines = [(what, FontKind::Small, Colour::Sub), (how(o, name), FontKind::Body, Colour::Ink)];
    let back = Btn::new(tr!("Withdraw"), Action::OutWithdraw(o.id.clone()));
    p.block(|b, x, w| card(b, x, w, &lines, vec![back], None));
}

/// A file that is asked about, on its way or here.
pub fn file(p: &mut Page, s: &State, i: &FileIn) {
    let (name, f) = (s.title(&i.link), &i.file);
    let yes = |a: fn(String) -> Action| a(i.id.clone());
    let (text, more, btns) = match i.state {
        InState::Asks => {
            let t = tr!("{name} wants to send you a file:", name = name);
            (
                t,
                quoted(f),
                vec![Btn::primary(tr!("Accept"), yes(Action::FileYes)), Btn::new(tr!("Decline"), yes(Action::FileNo))],
            )
        }
        InState::Coming => {
            let t = match f.percent() {
                Some(n) => tr!("A file from {name} is on its way: {n} %", name = name, n = n),
                None => tr!("A file from {name} comes when you're next on the same Wi-Fi:", name = name),
            };
            (t, quoted(f), vec![Btn::new(tr!("Stop"), yes(Action::FileNo))])
        }
        InState::Here => return,
    };
    let lines = [(text, FontKind::Body, Colour::Ink), (more, FontKind::Body, Colour::Ink)];
    p.block(|b, x, w| card(b, x, w, &lines, btns, None));
}

pub fn status(m: &mut dyn Measure, md: &Model, s: &State, f: Frame) -> Scene {
    let mut p = Page::new(m, f.tap, f.w, f.h);
    for i in s.files.iter().filter(|i| i.state != InState::Here) {
        file(&mut p, s, i);
    }
    for o in s.outbox.iter().filter(|o| o.open()) {
        open(&mut p, o, &s.title(&o.link));
    }
    // what is over needs no frame and no button of its own
    let here = s.files.iter().filter(|i| i.state == InState::Here);
    let mut over: Vec<(u64, String)> = here
        .map(|i| {
            let t = tr!(
                "“{file}” from {name} is in your folder “{folder}”.",
                file = i.file.name,
                name = s.title(&i.link),
                folder = s.folder
            );
            (i.secs, t)
        })
        .collect();
    over.extend(s.outbox.iter().filter(|o| !o.open()).map(|o| (o.secs, outcome(o, &s.title(&o.link)))));
    over.sort_by_key(|x| x.0);
    for (secs, text) in &over {
        p.block(|b, x, w| {
            let y = b.para(x, 0.0, w, text, FontKind::Body, Colour::Ink, false);
            y + b.para(x, y, w, &ago(*secs), FontKind::Small, Colour::Sub, false)
        });
    }
    if over.is_empty() && s.files.is_empty() && s.outbox.is_empty() {
        p.para(tr!("Nothing was sent or received lately."), FontKind::Body, Colour::Ink);
    }
    let footer = vec![Btn::new(tr!("Clear the list"), Action::ClearStatus).when(!over.is_empty())];
    p.finish(true, tr!("Status"), None, footer, md.body_page)
}
