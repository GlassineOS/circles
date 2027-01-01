// SPDX-License-Identifier: GPL-2.0-or-later
//! A page as a list of things to draw and places to tap (the scene). Drawing and the compositor
//! are not involved, so the layout can be tested, and so the app can tell which rectangles
//! changed between two scenes: it draws and damages only those.

use crate::doodle::Grey;
use std::sync::Arc;

pub const PAD: f64 = 12.0;
pub const GAP: f64 = 14.0;
/// the widest a column of text and buttons gets
pub const COLUMN: f64 = 720.0;
/// how far a box's shadow or border may reach beyond its rectangle
const REACH: f64 = 8.0;

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Rect {
    pub fn new(x: f64, y: f64, w: f64, h: f64) -> Rect {
        Rect { x, y, w, h }
    }
    pub fn right(&self) -> f64 {
        self.x + self.w
    }
    pub fn bottom(&self) -> f64 {
        self.y + self.h
    }
    pub fn grow(&self, d: f64) -> Rect {
        Rect::new(self.x - d, self.y - d, self.w + 2.0 * d, self.h + 2.0 * d)
    }
    pub fn intersects(&self, o: &Rect) -> bool {
        self.x < o.right() && o.x < self.right() && self.y < o.bottom() && o.y < self.bottom()
    }
    pub fn union(&self, o: &Rect) -> Rect {
        let (x, y) = (self.x.min(o.x), self.y.min(o.y));
        Rect::new(x, y, self.right().max(o.right()) - x, self.bottom().max(o.bottom()) - y)
    }
    pub fn intersection(&self, o: &Rect) -> Option<Rect> {
        let (x, y) = (self.x.max(o.x), self.y.max(o.y));
        let (r, b) = (self.right().min(o.right()), self.bottom().min(o.bottom()));
        (r > x && b > y).then(|| Rect::new(x, y, r - x, b - y))
    }
    pub fn contains(&self, px: f64, py: f64) -> bool {
        px >= self.x && px < self.right() && py >= self.y && py < self.bottom()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FontKind {
    Title,
    Body,
    Small,
    Button,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Colour {
    Ink,
    Sub,
    OnPrimary,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoxKind {
    Card,
    Button,
    Primary,
}

#[derive(Clone, Debug)]
pub enum Shape {
    /// the window's background
    Fill(Rect),
    Box(Rect, BoxKind),
    /// a plain outline, this thick, inside the rectangle
    Frame(Rect, f64, Colour),
    /// `x` is the left edge, or the centre when `centre`; a text wider than `max` is cut with "…"
    Text {
        x: f64,
        y: f64,
        text: String,
        font: FontKind,
        colour: Colour,
        centre: bool,
        max: f64,
        /// how wide it would be in full
        w: f64,
        h: f64,
    },
    Bar(Rect, Colour),
    Dot(f64, f64, f64, Colour),
    Picture(Rect, u8, Colour),
    /// the drawing page's canvas, at this version of it
    Canvas(Rect, u64),
    /// a received doodle
    Doodle(Rect, Arc<Grey>),
}

impl PartialEq for Shape {
    fn eq(&self, o: &Shape) -> bool {
        use Shape::*;
        match (self, o) {
            (Fill(a), Fill(b)) => a == b,
            (Box(a, k), Box(b, l)) => a == b && k == l,
            (Frame(a, t, c), Frame(b, u, d)) => a == b && t == u && c == d,
            (
                Text { x, y, text, font, colour, centre, max, .. },
                Text { x: x2, y: y2, text: t2, font: f2, colour: c2, centre: ce2, max: m2, .. },
            ) => (x, y, text, font, colour, centre, max) == (x2, y2, t2, f2, c2, ce2, m2),
            (Bar(a, c), Bar(b, d)) => a == b && c == d,
            (Dot(a, b, r, c), Dot(d, e, s, f)) => (a, b, r, c) == (d, e, s, f),
            (Picture(a, i, c), Picture(b, j, d)) => a == b && i == j && c == d,
            (Canvas(a, v), Canvas(b, w)) => a == b && v == w,
            (Doodle(a, g), Doodle(b, h)) => a == b && Arc::ptr_eq(g, h),
            _ => false,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub shape: Shape,
    /// everything the item can touch
    pub bounds: Rect,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    Back,
    PagePrev,
    PageNext,
    /// the link to the service, again
    Retry,
    MyName,
    ShowAgain,
    OpenStatus,
    ClearStatus,
    Person(String),
    Withdraw(String),
    OpenDraw,
    OpenAdd,
    OpenDoodle(String),
    Connect(String),
    Accept(String),
    Decline(String),
    /// the grid's place
    Tap(usize),
    TakeBack,
    Missing,
    /// "Me" (true) or "Friend"
    Ring(bool),
    Confirm,
    AddAgain,
    Width(usize),
    Eraser,
    Undo,
    Clear,
    Choose,
    Toggle(String),
    SendNow,
    Prev,
    Next,
    Reply,
    Delete,
    DeleteYes,
    DeleteNo,
    Rename(String),
    Doodles(String, bool),
    Files(String, bool),
    /// pick files for this link
    PickFor(String),
    Folder(String),
    Mark(String),
    SendFiles,
    FileYes(String),
    FileNo(String),
    DrawFor(String),
    OutWithdraw(String),
    Remove,
    RemoveYes,
    RemoveNo,
    Field,
    Save,
    TheirName(String),
}

#[derive(Clone, Debug, Default)]
pub struct Scene {
    pub items: Vec<Item>,
    pub hits: Vec<(Rect, Action)>,
    pub window: Rect,
    /// where the person draws, on the drawing page
    pub canvas: Option<Rect>,
    /// received doodles that are shown and still have to be fetched
    pub wanted: Vec<String>,
    /// the page that shows, of how many
    pub page: (usize, usize),
}

impl Scene {
    pub fn hit(&self, x: f64, y: f64) -> Option<&Action> {
        self.hits.iter().find(|(r, _)| r.contains(x, y)).map(|(_, a)| a)
    }
}

/// What the layout needs from the drawing library.
pub trait Measure {
    fn width(&mut self, font: FontKind, s: &str) -> f64;
    fn line_height(&mut self, font: FontKind) -> f64;
}

/// Greedy wrapping into lines of at most `width`. A word longer than a line is broken at its
/// soft hyphens if it has some, else where it stops fitting.
pub fn wrap(m: &mut dyn Measure, font: FontKind, text: &str, width: f64) -> Vec<String> {
    let bare = |s: &str| s.replace('\u{ad}', "");
    let mut out = Vec::new();
    for para in text.split('\n') {
        let mut line = String::new();
        for word in para.split_whitespace() {
            let joined = if line.is_empty() { bare(word) } else { format!("{line} {}", bare(word)) };
            if m.width(font, &joined) <= width {
                line = joined;
                continue;
            }
            if !line.is_empty() {
                out.push(std::mem::take(&mut line));
            }
            let mut rest = word.to_string();
            while m.width(font, &bare(&rest)) > width {
                let hyphen = rest
                    .match_indices('\u{ad}')
                    .map(|(i, _)| i)
                    .take_while(|&i| m.width(font, &format!("{}-", bare(&rest[..i]))) <= width)
                    .last();
                if let Some(i) = hyphen {
                    out.push(format!("{}-", bare(&rest[..i])));
                    rest = rest[i + '\u{ad}'.len_utf8()..].to_string();
                    continue;
                }
                let plain = bare(&rest);
                let cut = plain
                    .char_indices()
                    .map(|(i, c)| i + c.len_utf8())
                    .take_while(|&e| m.width(font, &plain[..e]) <= width)
                    .last();
                let Some(cut) = cut.filter(|&c| c < plain.len()) else { break };
                out.push(plain[..cut].to_string());
                rest = plain[cut..].to_string();
            }
            line = bare(&rest);
        }
        out.push(line);
    }
    out
}

/// Collects the items and hits of a page or of a part of one.
pub struct Builder<'a> {
    pub m: &'a mut dyn Measure,
    pub items: Vec<Item>,
    pub hits: Vec<(Rect, Action)>,
    pub wanted: Vec<String>,
    /// the least width and height of what takes a tap
    pub tap: f64,
}

impl<'a> Builder<'a> {
    pub fn new(m: &'a mut dyn Measure, tap: f64) -> Builder<'a> {
        Builder { m, items: Vec::new(), hits: Vec::new(), wanted: Vec::new(), tap }
    }

    fn push(&mut self, shape: Shape, bounds: Rect) {
        self.items.push(Item { shape, bounds });
    }

    pub fn fill(&mut self, r: Rect) {
        self.push(Shape::Fill(r), r);
    }
    pub fn boxed(&mut self, r: Rect, k: BoxKind) {
        self.push(Shape::Box(r, k), r.grow(REACH));
    }
    pub fn frame(&mut self, r: Rect, thick: f64, c: Colour) {
        self.push(Shape::Frame(r, thick, c), r.grow(1.0));
    }
    pub fn bar(&mut self, r: Rect, c: Colour) {
        self.push(Shape::Bar(r, c), r.grow(1.0));
    }
    pub fn dot(&mut self, x: f64, y: f64, r: f64, c: Colour) {
        self.push(Shape::Dot(x, y, r, c), Rect::new(x - r, y - r, 2.0 * r, 2.0 * r).grow(1.0));
    }
    pub fn picture(&mut self, r: Rect, i: u8, c: Colour) {
        self.push(Shape::Picture(r, i, c), r.grow(1.0));
    }
    pub fn canvas(&mut self, r: Rect, version: u64) {
        self.push(Shape::Canvas(r, version), r.grow(1.0));
    }
    pub fn doodle(&mut self, r: Rect, g: Arc<Grey>) {
        self.push(Shape::Doodle(r, g), r.grow(1.0));
    }

    pub fn lh(&mut self, f: FontKind) -> f64 {
        self.m.line_height(f)
    }

    /// One line, cut to `max`. Returns its height.
    #[allow(clippy::too_many_arguments)]
    pub fn text(&mut self, x: f64, y: f64, s: &str, font: FontKind, colour: Colour, centre: bool, max: f64) -> f64 {
        let s = s.replace('\u{ad}', "");
        let w = self.m.width(font, &s);
        let h = self.m.line_height(font);
        let shown = w.min(max);
        let left = if centre { x - shown / 2.0 } else { x };
        let shape = Shape::Text { x, y, text: s, font, colour, centre, max, w, h };
        self.push(shape, Rect::new(left, y, shown, h).grow(3.0));
        h
    }

    /// Wrapped text in a column from `x`, `w` wide. Returns its height.
    #[allow(clippy::too_many_arguments)]
    pub fn para(&mut self, x: f64, y: f64, w: f64, s: &str, font: FontKind, colour: Colour, centre: bool) -> f64 {
        let lines = wrap(self.m, font, s, w);
        let step = self.m.line_height(font) * 1.15;
        for (i, l) in lines.iter().enumerate() {
            let x = if centre { x + w / 2.0 } else { x };
            self.text(x, y + i as f64 * step, l, font, colour, centre, w);
        }
        lines.len() as f64 * step
    }

    pub fn hit(&mut self, r: Rect, a: Action) {
        self.hits.push((r, a));
    }

    /// How high a button `w` wide has to be for its label.
    pub fn button_h(&mut self, label: &str, w: f64) -> f64 {
        let n = wrap(self.m, FontKind::Button, label, w - 12.0).len() as f64;
        (n * self.m.line_height(FontKind::Button) + 12.0).max(self.tap)
    }

    /// The width a button likes to have.
    pub fn button_w(&mut self, label: &str) -> f64 {
        (self.m.width(FontKind::Button, &label.replace('\u{ad}', "")) + 32.0).max(self.tap * 1.5)
    }

    /// A button with its label in the middle; without an action it can't be tapped and says so
    /// by its look.
    pub fn button(&mut self, r: Rect, label: &str, primary: bool, a: Option<Action>) {
        let (kind, colour) = match (&a, primary) {
            (None, _) => (BoxKind::Card, Colour::Sub),
            (_, true) => (BoxKind::Primary, Colour::OnPrimary),
            _ => (BoxKind::Button, Colour::Ink),
        };
        self.boxed(r, kind);
        let lines = wrap(self.m, FontKind::Button, label, r.w - 12.0);
        let lh = self.m.line_height(FontKind::Button);
        let y = r.y + (r.h - lines.len() as f64 * lh) / 2.0;
        for (i, l) in lines.iter().enumerate() {
            self.text(r.x + r.w / 2.0, y + i as f64 * lh, l, FontKind::Button, colour, true, r.w - 8.0);
        }
        if let Some(a) = a {
            self.hit(r, a);
        }
    }
}

/// A button to be placed.
pub struct Btn {
    pub label: String,
    pub primary: bool,
    pub action: Option<Action>,
}

impl Btn {
    pub fn new(label: impl Into<String>, action: Action) -> Btn {
        Btn { label: label.into(), primary: false, action: Some(action) }
    }
    pub fn primary(label: impl Into<String>, action: Action) -> Btn {
        Btn { primary: true, ..Btn::new(label, action) }
    }
    pub fn when(mut self, can: bool) -> Btn {
        if !can {
            self.action = None;
        }
        self
    }
}

/// Places buttons side by side in a column `w` wide from `x`, as many in a row as fit, all as
/// wide as each other. Returns the height; `y` None only measures.
pub fn row(b: &mut Builder, x: f64, y: Option<f64>, w: f64, btns: &[Btn]) -> f64 {
    if btns.is_empty() {
        return 0.0;
    }
    let widest = btns.iter().map(|t| b.button_w(&t.label)).fold(0.0, f64::max);
    let per = (((w + GAP) / (widest + GAP)).floor() as usize).clamp(1, btns.len());
    let mut at = 0.0;
    for chunk in btns.chunks(per) {
        let bw = (w - GAP * (chunk.len() - 1) as f64) / chunk.len() as f64;
        let bh = chunk.iter().map(|t| b.button_h(&t.label, bw)).fold(0.0, f64::max);
        if let Some(y) = y {
            for (i, t) in chunk.iter().enumerate() {
                let r = Rect::new(x + i as f64 * (bw + GAP), y + at, bw, bh);
                b.button(r, &t.label, t.primary, t.action.clone());
            }
        }
        at += bh + GAP;
    }
    at - GAP
}

/// A part of a page that is never cut in two: laid out from the top 0 of its column.
pub struct Block {
    h: f64,
    items: Vec<Item>,
    hits: Vec<(Rect, Action)>,
    wanted: Vec<String>,
}

/// The page with a heading, a body of blocks and buttons at the bottom.
pub struct Page<'a> {
    pub m: &'a mut dyn Measure,
    pub tap: f64,
    pub w: f64,
    pub h: f64,
    /// the left edge and the width of the column
    pub x: f64,
    pub cw: f64,
    blocks: Vec<Block>,
}

impl<'a> Page<'a> {
    pub fn new(m: &'a mut dyn Measure, tap: f64, w: f64, h: f64) -> Page<'a> {
        let cw = (w - 2.0 * PAD).min(COLUMN);
        Page { m, tap, w, h, x: ((w - cw) / 2.0).floor(), cw, blocks: Vec::new() }
    }

    /// Adds a block: `f` draws it from y 0 and returns its height.
    pub fn block(&mut self, f: impl FnOnce(&mut Builder, f64, f64) -> f64) {
        let mut b = Builder::new(self.m, self.tap);
        let h = f(&mut b, self.x, self.cw);
        self.blocks.push(Block { h, items: b.items, hits: b.hits, wanted: b.wanted });
    }

    pub fn para(&mut self, s: &str, font: FontKind, colour: Colour) {
        self.block(|b, x, w| b.para(x, 0.0, w, s, font, colour, false));
    }

    pub fn buttons(&mut self, btns: Vec<Btn>) {
        self.block(|b, x, w| row(b, x, Some(0.0), w, &btns));
    }

    /// The heading: a way back at the left, the title, and buttons at the right, the outermost first.
    /// Where several leave the title no room, it goes.
    pub fn header(
        b: &mut Builder,
        x: f64,
        cw: f64,
        back: bool,
        title: &str,
        right: impl IntoIterator<Item = Btn>,
    ) -> f64 {
        let mut left = x;
        let mut end = x + cw;
        let mut h = b.tap;
        if back {
            let label = tr!("Back");
            let w = b.button_w(label);
            b.button(Rect::new(x, PAD, w, h), label, false, Some(Action::Back));
            left += w + GAP;
        }
        let mut n = 0;
        for r in right {
            n += 1;
            let w = b.button_w(&r.label).min(cw * 0.5);
            b.button(Rect::new(end - w, PAD, w, h), &r.label, r.primary, r.action);
            end -= w + GAP;
        }
        if n > 1 && b.m.width(FontKind::Title, title) > end - left {
            return PAD + h + GAP;
        }
        // a title that doesn't fit beside the buttons takes two lines, and is cut after that
        let lh = b.lh(FontKind::Title);
        let mut lines = wrap(b.m, FontKind::Title, title, end - left);
        if lines.len() > 2 {
            let rest = lines.split_off(1).join(" ");
            lines.push(rest);
        }
        h = h.max(lines.len() as f64 * lh);
        for (i, l) in lines.iter().enumerate() {
            let y = PAD + (h - lines.len() as f64 * lh) / 2.0 + i as f64 * lh;
            b.text(left, y, l, FontKind::Title, Colour::Ink, false, end - left);
        }
        PAD + h + GAP
    }

    /// Lays the page out: `page` is the one of the body's pages that shows.
    pub fn finish(
        self,
        back: bool,
        title: &str,
        right: impl IntoIterator<Item = Btn>,
        footer: Vec<Btn>,
        page: usize,
    ) -> Scene {
        let Page { m, tap, w, h, x, cw, blocks } = self;
        let window = Rect::new(0.0, 0.0, w, h);
        let mut b = Builder::new(m, tap);
        b.fill(window);
        let top = Page::header(&mut b, x, cw, back, title, right);
        let fh = row(&mut b, x, None, cw, &footer);
        let bottom = if footer.is_empty() { h - PAD } else { h - PAD - fh - GAP };
        row(&mut b, x, Some(h - PAD - fh), cw, &footer);

        // the blocks go onto pages, whole
        let total: f64 = blocks.iter().map(|k| k.h + GAP).sum();
        let pager = total - GAP > bottom - top;
        let room = bottom - top - if pager { tap + GAP } else { 0.0 };
        let mut pages: Vec<Vec<Block>> = vec![Vec::new()];
        let mut used = 0.0;
        for k in blocks {
            if used + k.h > room && used > 0.0 {
                pages.push(Vec::new());
                used = 0.0;
            }
            used += k.h + GAP;
            pages.last_mut().expect("one page at least").push(k);
        }
        let n = pages.len();
        let page = page.min(n - 1);
        let mut y = top;
        for k in pages.swap_remove(page) {
            b.items.extend(k.items.into_iter().map(|i| shift(i, y)));
            b.hits.extend(k.hits.into_iter().map(|(r, a)| (Rect::new(r.x, r.y + y, r.w, r.h), a)));
            b.wanted.extend(k.wanted);
            y += k.h + GAP;
        }
        if n > 1 {
            let bw = (cw - 2.0 * GAP) / 3.0;
            let py = bottom - tap;
            let prev = (page > 0).then_some(Action::PagePrev);
            b.button(Rect::new(x, py, bw, tap), tr!("Previous"), false, prev);
            let lh = b.lh(FontKind::Small);
            let at = format!("{} / {n}", page + 1);
            b.text(x + cw / 2.0, py + (tap - lh) / 2.0, &at, FontKind::Small, Colour::Sub, true, bw);
            let next = (page + 1 < n).then_some(Action::PageNext);
            b.button(Rect::new(x + cw - bw, py, bw, tap), tr!("More"), false, next);
        }
        Scene { items: b.items, hits: b.hits, window, canvas: None, wanted: b.wanted, page: (page, n) }
    }
}

fn shift(mut i: Item, dy: f64) -> Item {
    match &mut i.shape {
        Shape::Fill(r)
        | Shape::Box(r, _)
        | Shape::Frame(r, ..)
        | Shape::Bar(r, _)
        | Shape::Picture(r, ..)
        | Shape::Canvas(r, _)
        | Shape::Doodle(r, _) => r.y += dy,
        Shape::Text { y, .. } => *y += dy,
        Shape::Dot(_, y, ..) => *y += dy,
    }
    i.bounds.y += dy;
    i
}

/// The rectangles that differ between two scenes, neighbours made one.
pub fn damage(old: &Scene, new: &Scene) -> Vec<Rect> {
    let mut d: Vec<Rect> = new.items.iter().filter(|n| !old.items.contains(n)).map(|n| n.bounds).collect();
    d.extend(old.items.iter().filter(|o| !new.items.contains(o)).map(|o| o.bounds));
    loop {
        let mut merged = false;
        let mut i = 0;
        while i < d.len() {
            let mut j = i + 1;
            while j < d.len() {
                if d[i].grow(1.0).intersects(&d[j]) {
                    d[i] = d[i].union(&d[j]);
                    d.remove(j);
                    merged = true;
                } else {
                    j += 1;
                }
            }
            i += 1;
        }
        if !merged {
            break;
        }
    }
    if d.len() > 16 {
        let u = d[1..].iter().fold(d[0], |a, r| a.union(r));
        return vec![u];
    }
    d
}

/// A measure for tests: every character is 10 wide, a line 20 high.
#[cfg(test)]
pub struct Fixed;

#[cfg(test)]
impl Measure for Fixed {
    fn width(&mut self, _: FontKind, s: &str) -> f64 {
        s.chars().count() as f64 * 10.0
    }
    fn line_height(&mut self, _: FontKind) -> f64 {
        20.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_words_break_at_their_soft_hyphens() {
        let w = |s, n| wrap(&mut Fixed, FontKind::Body, s, n);
        assert_eq!(w("Schrauben\u{ad}schlüssel", 200.0), ["Schraubenschlüssel"]);
        assert_eq!(w("Schrauben\u{ad}schlüssel", 120.0), ["Schrauben-", "schlüssel"]);
        assert_eq!(w("abcdefgh ij", 50.0), ["abcde", "fgh", "ij"]);
        assert_eq!(w("a b\n\nc", 100.0), ["a b", "", "c"]);
    }

    #[test]
    fn a_long_body_is_paged_and_no_block_is_cut() {
        let mut m = Fixed;
        let page = |m: &mut Fixed, n| {
            let mut p = Page::new(m, 48.0, 400.0, 400.0);
            for _ in 0..10 {
                p.buttons(vec![Btn::new("x", Action::Save)]);
            }
            p.finish(true, "t", None, vec![Btn::new("y", Action::Back)], n)
        };
        let s = page(&mut m, 0);
        assert!(s.page.1 > 1 && s.hit(390.0, 5.0).is_none());
        let all: usize =
            (0..s.page.1).map(|n| page(&mut m, n).hits.iter().filter(|h| h.1 == Action::Save).count()).sum();
        assert_eq!(all, 10);
        assert_eq!(page(&mut m, 99).page.0, s.page.1 - 1);
    }
}
