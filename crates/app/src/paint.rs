// SPDX-License-Identifier: GPL-2.0-or-later
//! Drawing a scene with the GlassineOS UI library, in the person's voice. Only what is inside
//! the damaged rectangles is drawn.

use crate::doodle::{Area, Grey};
use crate::pictures;
use crate::ui::{BoxKind, Colour, FontKind, Item, Measure, Rect, Scene, Shape};
use glassine_ui::{Align, BoxStyle, Draw, Font, Layout, Paint, Voice};
use std::collections::HashMap;

/// The voice the person chose in the shell (the same file the other apps read), White if none.
pub fn voice_name() -> String {
    if let Ok(v) = std::env::var("GLASSINE_CIRCLES_VOICE") {
        if !v.is_empty() {
            return v;
        }
    }
    let dir = std::env::var("XDG_CONFIG_HOME")
        .ok()
        .filter(|d| !d.is_empty())
        .or_else(|| std::env::var("HOME").ok().map(|h| format!("{h}/.config")));
    dir.and_then(|d| std::fs::read_to_string(format!("{d}/glassine-shell/theme")).ok())
        .and_then(|t| t.split_whitespace().next().map(str::to_string))
        .unwrap_or_else(|| "white".into())
}

/// Sets the library's text sizes for the display, and says how large a control has to be
/// (window units).
pub fn metrics(v: Voice) -> f64 {
    use glassine_ui as ui;
    // what the session applied to its output; without it, the design pixel's own length
    let mm = ui::output_scale_read(None).first().map(|o| ui::mm_per_px(o.factor, o.density)).unwrap_or(ui::MM_PER_PX);
    ui::metrics_voice(v, mm, ui::text_size_read(None) as f64 / 100.0);
    ui::min_tap().max(48.0)
}

pub fn font(v: Voice, k: FontKind) -> Font {
    match k {
        FontKind::Title => v.n_title_font(),
        FontKind::Body => v.n_body_font(),
        FontKind::Small => {
            let f = v.n_body_font();
            f.with_px(f.px() * 0.85)
        }
        FontKind::Button => v.name_font(),
    }
}

fn colour(v: Voice, c: Colour) -> u32 {
    match c {
        Colour::Ink => v.ink(),
        Colour::Sub => v.sub(),
        Colour::OnPrimary => v.tog_on_fg(),
    }
}

fn box_style(v: Voice, k: BoxKind) -> BoxStyle {
    match k {
        BoxKind::Card => v.card(),
        BoxKind::Button => v.btn(),
        BoxKind::Primary => v.tog_on(),
    }
}

/// Text sizes from the library, for the layout.
pub struct UiMeasure {
    cr: cairo::Context,
    voice: Voice,
    widths: HashMap<(FontKind, String), f64>,
    heights: HashMap<FontKind, f64>,
}

impl UiMeasure {
    pub fn new(voice: Voice) -> Result<UiMeasure, cairo::Error> {
        let cr = cairo::Context::new(&cairo::ImageSurface::create(cairo::Format::Rgb24, 1, 1)?)?;
        Ok(UiMeasure { cr, voice, widths: HashMap::new(), heights: HashMap::new() })
    }
}

impl Measure for UiMeasure {
    fn width(&mut self, k: FontKind, s: &str) -> f64 {
        if let Some(w) = self.widths.get(&(k, s.to_string())) {
            return *w;
        }
        let w = Layout::new(&self.cr, self.voice).text_size(&font(self.voice, k), s).width;
        if self.widths.len() > 4000 {
            self.widths.clear();
        }
        self.widths.insert((k, s.to_string()), w);
        w
    }
    fn line_height(&mut self, k: FontKind) -> f64 {
        let (cr, v) = (&self.cr, self.voice);
        *self.heights.entry(k).or_insert_with(|| Layout::new(cr, v).text_size(&font(v, k), "Ag").height)
    }
}

/// Where a square grey picture shown in `r` lies in device pixels: left, top and side.
pub fn device_square(r: Rect, s: f64) -> (i32, i32, i32) {
    ((r.x * s).round() as i32, (r.y * s).round() as i32, (r.w * s).round() as i32)
}

/// Draws the part `clip` (device pixels) of the grey picture shown in `r`.
fn grey(cr: &cairo::Context, g: &Grey, r: Rect, s: f64, clip: Rect) {
    let (x, y, side) = device_square(r, s);
    let x0 = ((clip.x * s).floor() as i32 - x).clamp(0, side);
    let y0 = ((clip.y * s).floor() as i32 - y).clamp(0, side);
    let x1 = ((clip.right() * s).ceil() as i32 - x).clamp(0, side);
    let y1 = ((clip.bottom() * s).ceil() as i32 - y).clamp(0, side);
    let at = Area { x: x0 as usize, y: y0 as usize, w: (x1 - x0) as usize, h: (y1 - y0) as usize };
    if at.w == 0 || at.h == 0 {
        return;
    }
    let mut data = vec![0u8; at.w * at.h * 4];
    g.resample(side as usize, at, &mut data, at.w * 4);
    let Ok(surf) =
        cairo::ImageSurface::create_for_data(data, cairo::Format::Rgb24, at.w as i32, at.h as i32, at.w as i32 * 4)
    else {
        return;
    };
    let _ = cr.save();
    cr.identity_matrix();
    let _ = cr.set_source_surface(&surf, (x + x0) as f64, (y + y0) as f64);
    cr.rectangle((x + x0) as f64, (y + y0) as f64, at.w as f64, at.h as f64);
    let _ = cr.fill();
    let _ = cr.restore();
}

fn source(cr: &cairo::Context, c: u32) {
    let part = |s: u32| (c >> s & 255) as f64 / 255.0;
    cr.set_source_rgb(part(16), part(8), part(0));
}

struct Draws<'a> {
    cr: &'a cairo::Context,
    v: Voice,
    canvas: &'a Grey,
    s: f64,
}

impl Draws<'_> {
    fn item(&self, p: &Paint, it: &Item, clip: Rect) {
        let (cr, v) = (self.cr, self.v);
        match &it.shape {
            Shape::Fill(r) => p.fill_rect(r.x, r.y, r.w, r.h, v.screen_bg()),
            Shape::Box(r, k) => p.draw_box(r.x, r.y, r.w, r.h, &box_style(v, *k)),
            Shape::Frame(r, t, c) => {
                let _ = cr.save();
                source(cr, colour(v, *c));
                cr.set_line_width(*t);
                cr.rectangle(r.x + t / 2.0, r.y + t / 2.0, r.w - t, r.h - t);
                let _ = cr.stroke();
                let _ = cr.restore();
            }
            Shape::Text { x, y, text, font: f, colour: c, centre, max, w, .. } => {
                let align = if *centre { Align::Centre } else { Align::Left };
                let cut = if *w > *max { *max } else { 0.0 };
                p.text(&font(v, *f), text, *x, *y, align, cut, colour(v, *c));
            }
            Shape::Bar(r, c) => p.fill_rect(r.x, r.y, r.w, r.h, colour(v, *c)),
            Shape::Dot(x, y, r, c) => {
                let _ = cr.save();
                source(cr, colour(v, *c));
                cr.new_path();
                cr.arc(*x, *y, *r, 0.0, std::f64::consts::TAU);
                let _ = cr.fill();
                let _ = cr.restore();
            }
            Shape::Picture(r, i, c) => {
                let _ = cr.save();
                source(cr, colour(v, *c));
                pictures::draw(cr, *i, r.x, r.y, r.w);
                let _ = cr.restore();
            }
            Shape::Canvas(r, _) => grey(cr, self.canvas, *r, self.s, clip),
            Shape::Doodle(r, g) => grey(cr, g, *r, self.s, clip),
        }
    }
}

/// Draws what is inside `damage` (window units) of `scene` onto `cr`, which is at the window's
/// scale `s` already. `canvas` is the drawing page's doodle.
pub fn paint(cr: &cairo::Context, v: Voice, scene: &Scene, damage: &[Rect], canvas: &Grey, s: f64) {
    let p = Paint::new(cr, v);
    let draws = Draws { cr, v, canvas, s };
    for d in damage {
        let Some(d) = d.intersection(&scene.window) else { continue };
        let _ = cr.save();
        cr.rectangle(d.x, d.y, d.w, d.h);
        cr.clip();
        for it in scene.items.iter().filter(|i| i.bounds.intersects(&d)) {
            draws.item(&p, it, d);
        }
        let _ = cr.restore();
    }
}
