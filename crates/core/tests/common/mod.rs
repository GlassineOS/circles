// SPDX-License-Identifier: GPL-2.0-or-later
use circles_core::store::Store;
use circles_core::talk::Talk;
use circles_core::{random, Res};
use std::collections::VecDeque;

/// One conversation. `cut`: the connection ends after so many frames.
pub fn talk(a: (&Store, i64), b: (&Store, i64), cut: Option<u32>) -> Res<u32> {
    let (mut x, out) = Talk::new(a.0, a.1, true)?;
    let (mut y, _) = Talk::new(b.0, b.1, false)?;
    let (mut to_y, mut to_x) = (VecDeque::from(out), VecDeque::new());
    let mut n = 0;
    while !(x.over() && y.over()) {
        if cut == Some(n) {
            return Err("cut".into());
        }
        // in any order
        let left = random::<1>()[0] & 1 == 0;
        if let Some(f) = if left { to_y.pop_front() } else { None } {
            assert!(f.len() < 65_000);
            to_x.extend(y.read(b.0, &f)?);
        } else if let Some(f) = to_x.pop_front() {
            to_y.extend(x.read(a.0, &f)?);
        } else if to_y.is_empty() {
            return Err("both wait".into());
        } else {
            continue;
        }
        n += 1;
    }
    Ok(n)
}
