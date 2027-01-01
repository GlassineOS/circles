// SPDX-License-Identifier: GPL-2.0-or-later
//! Content that is a file (section 8.2): what is sent is copied first, and what comes is written
//! under a temporary name in the folder it is for, and gets its own name when all of it is there.

use crate::store::Id;
use crate::{err, hex, random, Res};
use rustix::fs::{renameat_with, statvfs, RenameFlags, CWD};
use rustix::io::Errno;
use sha2::{Digest, Sha256};
use std::fs::{File, OpenOptions};
use std::io::Read;
use std::os::unix::fs::{FileExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

/// Always left free on a storage.
const RESERVE: u64 = 64 << 20;
const NAME: usize = 200;

pub(crate) struct Files {
    /// copies of what is sent
    pub out: PathBuf,
    /// where received files go
    pub into: PathBuf,
}

/// A copy that isn't in the outbox yet. It goes when this is dropped.
pub struct Ready {
    pub(crate) path: PathBuf,
    pub(crate) len: u64,
    pub(crate) hash: [u8; 32],
}

impl Drop for Ready {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

fn sum(len: u64) -> Sha256 {
    Sha256::new_with_prefix(len.to_be_bytes())
}

/// Reads on from where `f` is, `n` bytes.
fn feed(h: &mut Sha256, f: &mut File, mut n: u64) -> Res<()> {
    let mut b = vec![0; 1 << 18];
    while n > 0 {
        let want = n.min(b.len() as u64) as usize;
        f.read_exact(&mut b[..want]).map_err(err)?;
        h.update(&b[..want]);
        n -= want as u64;
    }
    Ok(())
}

pub(crate) fn hash_of(p: &Path, len: u64) -> Res<[u8; 32]> {
    let (mut f, mut h) = (File::open(p).map_err(err)?, sum(len));
    feed(&mut h, &mut f, len)?;
    Ok(h.finalize().into())
}

pub(crate) fn sync_folder(p: &Path) -> Res<()> {
    File::open(p).and_then(|d| d.sync_all()).map_err(err)
}

/// What is free beyond the reserve, and a tenth of the whole.
pub(crate) fn room(p: &Path) -> Res<(u64, u64)> {
    let s = statvfs(p).map_err(err)?;
    Ok((s.f_bavail.saturating_mul(s.f_frsize).saturating_sub(RESERVE), s.f_blocks.saturating_mul(s.f_frsize) / 10))
}

/// Copies a file into the folder `out`, as it is now. It can take long, so it needs no store.
/// The error is `no-file` or `room` where that is the reason.
pub fn copy(out: &Path, from: &Path) -> Res<Ready> {
    if !std::fs::metadata(from).is_ok_and(|m| m.is_file()) {
        return Err("no-file".into());
    }
    let f = File::open(from).map_err(|_| "no-file")?;
    let len = f.metadata().map_err(err)?.len();
    if room(out)?.0 < len {
        return Err("room".into());
    }
    let mut r = Ready { path: out.join(format!("new-{}", hex(&random::<16>()))), len, hash: [0; 32] };
    let mut to = OpenOptions::new().write(true).create_new(true).mode(0o600).open(&r.path).map_err(err)?;
    // where the storage can, this shares the blocks instead of writing them again
    r.len = std::io::copy(&mut f.take(len), &mut to).map_err(|e| {
        if e.kind() == std::io::ErrorKind::StorageFull {
            "room".into()
        } else {
            err(e)
        }
    })?;
    to.sync_all().map_err(err)?;
    r.hash = hash_of(&r.path, r.len)?;
    Ok(r)
}

/// A name from another device, made harmless: one part of a path, not hidden, without characters
/// that don't show or turn the text around, and not too long. Its ending stays.
pub fn clean_name(n: &str) -> String {
    let n = n.rsplit(['/', '\\']).next().unwrap_or_default();
    let n: String = n.chars().filter(|c| !crate::link::unseen(*c)).collect();
    let n = n.trim_matches(|c: char| c == '.' || c.is_whitespace());
    if n.is_empty() {
        return "file".into();
    }
    if n.len() <= NAME {
        return n.into();
    }
    let (stem, end) = split(n);
    let (stem, end) = if end.len() > 20 { (n, "") } else { (stem, end) };
    let mut i = NAME - end.len();
    while !stem.is_char_boundary(i) {
        i -= 1;
    }
    format!("{}{end}", stem[..i].trim_end())
}

/// "a.tar.gz": "a.tar" and ".gz"
fn split(n: &str) -> (&str, &str) {
    n.rfind('.').filter(|i| *i > 0).map_or((n, ""), |i| n.split_at(i))
}

/// The name itself, then "name (2).txt" and so on.
pub(crate) fn candidate(name: &str, i: u32) -> String {
    let (stem, end) = split(name);
    if i == 0 {
        name.into()
    } else {
        format!("{stem} ({}){end}", i + 1)
    }
}

/// Moves without ever replacing something. `false`: the name is taken.
pub(crate) fn move_new(from: &Path, to: &Path) -> Res<bool> {
    match renameat_with(CWD, from, CWD, to, RenameFlags::NOREPLACE) {
        Ok(()) => Ok(true),
        Err(Errno::EXIST) => Ok(false),
        // a file system without it: another name for the same file also fails if it is taken
        Err(Errno::INVAL | Errno::NOSYS) => match std::fs::hard_link(from, to) {
            Ok(()) => std::fs::remove_file(from).map(|_| true).map_err(err),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Ok(false),
            Err(e) => Err(err(e)),
        },
        Err(e) => Err(err(e)),
    }
}

/// A file that is coming, as far as it is there. What was read into the sum needn't be read again
/// as long as this lives.
pub(crate) struct Part {
    pub of: (i64, Id),
    file: File,
    pub have: u64,
    sum: Sha256,
}

impl Part {
    /// `have`: so much was synced. What comes after it can't be trusted and is cut off.
    pub fn open(p: &Path, of: (i64, Id), have: u64, len: u64) -> Res<Part> {
        let mut file =
            OpenOptions::new().read(true).write(true).create(true).truncate(false).mode(0o600).open(p).map_err(err)?;
        let have = if file.metadata().map_err(err)?.len() < have { 0 } else { have };
        file.set_len(have).map_err(err)?;
        let mut sum = sum(len);
        feed(&mut sum, &mut file, have)?;
        Ok(Part { of, file, have, sum })
    }
    pub fn add(&mut self, data: &[u8]) -> Res<()> {
        self.file.write_all_at(data, self.have).map_err(err)?;
        self.sum.update(data);
        self.have += data.len() as u64;
        Ok(())
    }
    pub fn sync(&self) -> Res<()> {
        self.file.sync_data().map_err(err)
    }
    pub fn hash(&self) -> [u8; 32] {
        self.sum.clone().finalize().into()
    }
}

impl Files {
    pub fn sent(&self, id: &Id) -> PathBuf {
        self.out.join(hex(id))
    }
    pub fn part(&self, link: i64, id: &Id) -> PathBuf {
        self.into.join(format!(".circles-{link}-{}.part", hex(id)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_made_harmless() {
        for (from, to) in [
            ("book.epub", "book.epub"),
            ("../../.bashrc", "bashrc"),
            ("/etc/passwd", "passwd"),
            ("C:\\x\\y.txt", "y.txt"),
            ("..", "file"),
            ("", "file"),
            ("a/", "file"),
            (" .\u{202e}gnp.exe ", "gnp.exe"),
            ("a\nb\0.txt", "ab.txt"),
        ] {
            assert_eq!(clean_name(from), to, "{from:?}");
        }
        let long = clean_name(&format!("{}.epub", "ä".repeat(300)));
        assert!(long.len() <= NAME && long.ends_with("ä.epub"));
        assert!(clean_name(&format!("a.{}", "b".repeat(300))).len() <= NAME);
        assert_eq!((candidate("a.tar.gz", 1), candidate("a", 2)), ("a.tar (2).gz".into(), "a (3)".into()));
    }
}
