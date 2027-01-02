// SPDX-License-Identifier: GPL-2.0-or-later
//! Linked accounts recognise each other by a fresh question (section 5), and then speak over Noise
//! KK. The seeker asks; the announcer answers with a nonce of its own and 96 proofs, of which only
//! a linked account can tell one from random bytes. Only then does the seeker show who it is.

use crate::{err, random, Ends, Keys, Res};
use hmac::{Hmac, Mac};
use std::sync::Arc;

const KK: &str = "Noise_KK_25519_ChaChaPoly_BLAKE2s";
pub const LINKS: usize = 96;
pub const QUESTION: usize = 32;
pub const ANSWER: usize = 16 + LINKS * 8;
pub const OPENING: usize = 8 + REPLY;
pub const REPLY: usize = 48;

pub type Secret = [u8; 32];
pub type Tag = [u8; 8];

fn hmac(key: &[u8], parts: &[&[u8]]) -> [u8; 32] {
    let mut m = Hmac::<sha2::Sha256>::new_from_slice(key).expect("any length is a key");
    parts.iter().for_each(|p| m.update(p));
    m.finalize().into_bytes().into()
}

/// False for a point of low order: with such a key every exchange gives zeros, so it proves nothing.
/// Which private key is used for the question makes no difference.
pub fn shares(key: &[u8; 32]) -> bool {
    x25519_dalek::StaticSecret::from(random::<32>()).diffie_hellman(&(*key).into()).was_contributory()
}

/// By this secret `seeker` recognises `announcer`. Both work it out from the account keys, so it is
/// never stored or sent and can't get out of step. Each direction has its own, so that a question
/// can't be thrown back.
fn secret(me: &Keys, peer: &[u8; 32], announcer: &[u8; 32], seeker: &[u8; 32]) -> Res<Secret> {
    let k = x25519_dalek::StaticSecret::from(me.private).diffie_hellman(&(*peer).into());
    if !k.was_contributory() {
        return Err("bad account key".into());
    }
    // HKDF-SHA256 without salt, 32 bytes
    let prk = hmac(&[0; 32], &[k.as_bytes()]);
    Ok(hmac(&prk, &[b"circles-recognise-1", announcer, seeker, &[1]]))
}

/// The secret by which `peer` recognises me.
pub fn shown_by_me(me: &Keys, peer: &[u8; 32]) -> Res<Secret> {
    secret(me, peer, &me.public, peer)
}

/// The secret by which I recognise `peer`.
pub fn shown_by(me: &Keys, peer: &[u8; 32]) -> Res<Secret> {
    secret(me, peer, peer, &me.public)
}

fn tag(s: &Secret, what: &str, c: &[u8; 32], n: &[u8; 16], at: &Ends) -> Tag {
    hmac(s, &[what.as_bytes(), &[0], c, n, at])[..8].try_into().unwrap()
}

pub fn connect(s: &Secret, c: &[u8; 32], n: &[u8; 16], at: &Ends) -> Tag {
    tag(s, "connect", c, n, at)
}

/// Message 2: a nonce, then a proof for each link among random ones, sorted. Always the same size.
pub fn answer(secrets: &[Secret], c: &[u8; 32], at: &Ends) -> ([u8; 16], Vec<u8>) {
    let n = random();
    let mut t: Vec<Tag> = secrets.iter().take(LINKS).map(|s| tag(s, "prove", c, &n, at)).collect();
    t.resize_with(LINKS, random);
    t.sort_unstable();
    (n, [&n[..], &t.concat()].concat())
}

/// Which of `secrets` answered? All are tried, so that the time says little.
pub fn recognise(a: &[u8; ANSWER], secrets: &[Secret], c: &[u8; 32], at: &Ends) -> ([u8; 16], Option<usize>) {
    let n: [u8; 16] = a[..16].try_into().unwrap();
    let mut found = None;
    for (i, s) in secrets.iter().enumerate() {
        let t = tag(s, "prove", c, &n, at);
        if a[16..].as_chunks().0.contains(&t) {
            found = Some(i);
        }
    }
    (n, found)
}

/// Whose opening is this?
pub fn opened_by(o: &[u8; OPENING], secrets: &[Secret], c: &[u8; 32], n: &[u8; 16], at: &Ends) -> Option<usize> {
    secrets.iter().enumerate().fold(None, |f, (i, s)| if connect(s, c, n, at) == o[..8] { Some(i) } else { f })
}

fn kk(first: bool, me: &Keys, peer: &[u8; 32], c: &[u8; 32], n: &[u8; 16]) -> Res<snow::HandshakeState> {
    let p = [&b"circles-1"[..], c, n].concat();
    let b = snow::Builder::new(KK.parse().map_err(err)?).prologue(&p).map_err(err)?;
    let b = b.local_private_key(&me.private).map_err(err)?.remote_public_key(peer).map_err(err)?;
    if first { b.build_initiator() } else { b.build_responder() }.map_err(err)
}

/// The seeker's half of the handshake.
pub struct Opening(snow::HandshakeState);

impl Opening {
    /// Message 3, for an account that was recognised.
    pub fn new(
        me: &Keys,
        peer: &[u8; 32],
        s: &Secret,
        c: &[u8; 32],
        n: &[u8; 16],
        at: &Ends,
    ) -> Res<(Opening, Vec<u8>)> {
        let mut k = kk(true, me, peer, c, n)?;
        let mut o = connect(s, c, n, at).to_vec();
        o.resize(OPENING, 0);
        k.write_message(&[], &mut o[8..]).map_err(err)?;
        Ok((Opening(k), o))
    }

    /// Message 3, for a stranger or when there is nothing to do. Random bytes would show: a real key
    /// is always a point on the curve, and three in four random values aren't. So it is a real
    /// first message, between nobody and nobody.
    pub fn nobodys(c: &[u8; 32], n: &[u8; 16]) -> Res<Vec<u8>> {
        let mut o = random::<8>().to_vec();
        o.resize(OPENING, 0);
        kk(true, &Keys::new(), &Keys::new().public, c, n)?.write_message(&[], &mut o[8..]).map_err(err)?;
        Ok(o)
    }

    /// Message 4 is there.
    pub fn done(mut self, reply: &[u8; REPLY]) -> Res<Channel> {
        self.0.read_message(reply, &mut [0; 64]).map_err(err)?;
        Channel::new(self.0)
    }
}

/// The announcer's half: the opening in, message 4 out.
pub fn reply(me: &Keys, peer: &[u8; 32], o: &[u8; OPENING], c: &[u8; 32], n: &[u8; 16]) -> Res<(Channel, Vec<u8>)> {
    let mut k = kk(false, me, peer, c, n)?;
    k.read_message(&o[8..], &mut [0; 64]).map_err(err)?;
    let mut r = vec![0; REPLY];
    k.write_message(&[], &mut r).map_err(err)?;
    Ok((Channel::new(k)?, r))
}

/// The same work for an opening that fits no link.
pub fn nobodys_reply(o: &[u8; OPENING], c: &[u8; 32], n: &[u8; 16]) {
    let _ = reply(&Keys::new(), &Keys::new().public, o, c, n);
}

/// What was agreed, in two halves, so that one thread can write while another reads. Each half counts
/// its own frames from 0. Nobody else can: two frames with one number would give both away.
pub struct Channel {
    pub ours: Ours,
    pub theirs: Theirs,
}
pub struct Ours(Arc<snow::StatelessTransportState>, u64);
pub struct Theirs(Arc<snow::StatelessTransportState>, u64);

pub const FRAME: usize = 65_535;

fn step(n: &mut u64) -> Res<u64> {
    let i = *n;
    *n = i.checked_add(1).ok_or("too many frames")?;
    Ok(i)
}

impl Channel {
    fn new(h: snow::HandshakeState) -> Res<Channel> {
        let t = Arc::new(h.into_stateless_transport_mode().map_err(err)?);
        Ok(Channel { ours: Ours(t.clone(), 0), theirs: Theirs(t, 0) })
    }
}

impl Ours {
    /// The number is used up even if this fails.
    pub fn seal(&mut self, m: &[u8]) -> Res<Vec<u8>> {
        let mut o = vec![0; m.len() + 16];
        self.0.write_message(step(&mut self.1)?, m, &mut o).map_err(err)?;
        Ok(o)
    }
}

impl Theirs {
    /// An error ends the conversation: after it, nothing fits any more.
    pub fn open(&mut self, b: &[u8]) -> Res<Vec<u8>> {
        let mut o = vec![0; b.len()];
        let l = self.0.read_message(step(&mut self.1)?, b, &mut o).map_err(err)?;
        o.truncate(l);
        Ok(o)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AT: Ends = [10, 0, 0, 1, 10, 0, 0, 2];

    /// A seeker asks an announcer with these links. What the seeker recognises.
    fn ask(seeker: &Keys, knows: &[[u8; 32]], announcer: &Keys, links: &[[u8; 32]], at: [Ends; 2]) -> Option<usize> {
        let by_me: Vec<_> = links.iter().map(|l| shown_by_me(announcer, l).unwrap()).collect();
        let by_them: Vec<_> = knows.iter().map(|l| shown_by(seeker, l).unwrap()).collect();
        let c = random();
        let (_, a) = answer(&by_me, &c, &at[1]);
        recognise(&a.try_into().unwrap(), &by_them, &c, &at[0]).1
    }

    #[test]
    fn only_linked_accounts_recognise_each_other() {
        let (a, b, x) = (Keys::new(), Keys::new(), Keys::new());
        assert_eq!(ask(&a, &[x.public, b.public], &b, &[a.public], [AT; 2]), Some(1));
        assert_eq!(ask(&b, &[a.public], &a, &[x.public, b.public], [AT; 2]), Some(0));
        assert_eq!(ask(&x, &[b.public], &b, &[a.public], [AT; 2]), None, "a stranger");
        assert_eq!(ask(&a, &[b.public], &b, &[], [AT; 2]), None, "b removed the link");
        let other = [10, 0, 0, 1, 10, 0, 0, 3];
        assert_eq!(ask(&a, &[b.public], &b, &[a.public], [AT, other]), None, "relayed between networks");
    }

    #[test]
    fn a_channel_opens_once_and_only_for_the_link() {
        let (a, b, x) = (Keys::new(), Keys::new(), Keys::new());
        let (c, n) = (random(), random());
        let s = shown_by(&a, &b.public).unwrap();
        assert_eq!(s, shown_by_me(&b, &a.public).unwrap());
        assert_ne!(s, shown_by(&b, &a.public).unwrap(), "each direction has its own");
        let (o, m3) = Opening::new(&a, &b.public, &s, &c, &n, &AT).unwrap();
        let m3: [u8; OPENING] = m3.try_into().unwrap();
        assert_eq!(opened_by(&m3, &[shown_by_me(&b, &x.public).unwrap(), s], &c, &n, &AT), Some(1));
        assert_eq!(opened_by(&m3, &[s], &random(), &n, &AT), None, "played back to another question");
        assert!(reply(&b, &x.public, &m3, &c, &n).is_err());
        assert!(reply(&b, &a.public, &m3, &random(), &n).is_err());
        let (mut cb, m4) = reply(&b, &a.public, &m3, &c, &n).unwrap();
        let mut ca = o.done(&m4.try_into().unwrap()).unwrap();
        let (f, g) = (ca.ours.seal(b"hello").unwrap(), ca.ours.seal(b"hello").unwrap());
        assert_ne!(f, g, "each frame has a number of its own");
        assert_eq!(cb.theirs.open(&f).unwrap(), b"hello");
        assert_eq!(cb.theirs.open(&g).unwrap(), b"hello");
        assert!(cb.theirs.open(&f).is_err(), "repeated");
        assert!(ca.theirs.open(&f).is_err(), "thrown back");
    }

    #[test]
    fn a_strangers_opening_looks_like_a_real_one() {
        let (c, n) = (random(), random());
        let o = Opening::nobodys(&c, &n).unwrap();
        assert_eq!(o.len(), OPENING);
        nobodys_reply(&o.try_into().unwrap(), &c, &n);
        nobodys_reply(&random(), &c, &n);
        assert_eq!(answer(&[], &c, &AT).1.len(), ANSWER);
    }

    /// For a reviewer, and for another implementation (section 10).
    #[test]
    fn fixed_values() {
        let (a, b) = (Keys::from([1; 32]), Keys::from([2; 32]));
        assert_eq!(crate::hex(&a.public), "a4e09292b651c278b9772c569f5fa9bb13d906b46ab68c9df9dc2b4409f8a209");
        let s = shown_by(&a, &b.public).unwrap();
        let (p, c) = (tag(&s, "prove", &[3; 32], &[4; 16], &AT), connect(&s, &[3; 32], &[4; 16], &AT));
        let v = [crate::hex(&crate::hash(&[b"a", b"bc"])), crate::hex(&s), crate::hex(&p), crate::hex(&c)];
        assert_eq!(v, FIXED);
    }
    const FIXED: [&str; 4] = [
        "3fafa1cf2f19a7c1129beb20cf0983f73a489a221fc0dd2f16d1be292d089205",
        "a3f61d862fc4c0d711589e8b0621b23a8a4dd24f8d1ca90f348b27d03c9b0b5c",
        "73976621dcdc3af2",
        "9e63a507e1cb54ad",
    ];
}
