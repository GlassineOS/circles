// SPDX-License-Identifier: GPL-2.0-or-later
//! Every page laid out with the drawing library's real text sizes, at the window sizes of the
//! devices and at the extremes, in both languages: nothing overlaps, everything is inside the
//! window, what is tapped is large enough, and no word of ours is cut. The pages are also drawn
//! to PNG files for a look (`CIRCLES_PNG_DIR`, else the target's tmp/png).

use cairo::{Context, Format, ImageSurface};
use glassine_circles_app::doodle::Grey;
use glassine_circles_app::link::Msg;
use glassine_circles_app::model::{Device, Model};
use glassine_circles_app::paint::{metrics, paint, UiMeasure};
use glassine_circles_app::pick::Entry;
use glassine_circles_app::screens::{build, Frame};
use glassine_circles_app::ui::{damage, Action, Rect, Scene, Shape};
use glassine_circles_app::{pictures, text};
use glassine_ui::{voice, Voice};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Instant;

/// the library and the language are one for the process: the tests take turns
static LIB: Mutex<()> = Mutex::new(());

const SIZES: [(f64, f64); 7] = [
    (536.0, 724.0),
    (936.0, 702.0),
    (702.0, 936.0),
    (360.0, 640.0),
    (724.0, 536.0),
    (1900.0, 1000.0),
    (1000.0, 1900.0),
];
const LONG: &str = "Maximiliane-Theodora von und zu Hohenschwangau-Wittelsbach";

fn out_dir() -> PathBuf {
    let d = std::env::var("CIRCLES_PNG_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("png"));
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn german() {
    let to = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("locale");
    let i18n = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tools/i18n");
    assert!(std::process::Command::new(i18n).arg("compile").arg(&to).status().unwrap().success());
    std::env::set_var("GLASSINE_LOCALEDIR", to);
    text::set("de");
    assert_eq!(text::language(), "de");
}

fn link(id: &str, name: &str, more: Value) -> Value {
    let mut l = json!({"id": id, "name": name, "shown": name, "ring": "friend", "active": true,
                       "here": false, "new": false, "caps": {"org.glassine.Doodle": true, "org.glassine.File": true}, "waiting": 0});
    for (k, v) in more.as_object().unwrap() {
        l[k] = v.clone();
    }
    l
}

fn full(name: &str) -> Value {
    json!({"v": 1, "me": {"name": "Clara", "hidden": false, "new_keys": false},
    "links": [
        link("a1", name, json!({"here": true, "waiting": 2})),
        link("b2", "Jonas", json!({"ring": "me", "new": true})),
        link("c3", "Mira", json!({"active": false})),
        link("d4", "Anna", json!({"shown": "Oma", "caps": {}})),
    ],
    "add": null,
    "doodles": (0..7).map(|i| json!({"id": format!("d{i}"), "link": "a1", "secs": i * 4000, "seen": i > 1}))
        .collect::<Vec<_>>(),
    "folder": "Downloads",
    "files": [
        {"id": "i1", "link": "a1", "secs": 5, "state": "asks", "name": "Ferienbilder.zip", "size": 120_000_000, "have": 0},
        {"id": "i2", "link": "a1", "secs": 5, "state": "coming", "name": "Roman.epub", "size": 1_000_000, "have": 400_000, "moving": true},
        {"id": "i3", "link": "b2", "secs": 5, "state": "coming", "name": "Notes.pdf", "size": 1_000_000, "have": 0},
        {"id": "i4", "link": "b2", "secs": 5, "state": "here", "name": "Rezept.txt", "size": 800},
    ],
    "outbox": [
        {"id": "o1", "link": "a1", "cap": "org.glassine.Doodle", "secs": 30, "state": "waiting"},
        {"id": "o2", "link": "a1", "cap": "org.glassine.Doodle", "secs": 300, "state": "delivered"},
        {"id": "f1", "link": "a1", "cap": "org.glassine.File", "secs": 60, "state": "asked", "name": "A book.epub", "size": 2_300_000},
        {"id": "f2", "link": "a1", "cap": "org.glassine.File", "secs": 60, "state": "waiting", "name": "Donaudampfschifffahrtsgesellschaftskapitänsmützenabzeichenverordnung.pdf", "size": 90_000_000, "have": 40_000_000},
        {"id": "f3", "link": "a1", "cap": "org.glassine.File", "secs": 60, "state": "refused", "why": "no-room", "name": "Film.mkv", "size": 9_000_000_000u64},
        {"id": "f4", "link": "b2", "cap": "org.glassine.File", "secs": 60, "state": "delivered", "name": "a.txt", "size": 9},
        {"id": "o3", "link": "b2", "cap": "org.glassine.Doodle", "secs": 9000, "state": "ended"},
    ]})
}

fn model(state: Value) -> Model {
    let mut m = Model::default();
    m.on_msg(Msg::Up, Instant::now());
    m.on_msg(Msg::State(state), Instant::now());
    m
}

fn adding(stage: Value) -> Model {
    let mut m = model(full("Lena"));
    m.act(Action::OpenAdd);
    let mut s = full("Lena");
    s["add"] = stage;
    m.on_msg(Msg::State(s), Instant::now());
    m
}

const PICS: [u8; 7] = [34, 35, 14, 25, 41, 61, 34];
const GRID: [u8; 16] = [34, 35, 14, 25, 41, 61, 63, 44, 38, 43, 52, 11, 37, 0, 29, 53];

fn looking(found: bool, secs: u64) -> Value {
    let f = if found { json!([{"id": "f1", "name": "Lena"}, {"id": "f2", "name": LONG}]) } else { json!([]) };
    let a = if found { json!([{"id": "q1", "name": "Jonas"}]) } else { json!([]) };
    json!({"stage": "looking", "name": "Clara", "found": f, "asks": a, "secs": secs})
}

fn drawing() -> Model {
    let mut m = model(full("Lena"));
    m.act(Action::OpenDraw);
    for (w, y) in [(0, 200.0), (1, 450.0), (2, 700.0)] {
        m.act(Action::Width(w));
        m.ink_down(Device::Pointer, (120.0, y));
        for i in 1..40 {
            m.ink_move(Device::Pointer, (120.0 + i as f32 * 20.0, y + (i as f32 / 3.0).sin() * 90.0));
        }
        m.ink_up(Device::Pointer);
    }
    m
}

fn with_doodles(mut m: Model) -> Model {
    let mut g = Grey::white(1024);
    for (i, p) in g.px.iter_mut().enumerate() {
        let (x, y) = ((i % 1024) as f32 - 512.0, (i / 1024) as f32 - 512.0);
        if (x.hypot(y) - 300.0).abs() < 14.0 {
            *p = 0;
        }
    }
    let g = Arc::new(g);
    for id in ["d0", "d1", "d2", "d3"] {
        m.thumbs.insert(id.into(), Arc::new(g.small(256)));
    }
    m.full = Some(("d0".into(), g));
    m
}

/// Every page there is, by name.
fn pages() -> Vec<(&'static str, Model)> {
    let mut l: Vec<(&str, Model)> = Vec::new();
    let empty = json!({"me": {"name": "Clara", "hidden": true, "new_keys": true}, "links": []});
    l.push(("home-first", model(empty)));
    l.push(("home", with_doodles(model(full("Lena")))));
    l.push(("home-long", model(full(LONG))));
    let mut starting = Model::default();
    l.push(("starting", std::mem::take(&mut starting)));
    let mut cant = Model::default();
    cant.on_msg(Msg::CantStart, Instant::now());
    l.push(("cant-start", cant));
    l.push(("add-looking", adding(looking(true, 0))));
    l.push(("add-nobody", adding(looking(false, 25))));
    l.push(("add-asking", adding(json!({"stage": "asking", "name": "Lena"}))));
    l.push(("add-show", adding(json!({"stage": "show", "name": "Lena", "pictures": PICS}))));
    let tap = || json!({"stage": "tap", "name": "Lena", "grid": GRID});
    l.push(("add-tap", adding(tap())));
    for (name, n) in [("add-tap-three", 3), ("add-tap-seven", 7)] {
        let mut m = adding(tap());
        for i in 0..n {
            m.act(Action::Tap(i));
        }
        l.push((name, m));
    }
    let confirm = || json!({"stage": "confirm", "name": "Lena"});
    l.push(("add-confirm", adding(confirm())));
    let mut m = adding(confirm());
    m.act(Action::Ring(true));
    m.act(Action::Confirm);
    l.push(("add-confirmed", m));
    for why in ["pictures", "time", "network", "same"] {
        l.push(("add-failed", adding(json!({"stage": "failed", "why": why}))));
    }
    let mut closed = adding(looking(false, 0));
    closed.on_msg(Msg::State(full("Lena")), Instant::now());
    l.push(("add-closed", closed));
    l.push(("draw", drawing()));
    let mut m = drawing();
    m.act(Action::Choose);
    m.act(Action::Toggle("a1".into()));
    l.push(("choose", m));
    let mut m = with_doodles(model(full("Lena")));
    m.act(Action::OpenDoodle("d0".into()));
    l.push(("view", m));
    let mut m = with_doodles(model(full("Lena")));
    m.act(Action::OpenDoodle("d0".into()));
    m.act(Action::Delete);
    l.push(("view-delete", m));
    let mut m = model(full("Lena"));
    m.act(Action::Person("a1".into()));
    l.push(("person", m));
    for (name, s) in [("status", full("Lena")), ("status-empty", json!({"links": []}))] {
        let mut m = model(s);
        m.act(Action::OpenStatus);
        l.push((name, m));
    }
    for (name, n) in [("pick", 12), ("pick-empty", 0)] {
        let mut m = model(full("Lena"));
        m.act(Action::PickFor("a1".into()));
        m.pick.open("/nowhere/Books".as_ref());
        m.pick.closed = false;
        m.pick.entries = (0..n)
            .map(|i| Entry {
                name: if i == 4 { format!("{}.epub", "Long name ".repeat(12)) } else { format!("Entry {i}") },
                path: i.to_string(),
                size: (i > 1).then_some(i * 1_234_567),
            })
            .collect();
        m.act(Action::Mark("3".into()));
        m.act(Action::Mark("4".into()));
        l.push((name, m));
    }
    let mut m = model(full(LONG));
    m.act(Action::Person("a1".into()));
    m.act(Action::Remove);
    l.push(("person-remove", m));
    let mut m = model(full("Lena"));
    m.act(Action::MyName);
    l.push(("name-mine", m));
    let mut m = model(full("Lena"));
    m.act(Action::Person("d4".into()));
    m.act(Action::Rename("d4".into()));
    l.push(("name-theirs", m));
    l
}

struct Rig {
    v: Voice,
    m: UiMeasure,
    tap: f64,
}

impl Rig {
    fn new(name: &str) -> Rig {
        glassine_ui::init();
        let v = voice(name);
        let tap = metrics(v);
        Rig { v, m: UiMeasure::new(v).unwrap(), tap }
    }

    /// Every page of the body.
    fn scenes(&mut self, md: &mut Model, w: f64, h: f64) -> Vec<Scene> {
        md.body_page = 0;
        let mut out = vec![build(&mut self.m, md, Frame { w, h, tap: self.tap })];
        while md.body_page + 1 < out[0].page.1 {
            md.body_page += 1;
            out.push(build(&mut self.m, md, Frame { w, h, tap: self.tap }));
        }
        md.body_page = 0;
        out
    }

    fn render(&self, s: &Scene, md: &Model, scale: f64) -> ImageSurface {
        let (w, h) = ((s.window.w * scale) as i32, (s.window.h * scale) as i32);
        let img = ImageSurface::create(Format::Rgb24, w, h).unwrap();
        let cr = Context::new(&img).unwrap();
        cr.scale(scale, scale);
        paint(&cr, self.v, s, &[s.window], &md.canvas.image, scale);
        img
    }
}

/// What a text or a picture covers.
fn covers(s: &Shape) -> Option<(Rect, String)> {
    match s {
        Shape::Text { x, y, w, h, centre, text, .. } => {
            let left = if *centre { x - w / 2.0 } else { *x };
            Some((Rect::new(left, *y, *w, *h), format!("\"{text}\"")))
        }
        Shape::Picture(r, i, _) => Some((*r, format!("picture {i}"))),
        Shape::Canvas(r, _) => Some((*r, "canvas".into())),
        Shape::Doodle(r, _) => Some((*r, "doodle".into())),
        _ => None,
    }
}

fn check(s: &Scene, tap: f64, at: &str, names_may_be_cut: bool) {
    let inside =
        |r: &Rect| r.x >= -0.5 && r.y >= -0.5 && r.right() <= s.window.w + 0.5 && r.bottom() <= s.window.h + 0.5;
    for (i, (r, a)) in s.hits.iter().enumerate() {
        assert!(inside(r), "{at}: {a:?} outside the window: {r:?}");
        assert!(r.w >= tap - 0.5 && r.h >= tap - 0.5, "{at}: {a:?} too small for a tap: {r:?}, tap {tap}");
        for (q, b) in &s.hits[i + 1..] {
            assert!(!r.intersects(q), "{at}: {a:?} and {b:?} overlap: {r:?} {q:?}");
        }
    }
    let shown: Vec<(Rect, String)> = s
        .items
        .iter()
        .filter_map(|i| match &i.shape {
            // a text that is cut covers only what it may
            Shape::Text { y, max, w, h, centre, x, text, .. } if w > max => {
                Some((Rect::new(if *centre { x - max / 2.0 } else { *x }, *y, *max, *h), format!("\"{text}\"")))
            }
            other => covers(other),
        })
        .collect();
    for (i, (r, what)) in shown.iter().enumerate() {
        assert!(inside(r), "{at}: {what} outside the window: {r:?}");
        for (q, other) in &shown[i + 1..] {
            // the doodle under the words "one moment" is not drawn together with them
            assert!(!r.grow(-0.5).intersects(&q.grow(-0.5)), "{at}: {what} over {other}: {r:?} {q:?}");
        }
    }
    for it in &s.items {
        if let Shape::Text { text, w, max, .. } = &it.shape {
            assert!(names_may_be_cut || w <= max, "{at}: \"{text}\" is cut");
        }
    }
}

fn all_pages_fit(lang: &str) {
    let mut png = 0;
    for name in ["white", "editorial"] {
        let mut rig = Rig::new(name);
        for (page, mut md) in pages() {
            for (w, h) in SIZES {
                for (n, s) in rig.scenes(&mut md, w, h).iter().enumerate() {
                    let at = format!("{lang} {name} {page} {w}x{h} page {n}");
                    let long = matches!(page, "home-long" | "person-remove") || (page == "add-looking");
                    check(s, rig.tap, &at, long);
                    // drawing only what changed gives what drawing all gives: nothing reaches
                    // beyond its bounds
                    assert!(damage(s, s).is_empty());
                    if (w, h) == (536.0, 724.0) && name == "white" {
                        let img = rig.render(s, &md, 2.0);
                        let file = out_dir().join(format!("{lang}-{page}-{n}.png"));
                        img.write_to_png(&mut std::fs::File::create(file).unwrap()).unwrap();
                        png += 1;
                    }
                }
            }
        }
    }
    assert!(png > 20);
}

#[test]
fn every_page_fits_in_both_languages() {
    let _l = LIB.lock().unwrap_or_else(|e| e.into_inner());
    text::set("en");
    all_pages_fit("en");
    german();
    all_pages_fit("de");
    text::set("en");
}

#[test]
fn the_tap_page_has_its_sixteen_and_the_missing_one_as_large() {
    let _l = LIB.lock().unwrap_or_else(|e| e.into_inner());
    let mut rig = Rig::new("white");
    let mut md = adding(json!({"stage": "tap", "name": "Lena", "grid": GRID}));
    for (w, h) in SIZES {
        let s = &rig.scenes(&mut md, w, h)[0];
        let cells: Vec<Rect> = s.hits.iter().filter(|x| matches!(x.1, Action::Tap(_))).map(|x| x.0).collect();
        assert_eq!(cells.len(), 16);
        let missing = s.hits.iter().find(|x| x.1 == Action::Missing).unwrap().0;
        assert!(missing.w >= cells[0].w && missing.h >= cells[0].h - 0.5, "{w}x{h}: {missing:?} {:?}", cells[0]);
        assert!(s.hits.iter().all(|x| x.1 != Action::TakeBack), "nothing to take back yet");
    }
}

#[test]
fn a_change_damages_only_what_changed() {
    let _l = LIB.lock().unwrap_or_else(|e| e.into_inner());
    let mut rig = Rig::new("white");
    let mut md = adding(json!({"stage": "tap", "name": "Lena", "grid": GRID}));
    let old = rig.scenes(&mut md, 536.0, 724.0).remove(0);
    md.act(Action::Tap(3));
    let new = rig.scenes(&mut md, 536.0, 724.0).remove(0);
    // on whole device pixels, as the window does
    let d: Vec<Rect> = damage(&old, &new)
        .iter()
        .map(|r| {
            let (x, y) = ((r.x * 2.0).floor() / 2.0, (r.y * 2.0).floor() / 2.0);
            Rect::new(x, y, (r.right() * 2.0).ceil() / 2.0 - x, (r.bottom() * 2.0).ceil() / 2.0 - y)
        })
        .collect();
    let area: f64 = d.iter().map(|r| r.w * r.h).sum();
    assert!(area > 0.0 && area < 536.0 * 724.0 / 5.0, "{d:?}");
    // and drawing those alone gives the same picture as drawing all
    let mut img = rig.render(&old, &md, 2.0);
    {
        let cr = Context::new(&img).unwrap();
        cr.scale(2.0, 2.0);
        paint(&cr, rig.v, &new, &d, &md.canvas.image, 2.0);
    }
    let mut whole = rig.render(&new, &md, 2.0);
    img.flush();
    whole.flush();
    assert!(*img.data().unwrap() == *whole.data().unwrap());
}

#[test]
fn a_sheet_of_the_pictures() {
    let _l = LIB.lock().unwrap_or_else(|e| e.into_inner());
    let img = ImageSurface::create(Format::Rgb24, 8 * 130, 8 * 130).unwrap();
    let cr = Context::new(&img).unwrap();
    cr.set_source_rgb(1.0, 1.0, 1.0);
    cr.paint().unwrap();
    for i in 0..pictures::COUNT {
        let (x, y) = ((i % 8) as f64 * 130.0, (i / 8) as f64 * 130.0);
        cr.set_source_rgb(0.0, 0.0, 0.0);
        pictures::draw(&cr, i as u8, x + 20.0, y + 8.0, 90.0);
        cr.move_to(x + 6.0, y + 118.0);
        cr.set_font_size(15.0);
        cr.show_text(&format!("{i} {}", pictures::name(i as u8))).unwrap();
    }
    drop(cr);
    img.write_to_png(&mut std::fs::File::create(out_dir().join("sheet.png")).unwrap()).unwrap();
}
