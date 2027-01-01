// SPDX-License-Identifier: GPL-2.0-or-later
//! A doodle: 1024 x 1024 grey pixels (docs/service.md), the pen strokes on it, and drawing it
//! at another size. Strokes are drawn straight into the pixels as they come, so ink costs only
//! the pixels it touches.

use std::sync::Arc;

pub const SIDE: usize = 1024;
/// 4 bits for each pixel
pub const BYTES: usize = SIDE * SIDE / 2;
/// the radius of the three widths, in pixels of the doodle
pub const WIDTHS: [f32; 3] = [3.0, 7.0, 15.0];
const ERASER: f32 = 32.0;
/// the side of a small picture of a received doodle
pub const THUMB: usize = 256;

/// A square grey picture, 0 black, 255 white.
#[derive(Clone, Debug, PartialEq)]
pub struct Grey {
    pub side: usize,
    pub px: Vec<u8>,
}

impl Grey {
    pub fn white(side: usize) -> Grey {
        Grey { side, px: vec![255; side * side] }
    }

    /// A smaller picture, each pixel the average of those it stands for.
    pub fn small(&self, side: usize) -> Grey {
        let k = (self.side / side).max(1);
        let side = self.side / k;
        let mut out = Grey::white(side);
        for y in 0..side {
            for x in 0..side {
                let sum: u32 = (0..k)
                    .flat_map(|j| self.px[(y * k + j) * self.side + x * k..][..k].iter())
                    .map(|&v| v as u32)
                    .sum();
                out.px[y * side + x] = (sum / (k * k) as u32) as u8;
            }
        }
        out
    }

    /// Writes the part `at` of this picture, drawn `size` pixels wide, as XRGB into `out`, whose
    /// rows are `stride` bytes; `out` begins at the part's first pixel.
    pub fn resample(&self, size: usize, at: Area, out: &mut [u8], stride: usize) {
        let step = self.side as f32 / size.max(1) as f32;
        // points taken of each pixel, per axis
        let n = if step < 1.1 { 1 } else { (step.ceil() as usize).min(4) };
        let last = self.side - 1;
        let place = |d: usize, i: usize| (((d as f32 + (i as f32 + 0.5) / n as f32) * step) as usize).min(last);
        let xs: Vec<usize> = (at.x..at.x + at.w).flat_map(|x| (0..n).map(move |i| place(x, i))).collect();
        for row in 0..at.h {
            let mut ys = [0; 4];
            for (j, y) in ys.iter_mut().take(n).enumerate() {
                *y = place(at.y + row, j) * self.side;
            }
            let line = &mut out[row * stride..][..at.w * 4];
            for (x, px) in line.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let mut sum = 0u32;
                for &y in &ys[..n] {
                    for &sx in &xs[x * n..][..n] {
                        sum += self.px[y + sx] as u32;
                    }
                }
                let v = (sum / (n * n) as u32) as u8;
                px.copy_from_slice(&[v, v, v, 255]);
            }
        }
    }
}

/// The doodle on the wire: rows of 4-bit pixels, the left one in the high bits.
pub fn pack(g: &Grey) -> Vec<u8> {
    let q = |v: u8| (v as u16 * 15 + 127) / 255;
    g.px.as_chunks::<2>().0.iter().map(|p| (q(p[0]) << 4 | q(p[1])) as u8).collect()
}

pub fn unpack(d: &[u8]) -> Option<Grey> {
    (d.len() == BYTES)
        .then(|| Grey { side: SIDE, px: d.iter().flat_map(|&b| [(b >> 4) * 17, (b & 15) * 17]).collect() })
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub fn to_base64(d: &[u8]) -> String {
    let mut s = String::with_capacity(d.len().div_ceil(3) * 4);
    for c in d.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            s.push(if i <= c.len() { B64[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
        }
    }
    s
}

pub fn from_base64(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len() / 4 * 3);
    let (mut n, mut bits) = (0u32, 0);
    for c in s.trim_end_matches('=').bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        n = n << 6 | v as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((n >> bits) as u8);
        }
    }
    Some(out)
}

/// A rectangle of whole pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Area {
    pub x: usize,
    pub y: usize,
    pub w: usize,
    pub h: usize,
}

impl Area {
    pub fn union(self, o: Area) -> Area {
        if self.w == 0 {
            return o;
        }
        if o.w == 0 {
            return self;
        }
        let (x, y) = (self.x.min(o.x), self.y.min(o.y));
        Area { x, y, w: (self.x + self.w).max(o.x + o.w) - x, h: (self.y + self.h).max(o.y + o.h) - y }
    }
}

type Point = (f32, f32);

#[derive(Clone, Debug)]
struct Stroke {
    radius: f32,
    eraser: bool,
    pts: Vec<Point>,
}

#[derive(Clone, Debug)]
enum Op {
    Stroke(Stroke),
    Clear,
}

/// A thick line from `a` to `b` with round ends.
fn capsule(g: &mut Grey, a: Point, b: Point, r: f32, eraser: bool) -> Area {
    let clamp = |v: f32| (v.max(0.0) as usize).min(g.side);
    let (x0, y0) = (clamp(a.0.min(b.0) - r - 1.0), clamp(a.1.min(b.1) - r - 1.0));
    let (x1, y1) = (clamp(a.0.max(b.0) + r + 2.0), clamp(a.1.max(b.1) + r + 2.0));
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len2 = (dx * dx + dy * dy).max(1e-6);
    let far = (r + 0.5) * (r + 0.5);
    let near = (r - 0.5).max(0.0) * (r - 0.5).max(0.0);
    for y in y0..y1 {
        let py = y as f32 + 0.5 - a.1;
        let row = &mut g.px[y * g.side..][..g.side];
        for (x, v) in row.iter_mut().enumerate().take(x1).skip(x0) {
            let px = x as f32 + 0.5 - a.0;
            let t = ((px * dx + py * dy) / len2).clamp(0.0, 1.0);
            let d2 = (px - t * dx) * (px - t * dx) + (py - t * dy) * (py - t * dy);
            if d2 >= far {
                continue;
            }
            let cover = if d2 <= near { 255 } else { ((r + 0.5 - d2.sqrt()) * 255.0).clamp(0.0, 255.0) as u8 };
            *v = if eraser { (*v).max(cover) } else { (*v).min(255 - cover) };
        }
    }
    Area { x: x0, y: y0, w: x1.saturating_sub(x0), h: y1.saturating_sub(y0) }
}

fn mid(a: Point, b: Point) -> Point {
    ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0)
}

/// Draws what point `i` of the stroke adds: a smooth curve through the midpoints, which ends
/// half way to the newest point.
fn piece(g: &mut Grey, s: &Stroke, i: usize) -> Area {
    let (p, r, e) = (&s.pts, s.radius, s.eraser);
    match i {
        0 => capsule(g, p[0], p[0], r, e),
        1 => capsule(g, p[0], mid(p[0], p[1]), r, e),
        _ => {
            let (a, c, b) = (mid(p[i - 2], p[i - 1]), p[i - 1], mid(p[i - 1], p[i]));
            let len = (c.0 - a.0).hypot(c.1 - a.1) + (b.0 - c.0).hypot(b.1 - c.1);
            let n = (len / 6.0).ceil().max(1.0) as usize;
            let (mut from, mut area) = (a, Area::default());
            for k in 1..=n {
                let t = k as f32 / n as f32;
                let u = 1.0 - t;
                let to = (u * u * a.0 + 2.0 * u * t * c.0 + t * t * b.0, u * u * a.1 + 2.0 * u * t * c.1 + t * t * b.1);
                area = area.union(capsule(g, from, to, r, e));
                from = to;
            }
            area
        }
    }
}

/// The last half step, up to where the pen left.
fn tail(g: &mut Grey, s: &Stroke) -> Area {
    match s.pts[..] {
        [.., a, b] => capsule(g, mid(a, b), b, s.radius, s.eraser),
        _ => Area::default(),
    }
}

/// The radius of a line of this width, in pixels of the doodle.
pub fn radius(width: usize, eraser: bool) -> f32 {
    if eraser {
        ERASER
    } else {
        WIDTHS[width.min(2)]
    }
}

/// The drawing page's doodle.
#[derive(Debug)]
pub struct Canvas {
    pub image: Grey,
    done: Vec<Op>,
    active: Option<Stroke>,
    /// counts the changes that repaint the whole canvas
    pub version: u64,
}

impl Default for Canvas {
    fn default() -> Canvas {
        Canvas { image: Grey::white(SIDE), done: Vec::new(), active: None, version: 0 }
    }
}

impl Canvas {
    pub fn begin(&mut self, at: Point, width: usize, eraser: bool) -> Area {
        self.end();
        let s = Stroke { radius: radius(width, eraser), eraser, pts: vec![at] };
        let a = piece(&mut self.image, &s, 0);
        self.active = Some(s);
        a
    }

    pub fn extend(&mut self, at: Point) -> Area {
        let Some(s) = &mut self.active else { return Area::default() };
        let last = s.pts[s.pts.len() - 1];
        if (at.0 - last.0).hypot(at.1 - last.1) < 2.0 {
            return Area::default();
        }
        s.pts.push(at);
        piece(&mut self.image, s, s.pts.len() - 1)
    }

    pub fn end(&mut self) -> Area {
        let Some(s) = self.active.take() else { return Area::default() };
        let a = tail(&mut self.image, &s);
        self.done.push(Op::Stroke(s));
        a
    }

    pub fn drawing(&self) -> bool {
        self.active.is_some()
    }

    /// The stroke being drawn was not meant (a palm before the pen).
    pub fn cancel(&mut self) {
        if self.active.take().is_some() {
            self.replay();
        }
    }

    fn replay(&mut self) {
        self.image.px.fill(255);
        let from = self.done.iter().rposition(|o| matches!(o, Op::Clear)).map_or(0, |i| i + 1);
        for op in &self.done[from..] {
            if let Op::Stroke(s) = op {
                for i in 0..s.pts.len() {
                    piece(&mut self.image, s, i);
                }
                tail(&mut self.image, s);
            }
        }
        self.version += 1;
    }

    /// Takes back the last stroke, or a clear.
    pub fn undo(&mut self) {
        self.end();
        if self.done.pop().is_some() {
            self.replay();
        }
    }

    pub fn clear(&mut self) {
        self.end();
        if !self.is_blank() {
            self.done.push(Op::Clear);
            self.replay();
        }
    }

    /// A new, empty drawing.
    pub fn reset(&mut self) {
        *self = Canvas { version: self.version + 1, ..Canvas::default() };
    }

    pub fn is_blank(&self) -> bool {
        self.image.px.iter().all(|&v| v == 255)
    }

    pub fn can_undo(&self) -> bool {
        !self.done.is_empty() || self.active.is_some()
    }
}

/// A received doodle, small, as the list shows it.
pub fn thumb(g: &Grey) -> Arc<Grey> {
    Arc::new(g.small(THUMB))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn four_bits_a_pixel_the_left_one_high() {
        let mut g = Grey::white(SIDE);
        g.px[0] = 0;
        g.px[3] = 0;
        let d = pack(&g);
        assert_eq!(d.len(), 524_288);
        assert_eq!((d[0], d[1], d[2]), (0x0f, 0xf0, 0xff));
        assert_eq!(unpack(&d).unwrap(), g);
        assert!(unpack(&d[1..]).is_none());
    }

    #[test]
    fn base64_there_and_back() {
        for n in 0..10 {
            let d: Vec<u8> = (0..n).map(|i| (i * 83 + 7) as u8).collect();
            assert_eq!(from_base64(&to_base64(&d)).unwrap(), d);
        }
        assert_eq!(to_base64(b"ab"), "YWI=");
        assert!(from_base64("a b").is_none());
    }

    #[test]
    fn undo_takes_back_a_stroke_and_a_clear() {
        let mut c = Canvas::default();
        c.begin((10.0, 10.0), 1, false);
        for i in 1..20 {
            c.extend((10.0 + i as f32 * 20.0, 10.0 + (i % 3) as f32 * 9.0));
        }
        c.end();
        let one = c.image.clone();
        c.begin((500.0, 500.0), 2, false);
        c.end();
        c.undo();
        assert_eq!(c.image, one);
        c.clear();
        assert!(c.is_blank());
        c.undo();
        assert_eq!(c.image, one);
        c.undo();
        assert!(c.is_blank() && !c.can_undo());
    }

    #[test]
    fn a_segment_touches_only_its_own_pixels() {
        let mut c = Canvas::default();
        c.begin((100.0, 100.0), 0, false);
        let a = c.extend((140.0, 100.0));
        assert!(a.x >= 90 && a.w <= 60 && a.h <= 12, "{a:?}");
        assert_eq!(c.image.px[100 * SIDE + 110], 0);
        c.cancel();
        assert!(c.is_blank());
    }

    #[test]
    fn the_same_size_is_the_same_pixels() {
        let mut g = Grey::white(8);
        g.px[9] = 0;
        let mut out = vec![0; 8 * 8 * 4];
        g.resample(8, Area { x: 0, y: 0, w: 8, h: 8 }, &mut out, 32);
        assert_eq!((out[9 * 4], out[10 * 4]), (0, 255));
        assert_eq!(g.small(4).px[0], 191);
    }
}
