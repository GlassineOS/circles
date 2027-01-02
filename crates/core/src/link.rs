// SPDX-License-Identifier: GPL-2.0-or-later
//! Linking (section 4). `Pipe` is a Noise NN channel and runs in the process that strangers reach.
//! `Attempt` holds the keys of the comparison, in the order of Matrix's `m.sas.v1`, and runs in the
//! service. Between the two pass messages of fixed sizes only.

use crate::{err, hash, hex, random, Res};
use vodozemac::{
    sas::{EstablishedSas, Mac, Sas},
    Curve25519PublicKey,
};

const NN: &str = "Noise_NN_25519_ChaChaPoly_BLAKE2s";
const VERSION: &[u8] = b"circles-link-1";
const NAME: usize = 64;
/// The longest frame in linking: an `identity` and its seal, with room.
pub const FRAME: usize = 200;
pub const GRID: usize = 16;

#[derive(Clone, Debug, PartialEq)]
pub enum Msg {
    Start { attempt: [u8; 16], name: String },
    Commit([u8; 32]),
    Key([u8; 32]),
    Identity { name: String, key: [u8; 32], mac: [u8; 32] },
}

/// A name is 1 to 64 bytes without control characters or any that change how the text around it
/// reads.
pub fn good_name(n: &str) -> bool {
    n.len() <= NAME && !n.trim().is_empty() && !n.chars().any(unseen)
}

/// A character that doesn't show, or turns the text around.
pub(crate) fn unseen(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{ad}' | '\u{61c}' | '\u{180e}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}' | '\u{feff}' | '\u{fff9}'..='\u{fffb}' | '\u{e0000}'..='\u{e007f}')
}

fn name_out(n: &str) -> Vec<u8> {
    let mut v = vec![n.len() as u8];
    v.extend(n.as_bytes());
    v.resize(1 + NAME, 0);
    v
}

fn name_in(b: &[u8]) -> Res<String> {
    let l = b[0] as usize;
    if l > NAME || b[1 + l..].iter().any(|x| *x != 0) {
        return Err("bad name".into());
    }
    let n = String::from_utf8(b[1..1 + l].to_vec()).map_err(|_| "bad name")?;
    if good_name(&n) {
        Ok(n)
    } else {
        Err("bad name".into())
    }
}

impl Msg {
    pub fn pack(&self) -> Vec<u8> {
        match self {
            Msg::Start { attempt, name } => [&[1][..], attempt, &name_out(name)].concat(),
            Msg::Commit(h) => [&[2][..], h].concat(),
            Msg::Key(k) => [&[3][..], k].concat(),
            Msg::Identity { name, key, mac } => [&[4][..], &name_out(name), key, mac].concat(),
        }
    }

    pub fn unpack(b: &[u8]) -> Res<Msg> {
        let a = |from: usize| -> [u8; 32] { b[from..from + 32].try_into().unwrap() };
        match (b.first(), b.len()) {
            (Some(1), 82) => Ok(Msg::Start { attempt: b[1..17].try_into().unwrap(), name: name_in(&b[17..])? }),
            (Some(2), 33) => Ok(Msg::Commit(a(1))),
            (Some(3), 33) => Ok(Msg::Key(a(1))),
            (Some(4), 130) => Ok(Msg::Identity { name: name_in(&b[1..66])?, key: a(66), mac: a(98) }),
            _ => Err("not a message of linking".into()),
        }
    }
}

enum Noise {
    Shaking(Box<snow::HandshakeState>),
    Open(Box<snow::TransportState>),
    Broken,
}

pub struct Pipe {
    noise: Noise,
    first: bool,
    /// of the handshake, once it is done
    pub hash: [u8; 32],
}

impl Pipe {
    /// The first side also gets its handshake message.
    pub fn new(first: bool) -> Res<(Pipe, Option<Vec<u8>>)> {
        let b = snow::Builder::new(NN.parse().map_err(err)?).prologue(VERSION).map_err(err)?;
        let mut n = if first { b.build_initiator() } else { b.build_responder() }.map_err(err)?;
        let out = if first { Some(shake(&mut n)?) } else { None };
        Ok((Pipe { noise: Noise::Shaking(Box::new(n)), first, hash: [0; 32] }, out))
    }

    /// The other side's handshake message in. The second side gets its own to send.
    pub fn shake(&mut self, b: &[u8]) -> Res<Option<Vec<u8>>> {
        let Noise::Shaking(mut n) = std::mem::replace(&mut self.noise, Noise::Broken) else {
            return Err("open already".into());
        };
        n.read_message(b, &mut [0; FRAME]).map_err(err)?;
        let out = if self.first { None } else { Some(shake(&mut n)?) };
        self.hash = n.get_handshake_hash().try_into().map_err(err)?;
        self.noise = Noise::Open(Box::new(n.into_transport_mode().map_err(err)?));
        Ok(out)
    }

    pub fn seal(&mut self, m: &Msg) -> Res<Vec<u8>> {
        let Noise::Open(n) = &mut self.noise else { return Err("not open".into()) };
        let mut o = vec![0; FRAME];
        let l = n.write_message(&m.pack(), &mut o).map_err(err)?;
        o.truncate(l);
        Ok(o)
    }

    pub fn open(&mut self, b: &[u8]) -> Res<Msg> {
        let Noise::Open(n) = &mut self.noise else { return Err("not open".into()) };
        let mut o = vec![0; b.len()];
        let l = n.read_message(b, &mut o).map_err(err)?;
        Msg::unpack(&o[..l])
    }
}

fn shake(n: &mut snow::HandshakeState) -> Res<Vec<u8>> {
    let mut o = vec![0; FRAME];
    let l = n.write_message(&[], &mut o).map_err(err)?;
    o.truncate(l);
    Ok(o)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Peer {
    pub name: String,
    pub key: [u8; 32],
}

/// One try at linking. Any error ends it for good.
pub struct Attempt {
    first: bool,
    /// of the pipe
    hash: [u8; 32],
    /// The first side's random number for this attempt.
    pub id: [u8; 16],
    sas: Option<Sas>,
    mine: [u8; 32],
    commitment: Option<[u8; 32]>,
    done: Option<EstablishedSas>,
    info: String,
    pictures: Option<[u8; 7]>,
    grid: Vec<u8>,
    chosen: bool,
    peer: Option<Peer>,
    me: Peer,
    /// What the other side called itself before: in its announcement, or in its `start`.
    shown: Option<String>,
    dead: bool,
}

impl Attempt {
    /// For the side that picked the other by the name `shown`. The message goes out first.
    pub fn first(me: Peer, hash: [u8; 32], shown: &str) -> Res<(Attempt, Msg)> {
        let a = Attempt::new(true, me, hash, random(), Some(shown.into()))?;
        let m = Msg::Start { attempt: a.id, name: a.me.name.clone() };
        Ok((a, m))
    }

    /// For the side that was asked, from the other's `start`.
    pub fn second(me: Peer, hash: [u8; 32], start: &Msg) -> Res<Attempt> {
        let Msg::Start { attempt, name } = start else { return Err("no start".into()) };
        Attempt::new(false, me, hash, *attempt, Some(name.clone()))
    }

    fn new(first: bool, me: Peer, hash: [u8; 32], id: [u8; 16], shown: Option<String>) -> Res<Attempt> {
        if !good_name(&me.name) {
            return Err("bad name".into());
        }
        let sas = Sas::new();
        let mine = sas.public_key().to_bytes();
        Ok(Attempt {
            first,
            hash,
            id,
            sas: Some(sas),
            mine,
            commitment: None,
            done: None,
            info: String::new(),
            pictures: None,
            grid: vec![],
            chosen: false,
            peer: None,
            me,
            shown,
            dead: false,
        })
    }

    pub fn name(&self) -> &str {
        self.shown.as_deref().unwrap_or_default()
    }

    /// The second person said yes to the question.
    pub fn accept(&mut self) -> Res<Msg> {
        if self.dead || self.first || self.commitment.is_some() {
            return Err("not now".into());
        }
        let c = self.commit(&self.mine);
        self.commitment = Some(c);
        Ok(Msg::Commit(c))
    }

    pub fn read(&mut self, m: Msg) -> Res<Option<Msg>> {
        if self.dead {
            return Err("ended".into());
        }
        let r = self.step(m);
        if r.is_err() {
            self.end();
        }
        r
    }

    fn end(&mut self) {
        self.dead = true;
        self.pictures = None;
        self.peer = None;
        self.grid.clear();
    }

    fn step(&mut self, m: Msg) -> Res<Option<Msg>> {
        let agreed = self.done.is_some();
        match m {
            Msg::Commit(c) if self.first && self.commitment.is_none() => {
                self.commitment = Some(c);
                Ok(Some(Msg::Key(self.mine)))
            }
            Msg::Key(k) if self.commitment.is_some() && !agreed => {
                if self.first {
                    if Some(self.commit(&k)) != self.commitment {
                        return Err("the key isn't the one promised".into());
                    }
                    self.agree(k)?;
                    Ok(None)
                } else {
                    self.agree(k)?;
                    Ok(Some(Msg::Key(self.mine)))
                }
            }
            // The second side vouches first; the first side only after its own person chose.
            Msg::Identity { name, key, mac } if self.peer.is_none() && self.chosen != self.first => {
                let Some(done) = &self.done else { return Err("out of order".into()) };
                let p = Peer { name, key };
                done.verify_mac(&input(&p), &self.role(!self.first), &Mac::from_slice(&mac)).map_err(err)?;
                if self.shown.as_ref() != Some(&p.name) {
                    return Err("another name than before".into());
                }
                if p.key == self.me.key || !crate::channel::shares(&p.key) {
                    return Err("not another account's key".into());
                }
                self.peer = Some(p);
                Ok(None)
            }
            _ => Err("out of order".into()),
        }
    }

    fn commit(&self, key: &[u8; 32]) -> [u8; 32] {
        hash(&[b"circles-commit", VERSION, &self.hash, &self.id, key])
    }

    fn agree(&mut self, theirs: [u8; 32]) -> Res<()> {
        let (f, s) = if self.first { (self.mine, theirs) } else { (theirs, self.mine) };
        self.info = hex(&hash(&[b"circles-sas", VERSION, &self.hash, &self.id, &f, &s]));
        let sas = self.sas.take().ok_or("used already")?;
        let d = sas.diffie_hellman(Curve25519PublicKey::from_bytes(theirs)).map_err(err)?;
        let p = d.bytes(&self.info).emoji_indices();
        self.grid = grid(&p);
        self.pictures = Some(p);
        self.done = Some(d);
        Ok(())
    }

    fn role(&self, first: bool) -> String {
        format!("circles-identity|{}|{}", if first { "first" } else { "second" }, self.info)
    }

    /// The seven pictures of this screen, for the other person to tap on theirs.
    pub fn pictures(&self) -> Option<[u8; 7]> {
        self.pictures
    }

    /// Sixteen different pictures in which this side's person taps the seven of the other screen.
    /// With someone in the middle most of those aren't there, so a careless person gets stuck
    /// instead of guessing right.
    pub fn grid(&self) -> &[u8] {
        &self.grid
    }

    /// It is this side's turn to tap. The first side's comes when the other has vouched.
    pub fn may_choose(&self) -> bool {
        !self.dead && !self.chosen && self.pictures.is_some() && (!self.first || self.peer.is_some())
    }

    /// The person tapped seven pictures. Only the right ones make this side vouch for its key.
    pub fn choose(&mut self, taps: &[u8]) -> Res<Msg> {
        if !self.may_choose() || self.pictures.as_ref().map(|p| &p[..]) != Some(taps) {
            self.end();
            return Err("not the same pictures".into());
        }
        self.chosen = true;
        let mac = self.done.as_ref().ok_or("not now")?.calculate_mac(&input(&self.me), &self.role(self.first));
        let mac = mac.as_bytes().try_into().map_err(err)?;
        Ok(Msg::Identity { name: self.me.name.clone(), key: self.me.key, mac })
    }

    /// The other account, once this person chose and the other side vouched.
    pub fn peer(&self) -> Option<&Peer> {
        self.peer.as_ref().filter(|_| self.chosen && !self.dead)
    }
}

fn input(p: &Peer) -> String {
    hex(&hash(&[b"peer", p.name.as_bytes(), &p.key]))
}

fn grid(right: &[u8; 7]) -> Vec<u8> {
    let mut g: Vec<u8> = vec![];
    for x in right {
        if !g.contains(x) {
            g.push(*x);
        }
    }
    while g.len() < GRID {
        let x = random::<1>()[0] % 64;
        if !g.contains(&x) {
            g.push(x);
        }
    }
    let mut k: Vec<([u8; 8], u8)> = g.into_iter().map(|x| (random(), x)).collect();
    k.sort_unstable();
    k.into_iter().map(|x| x.1).collect()
}
