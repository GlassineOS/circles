// SPDX-License-Identifier: GPL-2.0-or-later
//! Circles' service, one for each logged-in account: it has the key, the links and the outbox, finds
//! linked accounts while the device is awake, and serves the app over a Unix socket
//! (docs/service.md). An account without links sends nothing and answers nothing.

mod adding;
mod kinds;
mod near;
mod node;
mod notify;
mod outside;
mod queue;
mod sandbox;
mod ui;
mod wire;

use circles_core::files::Ready;
use circles_core::proposals::Fields;
use circles_core::store::{Cap, Id, Store};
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
    /// Something from this link is in the inbox, or (true) a file is asked about: its capability.
    Arrived(i64, String, bool),
    /// the copies for `file-send` are made: whose command it was, for which links, and what they are called
    Copied(u64, serde_json::Value, Vec<i64>, Res<Vec<(String, Ready)>>),
    /// what an app would do with a proposal: whose command it was, for which one, with which fields
    Planned(u64, serde_json::Value, (i64, Id), Fields, Result<kinds::Planned, String>),
    /// how it went when an app was asked to do it
    Did((i64, Id), kinds::Did),
}

pub const DOODLE: &str = "org.glassine.Doodle";
pub const FILE: &str = "org.glassine.File";

fn caps() -> Vec<Cap> {
    let c = |id: &str, least, most, keep, file| Cap {
        id: id.into(),
        major: 1,
        least,
        most,
        days: 30,
        keep,
        on: true,
        file,
        ask: file,
        kind: None,
    };
    vec![c(DOODLE, 524_288, 524_288, 200, false), c(FILE, 0, 1 << 40, 100, true)]
}

/// The person's folder for what they download, as their desktop has it.
fn downloads() -> Res<PathBuf> {
    let home = PathBuf::from(std::env::var_os("HOME").ok_or("no HOME")?);
    let set = std::fs::read_to_string(folder("XDG_CONFIG_HOME", ".config")?.join("user-dirs.dirs")).unwrap_or_default();
    let set = set.lines().find_map(|l| l.trim().strip_prefix("XDG_DOWNLOAD_DIR=")).map(|v| v.trim_matches('"'));
    Ok(match set {
        Some(v) if v.starts_with("$HOME/") => home.join(&v[6..]),
        Some(v) if v.starts_with('/') => v.into(),
        _ => home.join("Downloads"),
    })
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
    let (out, into) = (data.join("out"), downloads()?);
    private(&out)?;
    let kinds = kinds::installed();
    let all = caps().into_iter().chain(kinds.iter().map(|k| k.cap())).collect();
    let store = Store::open(&data.join("store.db"), all)?.with_files(out.clone(), into.clone())?;
    store.drop_unconfirmed(None)?;
    ui::serve(socket, store, kinds, out, into)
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
