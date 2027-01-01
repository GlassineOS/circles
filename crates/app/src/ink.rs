// SPDX-License-Identifier: GPL-2.0-or-later
//! What an e-ink panel is told about drawing (glassine_ink_v1, protocols/ from GlassineOS/shell):
//! where the pen draws and how, so that the panel shows a stroke before the app has, and what a
//! frame is. On a system without it nothing is said and everything is drawn as ever.

use crate::doodle::{Area, SIDE};
use crate::ui::Rect;
use smithay_client_toolkit::compositor::Region;
use std::time::{Duration, Instant};
use wayland_client::Proxy;

#[allow(non_upper_case_globals, non_camel_case_types, unused, clippy::all, missing_docs)]
mod proto {
    use wayland_client;
    use wayland_client::protocol::*;
    pub mod __interfaces {
        use wayland_client::protocol::__interfaces::*;
        wayland_scanner::generate_interfaces!("protocols/glassine-ink-v1.xml");
    }
    use self::__interfaces::*;
    wayland_scanner::generate_client_code!("protocols/glassine-ink-v1.xml");
}
pub use proto::glassine_ink_manager_v1::GlassineInkManagerV1;
pub use proto::glassine_ink_surface_v1::{Content, GlassineInkSurfaceV1, Kind, Tool};

/// The newest version this app knows.
pub const VERSION: u32 = 5;

/// How long no finger draws before the strokes get their soft edges: between the strokes of a word
/// the panel has nothing else to do.
pub const SETTLE: Duration = Duration::from_millis(400);

/// The pen's line: where it draws (window units), how thick, and whether it takes away.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Brush {
    pub at: (i32, i32, i32, i32),
    pub width: f64,
    pub eraser: bool,
}

impl Brush {
    /// For a doodle shown at `canvas`, with a line of `radius` pixels of the doodle.
    pub fn new(canvas: Rect, radius: f32, eraser: bool) -> Brush {
        let at = (canvas.x.ceil() as i32, canvas.y.ceil() as i32, canvas.w.floor() as i32, canvas.h.floor() as i32);
        Brush { at, width: 2.0 * radius as f64 * canvas.w / SIDE as f64, eraser }
    }
}

/// The window's side of the protocol.
#[derive(Default)]
pub struct Panel {
    surface: Option<GlassineInkSurfaceV1>,
    told: Option<Brush>,
}

impl Panel {
    pub fn new(surface: Option<GlassineInkSurfaceV1>) -> Panel {
        Panel { surface, told: None }
    }

    /// The panel takes hints about frames.
    pub fn listens(&self) -> bool {
        self.surface.as_ref().is_some_and(|s| s.version() >= 4)
    }

    /// Says where and how the pen draws from now on, if that is new; `region` makes an empty one.
    pub fn brush(&mut self, b: Option<Brush>, region: impl FnOnce() -> Option<Region>) {
        let Some(s) = self.surface.as_ref().filter(|_| b != self.told) else { return };
        let Some(r) = region() else { return };
        if let Some(b) = b {
            r.add(b.at.0, b.at.1, b.at.2, b.at.3);
            if s.version() >= 2 {
                let kind = if b.eraser { Kind::Erase } else { Kind::Pen };
                // (the app can't tell the pen's ends apart: both do what the chosen tool does)
                for end in [Tool::Tip, Tool::Eraser] {
                    s.set_brush(end, kind, b.width, b.width, 1.0);
                }
            }
        }
        s.set_areas(Some(r.wl_region()));
        self.told = b;
    }

    /// Says what the next commit is.
    pub fn content(&self, c: Content) {
        let Some(s) = self.surface.as_ref() else { return };
        // (`ui` is newer: without it the panel finds out by itself)
        if s.version() >= if c == Content::Ui { 5 } else { 4 } {
            s.set_content(c);
        }
    }
}

/// A finger's strokes go out in black and white, which the panel shows fastest, and get their soft
/// edges once no finger has drawn for a while.
#[derive(Debug, Default)]
pub struct Rough {
    /// what was shown in black and white alone
    area: Area,
    /// when it gets its greys
    due: Option<Instant>,
}

impl Rough {
    /// `a` was inked by a finger.
    pub fn inked(&mut self, a: Area) {
        self.area = self.area.union(a);
        self.due = None;
    }

    /// The finger left.
    pub fn lifted(&mut self, now: Instant) {
        if self.area.w > 0 {
            self.due = Some(now + SETTLE);
        }
    }

    /// Something is on the screen in black and white alone.
    pub fn waits(&self) -> bool {
        self.area.w > 0
    }

    pub fn due(&self) -> Option<Instant> {
        self.due
    }

    /// What is to be shown in full now.
    pub fn settle(&mut self, now: Instant) -> Option<Area> {
        self.due.filter(|t| *t <= now)?;
        self.due = None;
        Some(std::mem::take(&mut self.area))
    }

    /// The whole doodle is drawn anew, in full.
    pub fn forget(&mut self) {
        *self = Rough::default();
    }
}

/// Black or white for every pixel that `new` changes in `old` (both XRGB rows of one width): what
/// stays as it was keeps its grey.
pub fn harden(old: &[u8], new: &mut [u8]) {
    for (o, n) in old.as_chunks::<4>().0.iter().zip(new.as_chunks_mut::<4>().0) {
        if o[0] != n[0] {
            let v = if n[0] < 128 { 0 } else { 255 };
            *n = [v, v, v, 255];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_line_is_as_thick_as_on_the_canvas() {
        let b = Brush::new(Rect::new(10.5, 20.0, 512.0, 512.0), 7.0, false);
        assert_eq!((b.at, b.width), ((11, 20, 512, 512), 7.0));
    }

    #[test]
    fn greys_come_when_no_finger_has_drawn_for_a_while() {
        let (t, a) = (Instant::now(), Area { x: 1, y: 2, w: 3, h: 4 });
        let mut r = Rough::default();
        r.lifted(t);
        assert!(r.due().is_none(), "nothing was drawn");
        r.inked(a);
        assert!(r.settle(t + SETTLE).is_none(), "the finger is still there");
        r.lifted(t);
        assert!(r.settle(t).is_none());
        // the next stroke of a word puts it off, and both come together
        r.inked(Area { x: 10, y: 2, w: 1, h: 1 });
        assert!(r.settle(t + SETTLE).is_none());
        r.lifted(t + SETTLE);
        assert_eq!(r.settle(t + SETTLE * 2), Some(Area { x: 1, y: 2, w: 10, h: 4 }));
        assert!(r.due().is_none() && r.settle(t + SETTLE * 9).is_none());
    }

    #[test]
    fn only_what_changes_is_made_black_or_white() {
        let px = |v: [u8; 4]| v.map(|v| [v, v, v, 255]).concat();
        let mut new = px([90, 200, 100, 255]);
        harden(&px([255, 255, 100, 255]), &mut new);
        assert_eq!(new, px([0, 255, 100, 255]));
    }
}
