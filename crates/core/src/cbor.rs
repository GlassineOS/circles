// SPDX-License-Identifier: GPL-2.0-or-later
//! The part of CBOR a conversation uses (section 3): deterministic encoding, and a decoder that
//! refuses everything else. A false length allocates nothing, and the number of values has a limit,
//! because a value of one byte takes 32 in memory and more.

use crate::Res;

const DEEPEST: u32 = 5;
/// Keys count too. The most that version 1 needs is about 2000, for the ids of `outstanding`.
const MOST_VALUES: u32 = 4096;

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Uint(u64),
    Bytes(Vec<u8>),
    Text(String),
    Array(Vec<Value>),
    Map(Vec<(String, Value)>),
    Bool(bool),
    /// A negative number or null: version 1 has neither, but a later one's keys may.
    Other,
}
use Value::*;

fn head(out: &mut Vec<u8>, major: u8, n: u64) {
    let m = major << 5;
    match n {
        0..=23 => out.push(m | n as u8),
        24..=0xff => out.extend([m | 24, n as u8]),
        0x100..=0xffff => {
            out.push(m | 25);
            out.extend((n as u16).to_be_bytes());
        }
        0x1_0000..=0xffff_ffff => {
            out.push(m | 26);
            out.extend((n as u32).to_be_bytes());
        }
        _ => {
            out.push(m | 27);
            out.extend(n.to_be_bytes());
        }
    }
}

/// The order of keys: by their encoded bytes, so shorter ones first.
fn order(a: &str, b: &str) -> std::cmp::Ordering {
    (a.len(), a).cmp(&(b.len(), b))
}

impl Value {
    pub fn write(&self, out: &mut Vec<u8>) {
        match self {
            Uint(n) => head(out, 0, *n),
            Bytes(b) => {
                head(out, 2, b.len() as u64);
                out.extend(b);
            }
            Text(s) => {
                head(out, 3, s.len() as u64);
                out.extend(s.as_bytes());
            }
            Array(v) => {
                head(out, 4, v.len() as u64);
                v.iter().for_each(|x| x.write(out));
            }
            Map(m) => {
                let mut m: Vec<_> = m.iter().collect();
                m.sort_by(|a, b| order(&a.0, &b.0));
                head(out, 5, m.len() as u64);
                for (k, v) in m {
                    Text(k.clone()).write(out);
                    v.write(out);
                }
            }
            Bool(b) => out.push(0xf4 | *b as u8),
            Other => out.push(0xf6),
        }
    }

    pub fn read(b: &[u8]) -> Res<Value> {
        let mut r = Reader { b, left: MOST_VALUES };
        let v = r.value(0)?;
        if r.b.is_empty() {
            Ok(v)
        } else {
            Err("bytes after the end".into())
        }
    }

    pub fn get(&self, key: &str) -> Res<&Value> {
        let Map(m) = self else { return Err("not a map".into()) };
        m.iter().find(|(k, _)| k == key).map(|(_, v)| v).ok_or_else(|| format!("no {key}"))
    }
    pub fn uint(&self, key: &str) -> Res<u64> {
        match self.get(key)? {
            Uint(n) if *n <= 1 << 48 => Ok(*n),
            _ => Err(format!("bad {key}")),
        }
    }
    pub fn bytes(&self, key: &str) -> Res<&[u8]> {
        match self.get(key)? {
            Bytes(b) => Ok(b),
            _ => Err(format!("bad {key}")),
        }
    }
    pub fn fixed<const N: usize>(&self, key: &str) -> Res<[u8; N]> {
        self.bytes(key)?.try_into().map_err(|_| format!("bad {key}"))
    }
    pub fn text(&self, key: &str) -> Res<&str> {
        match self.get(key)? {
            Text(s) => Ok(s),
            _ => Err(format!("bad {key}")),
        }
    }
    pub fn flag(&self, key: &str) -> Res<bool> {
        match self.get(key)? {
            Bool(b) => Ok(*b),
            _ => Err(format!("bad {key}")),
        }
    }
    pub fn list(&self, key: &str) -> Res<&[Value]> {
        match self.get(key)? {
            Array(v) => Ok(v),
            _ => Err(format!("bad {key}")),
        }
    }
}

struct Reader<'a> {
    b: &'a [u8],
    /// how many values may still come
    left: u32,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: u64) -> Res<&'a [u8]> {
        if n > self.b.len() as u64 {
            return Err("cut off".into());
        }
        let (a, b) = self.b.split_at(n as usize);
        self.b = b;
        Ok(a)
    }

    fn number(&mut self, info: u8) -> Res<u64> {
        let (n, least) = match info {
            0..=23 => return Ok(info as u64),
            24 => (self.take(1)?[0] as u64, 24),
            25 => (u16::from_be_bytes(self.take(2)?.try_into().unwrap()) as u64, 0x100),
            26 => (u32::from_be_bytes(self.take(4)?.try_into().unwrap()) as u64, 0x1_0000),
            27 => (u64::from_be_bytes(self.take(8)?.try_into().unwrap()), 0x1_0000_0000),
            _ => return Err("no definite length".into()),
        };
        if n < least {
            return Err("not the shortest form".into());
        }
        Ok(n)
    }

    fn text(&mut self, n: u64) -> Res<String> {
        String::from_utf8(self.take(n)?.to_vec()).map_err(|_| "not UTF-8".into())
    }

    fn one_more(&mut self) -> Res<()> {
        self.left = self.left.checked_sub(1).ok_or("too many values")?;
        Ok(())
    }

    fn value(&mut self, depth: u32) -> Res<Value> {
        self.one_more()?;
        let first = self.take(1)?[0];
        let (major, info) = (first >> 5, first & 31);
        if major == 7 {
            return match info {
                20 | 21 => Ok(Bool(info == 21)),
                22 => Ok(Other),
                _ => Err("a kind of value that isn't used".into()),
            };
        }
        let n = self.number(info)?;
        if matches!(major, 4 | 5) && depth >= DEEPEST {
            return Err("too many levels".into());
        }
        match major {
            0 => Ok(Uint(n)),
            1 => Ok(Other),
            2 => Ok(Bytes(self.take(n)?.to_vec())),
            3 => Ok(Text(self.text(n)?)),
            // every element takes a byte at least, so a false length ends here and not in memory
            4 if n <= self.b.len() as u64 => (0..n).map(|_| self.value(depth + 1)).collect::<Res<_>>().map(Array),
            5 if n <= self.b.len() as u64 / 2 => {
                let mut m: Vec<(String, Value)> = vec![];
                for _ in 0..n {
                    self.one_more()?;
                    let first = self.take(1)?[0];
                    if first >> 5 != 3 {
                        return Err("a key that isn't text".into());
                    }
                    let l = self.number(first & 31)?;
                    let k = self.text(l)?;
                    if m.last().is_some_and(|(before, _)| order(before, &k).is_ge()) {
                        return Err("keys twice or out of order".into());
                    }
                    m.push((k, self.value(depth + 1)?));
                }
                Ok(Map(m))
            }
            6 => Err("a tag".into()),
            _ => Err("cut off".into()),
        }
    }
}

/// One message: its kind, and a map.
pub fn message(kind: &str, fields: Vec<(&str, Value)>) -> Vec<u8> {
    let mut out = vec![];
    let m = Map(fields.into_iter().map(|(k, v)| (k.to_string(), v)).collect());
    Array(vec![Text(kind.into()), m]).write(&mut out);
    out
}

pub fn open(b: &[u8]) -> Res<(String, Value)> {
    let Array(v) = Value::read(b)? else { return Err("not a message".into()) };
    match <[Value; 2]>::try_from(v) {
        Ok([Text(kind), m @ Map(_)]) => Ok((kind, m)),
        _ => Err("not a message".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_written_is_read() {
        let m = message(
            "offer",
            vec![
                ("len", Uint(524_288)),
                ("id", Bytes(vec![1; 16])),
                ("cap", Text("org.glassine.Doodle".into())),
                ("about", Map(vec![])),
                ("list", Array(vec![Bool(true), Uint(23), Uint(24), Uint(65_536), Uint(1 << 40)])),
            ],
        );
        let (k, v) = open(&m).unwrap();
        assert_eq!((k.as_str(), v.uint("len").unwrap()), ("offer", 524_288));
        assert_eq!(v.fixed::<16>("id").unwrap(), [1; 16]);
        assert!(v.fixed::<15>("id").is_err() && v.uint("id").is_err() && v.uint("none").is_err());
        for n in 0..m.len() {
            assert!(open(&m[..n]).is_err(), "cut at {n}");
        }
    }

    #[test]
    fn everything_else_is_refused() {
        for (b, why) in [
            (&[0x9f, 0xff][..], "a list without a length"),
            (&[0x5f, 0x41, 0, 0xff], "bytes without a length"),
            (&[0xc0, 0x00], "a tag"),
            (&[0xf9, 0x3c, 0x00], "floating point"),
            (&[0x18, 0x17], "not the shortest form"),
            (&[0xa2, 0x61, b'a', 0, 0x61, b'a', 0], "a key twice"),
            (&[0xa2, 0x61, b'b', 0, 0x61, b'a', 0], "keys out of order"),
            (&[0xa1, 0x00, 0x00], "a key that is a number"),
            (&[0x81, 0x81, 0x81, 0x81, 0x81, 0x81, 0x00], "six levels"),
            (&[0x00, 0x00], "trailing bytes"),
            (&[0x9b, 0, 0, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff], "a huge list"),
            (&[0xbb, 0, 0, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff], "a huge map"),
            (&[0x5b, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff], "huge bytes"),
            (&[0x61, 0xff], "text that isn't UTF-8"),
            (&[], "nothing"),
        ] {
            assert!(Value::read(b).is_err(), "{why}");
        }
        assert!(Value::read(&[0x81, 0x81, 0x81, 0x81, 0x81, 0x00]).is_ok());
    }

    #[test]
    fn the_number_of_values_has_a_limit() {
        let list = |n: usize, one: &[u8]| [&[0x99, (n >> 8) as u8, n as u8], &one.repeat(n)[..]].concat();
        let most = MOST_VALUES as usize;
        assert!(Value::read(&list(most - 1, &[0xf6])).is_ok());
        assert!(Value::read(&list(most, &[0xf6])).is_err());
        assert!(Value::read(&list(most / 2, &[0x81, 0xf6])).is_err(), "inside others");
        assert!(Value::read(&list(most / 3 + 1, &[0xa1, 0x61, b'a', 0xf6])).is_err(), "keys count");
        let ids = Array((0..2000).map(|_| Bytes(vec![7; 16])).collect());
        assert!(open(&message("outstanding", vec![("ids", ids), ("last", Bool(true))])).is_ok());
    }

    #[test]
    fn random_bytes_do_no_harm() {
        for _ in 0..20_000 {
            let b: [u8; 64] = crate::random();
            let _ = open(&b[..b[0] as usize % 64]);
        }
    }
}
