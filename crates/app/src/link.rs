// SPDX-License-Identifier: GPL-2.0-or-later
//! The socket to the service (docs/service.md): JSON, one object on a line. One thread keeps the
//! connection (and starts the service if there is none), one writes what the app asks, so the
//! window never waits.

use crate::doodle::{self, Grey};
use serde_json::Value;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const LINE_MAX: u64 = 2 * 1024 * 1024;
const WAIT: Duration = Duration::from_secs(5);
const SERVICE: &str = "glassine-circles-service";

/// What the link tells the window.
#[derive(Debug)]
pub enum Msg {
    Up,
    Down,
    /// there is no service, and none could be started
    CantStart,
    State(Value),
    Ok(u64),
    Error(u64, String),
    /// the answer to `doodle-get`, read here so the window doesn't have to
    Doodle(u64, Arc<Grey>),
}

/// What the window asks of the link.
#[derive(Debug)]
pub enum Out {
    Send(Value),
    /// after `CantStart`
    Retry,
}

pub fn socket_path() -> PathBuf {
    let dir = std::env::var_os("XDG_RUNTIME_DIR").unwrap_or_default();
    Path::new(&dir).join("glassine-circles").join("socket")
}

/// What a line from the service means; None for what this version doesn't know.
pub fn read(line: &[u8]) -> Option<Msg> {
    let mut v: Value = serde_json::from_slice(line).ok()?;
    if let Some(s) = v.get_mut("state") {
        return Some(Msg::State(s.take()));
    }
    if let Some(n) = v["doodle"].as_u64() {
        let grey = v["data"].as_str().and_then(doodle::from_base64).and_then(|d| doodle::unpack(&d));
        return Some(match grey {
            Some(g) => Msg::Doodle(n, Arc::new(g)),
            None => Msg::Error(n, "not a doodle".into()),
        });
    }
    if let Some(n) = v["ok"].as_u64() {
        return Some(Msg::Ok(n));
    }
    v["error"].as_u64().map(|n| Msg::Error(n, v["why"].as_str().unwrap_or("").to_string()))
}

/// The service: found in PATH, or beside the app itself, started in a session of its own.
fn start_service() {
    let beside = std::env::current_exe().ok().and_then(|p| Some(p.parent()?.join(SERVICE)));
    let path = std::env::var_os("PATH").unwrap_or_default();
    let found = std::env::split_paths(&path).map(|d| d.join(SERVICE)).chain(beside).find(|p| p.is_file());
    let Some(bin) = found else { return };
    let mut c = Command::new(bin);
    c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    // SAFETY: setsid is async-signal-safe and touches no memory of the parent
    unsafe {
        c.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    if let Ok(mut child) = c.spawn() {
        std::thread::spawn(move || child.wait());
    }
}

fn connect(path: &Path) -> Option<UnixStream> {
    if let Ok(s) = UnixStream::connect(path) {
        return Some(s);
    }
    start_service();
    let end = Instant::now() + WAIT;
    while Instant::now() < end {
        std::thread::sleep(Duration::from_millis(100));
        if let Ok(s) = UnixStream::connect(path) {
            return Some(s);
        }
    }
    None
}

/// Reads lines until the connection ends; a line that is too long is passed over.
fn lines(s: UnixStream, mut each: impl FnMut(&[u8])) {
    let mut r = BufReader::new(s);
    let mut line = Vec::new();
    let mut skipping = false;
    loop {
        line.clear();
        match (&mut r).take(LINE_MAX).read_until(b'\n', &mut line) {
            Ok(0) | Err(_) => return,
            Ok(_) => {}
        }
        let whole = line.last() == Some(&b'\n');
        if whole && !skipping {
            each(&line);
        }
        skipping = !whole;
    }
}

type Stream = Arc<Mutex<Option<UnixStream>>>;

fn keep(path: PathBuf, stream: Stream, retry: Receiver<()>, send: impl Fn(Msg)) {
    loop {
        let Some((s, reader)) = connect(&path).and_then(|s| Some((s.try_clone().ok()?, s))) else {
            send(Msg::CantStart);
            if retry.recv().is_err() {
                return;
            }
            continue;
        };
        if let Ok(mut w) = stream.lock() {
            *w = Some(s);
        }
        send(Msg::Up);
        lines(reader, |l| {
            if let Some(m) = read(l) {
                send(m);
            }
        });
        if let Ok(mut w) = stream.lock() {
            *w = None;
        }
        send(Msg::Down);
        std::thread::sleep(Duration::from_millis(300));
    }
}

/// Starts the link; what comes from the service goes to `send`.
pub fn spawn(send: impl Fn(Msg) + Send + 'static) -> Sender<Out> {
    let (tx, rx) = mpsc::channel();
    let (retry_tx, retry_rx) = mpsc::channel();
    let stream: Stream = Arc::default();
    let s = stream.clone();
    std::thread::spawn(move || keep(socket_path(), s, retry_rx, send));
    std::thread::spawn(move || {
        for out in rx {
            match out {
                Out::Retry => drop(retry_tx.send(())),
                Out::Send(v) => {
                    // a clone, so that the reader can take the lock while a long line is written
                    let w = stream.lock().ok().and_then(|s| s.as_ref()?.try_clone().ok());
                    if let Some(mut w) = w {
                        let _ = w.write_all(format!("{v}\n").as_bytes());
                    }
                }
            }
        }
    });
    tx
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_are_read_and_unknown_ones_passed_over() {
        assert!(matches!(read(br#"{"ok": 3, "more": 1}"#), Some(Msg::Ok(3))));
        assert!(matches!(read(br#"{"error": 4, "why": "full"}"#), Some(Msg::Error(4, w)) if w == "full"));
        assert!(matches!(read(br#"{"state": {"v": 1}}"#), Some(Msg::State(_))));
        assert!(matches!(read(br#"{"doodle": 5, "data": "AAAA"}"#), Some(Msg::Error(5, _))));
        assert!(read(br#"{"hello": 1}"#).is_none() && read(b"nonsense").is_none());
    }
}
