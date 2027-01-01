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

/// Names of links from whom a doodle came go in.
pub fn start() -> Sender<String> {
    let (tx, rx) = channel::<String>();
    std::thread::spawn(move || {
        let mut ids: HashMap<String, u32> = HashMap::new();
        for who in rx {
            let old = ids.get(&who).copied().unwrap_or(0);
            if let Ok(id) = send(&who, old) {
                ids.insert(who, id);
            }
        }
    });
    tx
}

fn send(who: &str, old: u32) -> zbus::Result<u32> {
    let bus = zbus::blocking::Connection::session()?;
    let title = if german() { format!("Eine Zeichnung von {who}") } else { format!("A doodle from {who}") };
    let hints = HashMap::from([("desktop-entry", Value::from("org.glassine.Circles"))]);
    let name = "org.freedesktop.Notifications";
    let body = ("Circles", old, "org.glassine.Circles", title, "", Vec::<&str>::new(), hints, -1i32);
    let m = bus.call_method(Some(name), "/org/freedesktop/Notifications", Some(name), "Notify", &body)?;
    m.body().deserialize()
}
