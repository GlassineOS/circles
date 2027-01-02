// SPDX-License-Identifier: GPL-2.0-or-later
//! Tells the person through the desktop that something arrived (FR-038): it goes into the list
//! behind the clock and covers nothing. Without a notification server nothing happens.

use std::collections::HashMap;
use std::sync::mpsc::{channel, Sender};
use zbus::zvariant::Value;

fn german() -> bool {
    let v = ["LC_ALL", "LC_MESSAGES", "LANG"].iter().filter_map(|k| std::env::var(k).ok()).find(|v| !v.is_empty());
    v.is_some_and(|v| v.starts_with("de"))
}

/// What there is to tell about a link.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum What {
    Doodle,
    File,
    Question,
    Proposal,
}

/// Names of links from whom something came go in. A new one of the same kind replaces the last.
pub fn start() -> Sender<(String, What)> {
    let (tx, rx) = channel::<(String, What)>();
    std::thread::spawn(move || {
        let mut ids: HashMap<(String, What), u32> = HashMap::new();
        for who in rx {
            let old = ids.get(&who).copied().unwrap_or(0);
            if let Ok(id) = send(&who.0, who.1, old) {
                ids.insert(who, id);
            }
        }
    });
    tx
}

fn send(who: &str, what: What, old: u32) -> zbus::Result<u32> {
    let bus = zbus::blocking::Connection::session()?;
    let title = match (what, german()) {
        (What::Doodle, true) => format!("Eine Zeichnung von {who}"),
        (What::Doodle, false) => format!("A doodle from {who}"),
        (What::File, true) => format!("Eine Datei von {who}"),
        (What::File, false) => format!("A file from {who}"),
        (What::Proposal, true) => format!("{who} schlägt dir etwas vor"),
        (What::Proposal, false) => format!("{who} proposes something to you"),
        (What::Question, true) => format!("{who} möchte dir eine Datei schicken"),
        (What::Question, false) => format!("{who} wants to send you a file"),
    };
    let hints = HashMap::from([("desktop-entry", Value::from("org.glassine.Circles"))]);
    let name = "org.freedesktop.Notifications";
    let body = ("Circles", old, "org.glassine.Circles", title, "", Vec::<&str>::new(), hints, -1i32);
    let m = bus.call_method(Some(name), "/org/freedesktop/Notifications", Some(name), "Notify", &body)?;
    m.body().deserialize()
}
