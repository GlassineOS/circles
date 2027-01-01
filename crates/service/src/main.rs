// SPDX-License-Identifier: GPL-2.0-or-later
//! Circles' service, one for each logged-in account: it has the key, the links and the outbox, finds
//! linked accounts while the device is awake, and serves the app over a Unix socket
//! (docs/service.md). An account without links sends nothing and answers nothing.

mod adding;
mod near;
mod node;
mod notify;
mod outside;
mod sandbox;
mod ui;
mod wire;

use circles_core::store::{Cap, Store};
use circles_core::{err, Res};
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::path::{Path, PathBuf};

/// What happens to the service. One thread handles it all in turn.
pub enum Ev {
    /// an app connected
    Client(u64, std::os::unix::net::UnixStream),
    Line(u64, String),
    Left(u64),
    /// a line of the outside process of linking, with its number
    Outside(u64, String),
    Changed,
    /// something from this link is in the inbox
    Arrived(i64),
}

pub const DOODLE: &str = "org.glassine.Doodle";

fn caps() -> Vec<Cap> {
    vec![Cap { id: DOODLE.into(), major: 1, least: 524_288, most: 524_288, days: 30, keep: 200, on: true }]
}

/// A folder that only this account can enter.
fn private(p: &Path) -> Res<()> {
    if !p.is_dir() {
        std::fs::DirBuilder::new().recursive(true).mode(0o700).create(p).map_err(err)?;
    }
    std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o700)).map_err(err)
}

fn folder(var: &str, home: &str) -> Res<PathBuf> {
    if let Some(d) = std::env::var_os(var).filter(|d| !d.is_empty()) {
        return Ok(d.into());
    }
    Ok(Path::new(&std::env::var_os("HOME").ok_or("no HOME")?).join(home))
}

fn run() -> Res<()> {
    // SAFETY: no memory is involved.
    unsafe { libc::umask(0o077) };
    let at = std::env::var_os("XDG_RUNTIME_DIR").filter(|d| !d.is_empty()).ok_or("no XDG_RUNTIME_DIR")?;
    let at = Path::new(&at).join("glassine-circles");
    private(&at)?;
    let Some(socket) = ui::listen(&at.join("socket"))? else { return Ok(()) }; // it runs already
    let data = folder("XDG_DATA_HOME", ".local/share")?.join("glassine-circles");
    private(&data)?;
    let store = Store::open(&data.join("store.db"), caps())?;
    store.drop_unconfirmed(None)?;
    ui::serve(socket, store)
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let r = match a.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        [] => run(),
        ["outside", "find"] => outside::find(),
        ["outside", "link"] => outside::link(),
        ["lockdown"] => sandbox::check(),
        ["lockdown", what, how] => sandbox::attempt(what, how == "locked"),
        _ => Err("usage: glassine-circles-service [lockdown]".into()),
    };
    if let Err(e) = r {
        eprintln!("glassine-circles-service: {e}");
        std::process::exit(1);
    }
}
