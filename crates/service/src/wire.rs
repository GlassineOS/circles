// SPDX-License-Identifier: GPL-2.0-or-later
//! Frames on TCP (section 3), and lines between the service and its outside process.

use circles_core::{err, Res};
use std::io::{Read, Write};

/// Length and content in one write: apart, TCP waits for a confirmation between them.
pub fn put(s: &mut impl Write, b: &[u8]) -> Res<()> {
    let l = u16::try_from(b.len()).map_err(err)?;
    s.write_all(&[&l.to_be_bytes()[..], b].concat()).map_err(err)
}

pub fn get(s: &mut impl Read, most: usize) -> Res<Vec<u8>> {
    let l = u16::from_be_bytes(fixed(s)?) as usize;
    if l == 0 || l > most {
        return Err("bad length of a frame".into());
    }
    let mut b = vec![0; l];
    s.read_exact(&mut b).map_err(err)?;
    Ok(b)
}

pub fn fixed<const N: usize>(s: &mut impl Read) -> Res<[u8; N]> {
    let mut b = [0; N];
    s.read_exact(&mut b).map_err(err)?;
    Ok(b)
}
