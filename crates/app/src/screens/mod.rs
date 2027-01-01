// SPDX-License-Identifier: GPL-2.0-or-later
//! Each page of the app laid out for a window of a size.

mod add;
mod doodles;
mod draw;
mod files;
mod home;
mod person;
mod status;

use crate::model::{Conn, Model, Page as Which};
use crate::ui::{Action, Btn, Colour, FontKind, Measure, Page, Scene};

/// The window and the least size of a control.
#[derive(Clone, Copy, Debug)]
pub struct Frame {
    pub w: f64,
    pub h: f64,
    pub tap: f64,
}

/// "5 minutes ago"
pub fn ago(secs: u64) -> String {
    let n = match secs {
        0..=59 => return tr!("just now").to_string(),
        60..=119 => return tr!("1 minute ago").to_string(),
        120..=3599 => return tr!("{n} minutes ago", n = secs / 60),
        3600..=7199 => return tr!("1 hour ago").to_string(),
        7200..=86399 => return tr!("{n} hours ago", n = secs / 3600),
        86400..=172799 => return tr!("1 day ago").to_string(),
        _ => secs / 86400,
    };
    tr!("{n} days ago", n = n)
}

/// A page with a sentence and at most one button.
fn word(m: &mut dyn Measure, f: Frame, text: &str, button: Option<Btn>) -> Scene {
    let mut p = Page::new(m, f.tap, f.w, f.h);
    p.para(text, FontKind::Body, Colour::Ink);
    p.finish(false, tr!("Circles"), None, button.into_iter().collect(), 0)
}

pub fn build(m: &mut dyn Measure, md: &Model, f: Frame) -> Scene {
    let state = match (md.conn, &md.state) {
        (Conn::Failed, _) => {
            let again = Btn::primary(tr!("Try again"), Action::Retry);
            return word(m, f, tr!("Circles can't start."), Some(again));
        }
        (Conn::Up, Some(s)) => s,
        _ => return word(m, f, tr!("Starting Circles…"), None),
    };
    match &md.page {
        Which::Home => home::home(m, md, state, f),
        Which::Add => add::add(m, md, state, f),
        Which::Draw => draw::draw(m, md, f),
        Which::Choose => draw::choose(m, md, state, f),
        Which::View(id) => doodles::view(m, md, state, id, f),
        Which::Person(id) => person::person(m, md, state, id, f),
        Which::Status => status::status(m, md, state, f),
        Which::Pick => files::pick(m, md, state, f),
        Which::Name(link) => person::name(m, md, state, link.as_deref(), f),
    }
}
