// SPDX-License-Identifier: GPL-2.0-or-later
//! Circles' link protocol, version 1 (docs/protocol.md): bytes in, bytes out. Nothing here opens a
//! connection, so a test can cut, change and repeat everything at every step.
//!
//! `link` makes a link between two accounts, `channel` lets linked accounts recognise each other,
//! `cbor` is the strict encoding, `store` keeps links and messages, `files` the
//! content that is a file, `proposals` what waits for a yes, and `talk` is one conversation.
#![forbid(unsafe_code)]

pub mod cbor;
pub mod channel;
pub mod files;
pub mod link;
pub mod proposals;
pub mod store;
pub mod talk;

/// Why something was refused, for the log. It never contains a name or content.
pub type Res<T> = Result<T, String>;

pub fn err<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

pub fn random<const N: usize>() -> [u8; N] {
    let mut b = [0; N];
    getrandom::fill(&mut b).expect("the system's random generator");
    b
}

pub fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

pub fn unhex(s: &str) -> Res<Vec<u8>> {
    if !s.len().is_multiple_of(2) || !s.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err("not hex".into());
    }
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).map_err(err)).collect()
}

/// H of section 1: the lengths are in it, so that parts can't run into each other.
pub fn hash(parts: &[&[u8]]) -> [u8; 32] {
    use sha2::Digest;
    let mut h = sha2::Sha256::new();
    for p in parts {
        h.update((p.len() as u64).to_be_bytes());
        h.update(p);
    }
    h.finalize().into()
}

/// The two network addresses of a connection, the seeker's first. Both sides see the same ones,
/// unless someone relays between two networks.
pub type Ends = [u8; 8];

/// An account's key pair.
#[derive(Clone)]
pub struct Keys {
    pub private: [u8; 32],
    pub public: [u8; 32],
}

impl Keys {
    pub fn new() -> Keys {
        Keys::from(random())
    }
}

impl Default for Keys {
    fn default() -> Keys {
        Keys::new()
    }
}

impl From<[u8; 32]> for Keys {
    fn from(private: [u8; 32]) -> Keys {
        let s = x25519_dalek::StaticSecret::from(private);
        Keys { private, public: x25519_dalek::PublicKey::from(&s).to_bytes() }
    }
}
