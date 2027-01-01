// SPDX-License-Identifier: GPL-2.0-or-later
//! Choosing files to send: one folder at a time. Not every device has a file dialog of its own.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// The service takes so many at once.
pub const MOST: usize = 100;

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub name: String,
    pub path: String,
    /// None: a folder
    pub size: Option<u64>,
}

#[derive(Clone, Debug, Default)]
pub struct Pick {
    /// the link that gets them
    pub to: String,
    pub dir: PathBuf,
    pub entries: Vec<Entry>,
    pub chosen: BTreeSet<String>,
    /// the folder can't be read
    pub closed: bool,
}

impl Pick {
    pub fn open(&mut self, dir: &Path) {
        self.dir = dir.to_path_buf();
        self.entries.clear();
        let all = std::fs::read_dir(dir);
        self.closed = all.is_err();
        for e in all.into_iter().flatten().flatten() {
            // what isn't text can't be named to the service, and hidden things stay hidden
            let (Ok(name), Some(path)) = (e.file_name().into_string(), e.path().to_str().map(str::to_string)) else {
                continue;
            };
            let Ok(m) = std::fs::metadata(&path) else { continue };
            if name.starts_with('.') || !(m.is_dir() || m.is_file()) {
                continue;
            }
            self.entries.push(Entry { name, path, size: m.is_file().then_some(m.len()) });
        }
        self.entries.sort_by_cached_key(|e| (e.size.is_some(), e.name.to_lowercase(), e.name.clone()));
    }

    pub fn mark(&mut self, path: String) {
        if !self.chosen.remove(&path) && self.chosen.len() < MOST {
            self.chosen.insert(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_first_and_nothing_hidden() {
        let d = std::env::temp_dir().join(format!("circles-pick-{}", std::process::id()));
        for n in ["b", "A", ".x"] {
            std::fs::create_dir_all(d.join(n)).unwrap();
        }
        for n in ["z.txt", "C.txt", ".hidden"] {
            std::fs::write(d.join(n), "123").unwrap();
        }
        let mut p = Pick::default();
        p.open(&d);
        let n: Vec<_> = p.entries.iter().map(|e| (e.name.as_str(), e.size)).collect();
        assert_eq!(n, [("A", None), ("b", None), ("C.txt", Some(3)), ("z.txt", Some(3))]);
        p.open(&d.join("nothing"));
        assert!(p.closed && p.entries.is_empty());
        std::fs::remove_dir_all(d).unwrap();
    }
}
