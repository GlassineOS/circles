// SPDX-License-Identifier: GPL-2.0-or-later
use glassine_circles_app::{link, text, wl};
use smithay_client_toolkit::reexports::calloop::channel;

fn main() {
    text::init();
    let (tx, rx) = channel::channel();
    let out = link::spawn(move |m| {
        let _ = tx.send(m);
    });
    if let Err(e) = wl::run(out, rx) {
        eprintln!("glassine-circles-app: {e}");
        std::process::exit(1);
    }
}
