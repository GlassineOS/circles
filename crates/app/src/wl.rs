// SPDX-License-Identifier: GPL-2.0-or-later
//! The window: Wayland (xdg-shell), touch, pen and pointer, keyboard, the on-screen keyboard
//! (`zwp_text_input_v3`), the surface's fractional scale, and the shared-memory buffers (from
//! GlassineOS/assistant). Only the rectangles that changed are drawn, copied and damaged; ink
//! goes straight into the canvas, without the page being laid out again.

use crate::doodle::{radius, Area, SIDE};
use crate::ink::{self, Brush, Content, GlassineInkManagerV1, GlassineInkSurfaceV1, Panel, Rough};
use crate::link::{Msg, Out};
use crate::model::{Device, Model, Page};
use crate::paint::{device_square, metrics, paint, voice_name, UiMeasure};
use crate::screens::{self, Frame};
use crate::ui::{damage, Action, Rect, Scene};
use glassine_ui::{voice, Voice};
use smithay_client_toolkit::reexports::calloop::{
    channel,
    timer::{TimeoutAction, Timer},
    EventLoop, LoopHandle,
};
use smithay_client_toolkit::reexports::calloop_wayland_source::WaylandSource;
use smithay_client_toolkit::{
    compositor::{CompositorHandler, CompositorState, Region},
    delegate_compositor, delegate_keyboard, delegate_output, delegate_pointer, delegate_registry, delegate_seat,
    delegate_shm, delegate_touch, delegate_xdg_shell, delegate_xdg_window,
    output::{OutputHandler, OutputState},
    registry::{ProvidesRegistryState, RegistryState},
    registry_handlers,
    seat::{
        keyboard::{KeyEvent, KeyboardHandler, Keysym, Modifiers, RawModifiers},
        pointer::{PointerEvent, PointerEventKind, PointerHandler},
        touch::TouchHandler,
        Capability, SeatHandler, SeatState,
    },
    shell::{
        xdg::{
            window::{Window, WindowConfigure, WindowDecorations, WindowHandler},
            XdgShell,
        },
        WaylandSurface,
    },
    shm::{
        slot::{Buffer, SlotPool},
        Shm, ShmHandler,
    },
};
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};
use wayland_client::{
    delegate_noop,
    globals::{registry_queue_init, GlobalList},
    protocol::{wl_keyboard, wl_output, wl_pointer, wl_seat, wl_shm, wl_surface, wl_touch},
    Connection, Dispatch, QueueHandle,
};
use wayland_protocols::wp::{
    fractional_scale::v1::client::{
        wp_fractional_scale_manager_v1::WpFractionalScaleManagerV1, wp_fractional_scale_v1,
        wp_fractional_scale_v1::WpFractionalScaleV1,
    },
    text_input::zv3::client::{
        zwp_text_input_manager_v3::ZwpTextInputManagerV3,
        zwp_text_input_v3::{self, ChangeCause, ContentHint, ContentPurpose, ZwpTextInputV3},
    },
    viewporter::client::{wp_viewport::WpViewport, wp_viewporter::WpViewporter},
};

/// How far a finger moves before a touch is no tap (window units).
const SLOP: f64 = 16.0;
const DEFAULT_SIZE: (u32, u32) = (600, 800);
/// Between leaving the text field and coming back to it, to have the system show its keyboard
/// again.
const KEYBOARD_AGAIN: Duration = Duration::from_millis(250);

#[derive(Clone, Copy, Default)]
struct IRect {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}

impl IRect {
    fn union(self, o: IRect) -> IRect {
        if self.w <= 0 || self.h <= 0 {
            return o;
        }
        let (x, y) = (self.x.min(o.x), self.y.min(o.y));
        IRect { x, y, w: (self.x + self.w).max(o.x + o.w) - x, h: (self.y + self.h).max(o.y + o.h) - y }
    }
}

struct ShmBuf {
    buffer: Buffer,
    /// what the buffer lacks of the canvas (the changes it missed while the other was shown)
    need: IRect,
    fresh: bool,
}

/// A finger or the pen that may become a tap.
struct Press {
    id: Device,
    start: (f64, f64),
}

/// For the live run (tools/live): the places to tap of the page that shows go to the file
/// `GLASSINE_CIRCLES_HITS` names, as "x y action" lines with the middle of each.
fn note_hits(scene: &Scene) {
    let Some(to) = std::env::var_os("GLASSINE_CIRCLES_HITS") else { return };
    let lines: String =
        scene.hits.iter().map(|(r, a)| format!("{:.0} {:.0} {a:?}\n", r.x + r.w / 2.0, r.y + r.h / 2.0)).collect();
    let _ = std::fs::write(to, lines);
}

pub struct App {
    registry_state: RegistryState,
    seat_state: SeatState,
    output_state: OutputState,
    shm: Shm,
    window: Window,
    pool: SlotPool,
    qh: QueueHandle<App>,
    loop_handle: LoopHandle<'static, App>,
    exit: bool,
    configured: bool,

    keyboard: Option<wl_keyboard::WlKeyboard>,
    pointer: Option<wl_pointer::WlPointer>,
    touch: Option<wl_touch::WlTouch>,
    ctrl: bool,
    press: Option<Press>,
    /// where the finger that presses is
    touch_pos: (f64, f64),

    viewport: Option<WpViewport>,
    frac: u32,
    int_scale: i32,
    ti_manager: Option<ZwpTextInputManagerV3>,
    ti: Option<ZwpTextInputV3>,
    ti_in: bool,
    ti_on: bool,
    ti_commit: Option<String>,
    ti_delete: (u32, u32),
    ti_pending: Option<String>,

    voice: Voice,
    tap: f64,
    measure: UiMeasure,
    canvas: Option<cairo::ImageSurface>,
    bufs: Vec<ShmBuf>,
    scene: Scene,
    size: (f64, f64),
    dirty: bool,
    frame_pending: bool,
    /// rectangles of the canvas that the screen hasn't been told of yet
    unshown: Vec<IRect>,
    /// for the live run, which has no touchscreen: the mouse counts as a finger
    as_finger: bool,
    panel: Panel,
    compositor: CompositorState,
    rough: Rough,
    /// pixels of the doodle that were inked and aren't on the screen yet
    inked: Area,
    /// the time the waiting timer is for
    timer: Option<Instant>,

    model: Model,
    link: Sender<Out>,
}

impl App {
    fn scale(&self) -> f64 {
        if self.frac > 0 && self.viewport.is_some() {
            self.frac as f64 / 120.0
        } else {
            self.int_scale.max(1) as f64
        }
    }

    fn redraw(&mut self) {
        self.dirty = true;
    }

    /// What the events of one turn of the loop came to goes out: commands to the service, and
    /// one frame if the compositor is ready for it.
    fn flush(&mut self) {
        if !self.frame_pending {
            if self.dirty {
                self.draw();
            } else if let Some(r) = self.blit_ink() {
                // (a finger's last piece belongs to its stroke, though it has left)
                self.panel.content(if self.rough.waits() { Content::Motion } else { Content::Ui });
                self.present(&[r]);
            } else if let Some(r) = self.rough.settle(Instant::now()).and_then(|a| self.blit(a, false)) {
                self.panel.content(Content::Ui);
                self.present(&[r]);
            }
        }
        if self.ti_on && !self.model.focus {
            self.ti_sync(ChangeCause::Other);
        }
        for o in self.model.out.drain(..) {
            let _ = self.link.send(o);
        }
        let due = [self.model.due(), self.rough.due()].into_iter().flatten().min();
        if due != self.timer {
            self.timer = due;
            if let Some(at) = due {
                let t = Timer::from_deadline(at);
                let _ = self.loop_handle.insert_source(t, |_, _, app: &mut App| {
                    // (for the strokes alone, the page needs no new drawing)
                    let now = Instant::now();
                    if app.model.due().is_some_and(|t| t <= now) {
                        app.model.tick(now);
                        app.redraw();
                    }
                    TimeoutAction::Drop
                });
            }
        }
    }

    fn on_msg(&mut self, m: Msg) {
        self.model.on_msg(m, Instant::now());
        self.redraw();
    }

    fn act(&mut self, a: Action) {
        let field = a == Action::Field;
        let again = field && self.model.focus && self.ti_on && !keyboard_shown();
        self.model.act(a);
        self.redraw();
        if again {
            self.keyboard_again();
        } else {
            self.ti_sync(ChangeCause::Other);
        }
    }

    /// A tap on a field that has the keyboard already: the person may have put the keyboard away.
    fn keyboard_again(&mut self) {
        if let Some(ti) = &self.ti {
            ti.disable();
            ti.commit();
        }
        self.ti_on = false;
        let _ = self.loop_handle.insert_source(Timer::from_duration(KEYBOARD_AGAIN), |_, _, app: &mut App| {
            app.ti_sync(ChangeCause::Other);
            TimeoutAction::Drop
        });
    }

    // ---- the on-screen keyboard ----

    /// Tells the input method about the field the person writes in, or that there is none.
    fn ti_sync(&mut self, cause: ChangeCause) {
        let Some(ti) = self.ti.clone().filter(|_| self.ti_in) else { return };
        if !self.model.focus {
            if self.ti_on {
                ti.disable();
                ti.commit();
                self.ti_on = false;
            }
            return;
        }
        if !self.ti_on {
            ti.enable();
            self.ti_on = true;
        }
        let (text, at) = self.model.name.surrounding();
        ti.set_surrounding_text(text, at, at);
        ti.set_text_change_cause(cause);
        ti.set_content_type(ContentHint::None, ContentPurpose::Name);
        if let Some((r, _)) = self.scene.hits.iter().find(|(_, a)| *a == Action::Field) {
            ti.set_cursor_rectangle(r.x as i32, r.y as i32, r.w as i32, r.h as i32);
        }
        ti.commit();
    }

    fn edited(&mut self, cause: ChangeCause) {
        self.ti_sync(cause);
        self.redraw();
    }

    fn key(&mut self, e: KeyEvent) {
        if e.keysym == Keysym::Escape {
            return self.act(Action::Back);
        }
        if !matches!(self.model.page, Page::Name(_)) {
            return;
        }
        let name = &mut self.model.name;
        match e.keysym {
            Keysym::Return | Keysym::KP_Enter => return self.act(Action::Save),
            Keysym::BackSpace => name.backspace(),
            Keysym::Delete | Keysym::KP_Delete => name.delete(),
            Keysym::Left | Keysym::KP_Left => name.left(),
            Keysym::Right | Keysym::KP_Right => name.right(),
            Keysym::Home | Keysym::KP_Home => name.move_to(0),
            Keysym::End | Keysym::KP_End => name.move_to(usize::MAX),
            _ => {
                let Some(s) = e.utf8.filter(|_| !self.ctrl) else { return };
                self.model.type_name(&s);
            }
        }
        self.model.focus = true;
        self.edited(ChangeCause::Other);
    }

    // ---- touch, pen and mouse ----

    /// Window units to pixels of the doodle, if the point is to be inked there.
    fn on_canvas(&self, x: f64, y: f64) -> Option<(f32, f32)> {
        let c = self.scene.canvas?;
        let k = SIDE as f64 / c.w;
        (self.model.page == Page::Draw).then_some((((x - c.x) * k) as f32, ((y - c.y) * k) as f32))
    }

    /// `a` was inked by `d`.
    fn ink(&mut self, d: Device, a: Area) {
        self.inked = self.inked.union(a);
        if matches!(d, Device::Touch(_)) && a.w > 0 && self.panel.listens() {
            self.rough.inked(a);
        }
    }

    fn down(&mut self, d: Device, x: f64, y: f64) {
        if self.scene.canvas.is_some_and(|c| c.contains(x, y)) {
            if let Some(p) = self.on_canvas(x, y) {
                let version = self.model.canvas.version;
                let a = self.model.ink_down(d, p);
                self.ink(d, a);
                if version != self.model.canvas.version {
                    self.rough.forget();
                    self.redraw(); // a palm was taken back
                }
            }
        } else if self.press.is_none() {
            self.press = Some(Press { id: d, start: (x, y) });
        }
    }

    fn moved(&mut self, d: Device, x: f64, y: f64) {
        if !self.model.inking(d) {
            return;
        }
        if let Some(p) = self.on_canvas(x, y) {
            let a = self.model.ink_move(d, p);
            self.ink(d, a);
        }
    }

    fn up(&mut self, d: Device, x: f64, y: f64) {
        if self.model.inking(d) {
            let a = self.model.ink_up(d);
            self.ink(d, a);
            self.rough.lifted(Instant::now());
            return;
        }
        if self.press.as_ref().is_some_and(|p| p.id == d) {
            let Some(p) = self.press.take() else { return };
            // a finger that wandered off is no tap
            if (x - p.start.0).hypot(y - p.start.1) > SLOP {
                return;
            }
            match self.scene.hit(x, y).cloned() {
                Some(a) => self.act(a),
                None if self.model.focus => {
                    self.model.focus = false;
                    self.edited(ChangeCause::Other);
                }
                None => {}
            }
        }
    }

    // ---- drawing ----

    fn draw(&mut self) {
        if !self.configured {
            return;
        }
        let s = self.scale();
        let (w, h) = self.size;
        let (bw, bh) = ((w * s).round() as i32, (h * s).round() as i32);
        let scene = screens::build(&mut self.measure, &self.model, Frame { w, h, tap: self.tap });
        self.model.body_page = scene.page.0;
        self.model.want(&scene.wanted);

        let resized = self.canvas.as_ref().map(|c| (c.width(), c.height())) != Some((bw, bh));
        let dmg = if resized { vec![scene.window] } else { damage(&self.scene, &scene) };
        if resized {
            self.bufs.clear();
            self.unshown.clear();
            self.canvas = cairo::ImageSurface::create(cairo::Format::Rgb24, bw, bh).ok();
        }
        // device pixels of every rectangle: all the pixels it touches
        let mut dev: Vec<IRect> = dmg
            .iter()
            .filter_map(|r| {
                let (x0, y0) = (((r.x * s).floor() as i32).max(0), ((r.y * s).floor() as i32).max(0));
                let (x1, y1) = (((r.right() * s).ceil() as i32).min(bw), ((r.bottom() * s).ceil() as i32).min(bh));
                (x1 > x0 && y1 > y0).then_some(IRect { x: x0, y: y0, w: x1 - x0, h: y1 - y0 })
            })
            .collect();
        let Some(canvas) = self.canvas.as_mut() else { return };
        if !dev.is_empty() {
            let Ok(cr) = cairo::Context::new(&*canvas) else { return };
            cr.scale(s, s);
            let dw: Vec<Rect> =
                dev.iter().map(|r| Rect::new(r.x as f64 / s, r.y as f64 / s, r.w as f64 / s, r.h as f64 / s)).collect();
            paint(&cr, self.voice, &scene, &dw, &self.model.canvas.image, s);
        }
        canvas.flush();
        note_hits(&scene);
        self.scene = scene;
        self.tell_brush();
        self.dirty = false;
        dev.extend(self.blit_ink());
        self.present(&dev);
    }

    /// Where the pen draws, and how: for the panel, which shows the stroke first.
    fn tell_brush(&mut self) {
        let m = &self.model;
        let b = self.scene.canvas.filter(|_| m.page == Page::Draw);
        let b = b.map(|c| Brush::new(c, radius(m.width, m.eraser), m.eraser));
        let compositor = &self.compositor;
        self.panel.brush(b, || Region::new(compositor).ok());
    }

    /// Only what was inked: from the doodle's pixels into the window's. Returns the rectangle.
    fn blit_ink(&mut self) -> Option<IRect> {
        let a = std::mem::take(&mut self.inked);
        self.blit(a, self.rough.waits())
    }

    /// The part `a` of the doodle, `hard`: what changes there becomes black or white.
    fn blit(&mut self, a: Area, hard: bool) -> Option<IRect> {
        let s = self.scale();
        let (c, canvas) = (self.scene.canvas?, self.canvas.as_mut()?);
        if a.w == 0 {
            return None;
        }
        let (x, y, side) = device_square(c, s);
        let k = side as f64 / SIDE as f64;
        let lo = |v: usize| (((v as f64 - 1.0) * k).floor() as i32).clamp(0, side);
        let hi = |v: usize| (((v + 1) as f64 * k).ceil() as i32).clamp(0, side);
        let (x0, y0, x1, y1) = (lo(a.x), lo(a.y), hi(a.x + a.w), hi(a.y + a.h));
        if x1 <= x0 || y1 <= y0 || x + x1 > canvas.width() || y + y1 > canvas.height() {
            return None;
        }
        let stride = canvas.stride() as usize;
        {
            let mut data = canvas.data().ok()?;
            let at = Area { x: x0 as usize, y: y0 as usize, w: (x1 - x0) as usize, h: (y1 - y0) as usize };
            let from = (y + y0) as usize * stride + (x + x0) as usize * 4;
            let image = &self.model.canvas.image;
            if hard {
                let row = at.w * 4;
                let mut new = vec![0; row * at.h];
                image.resample(side as usize, at, &mut new, row);
                for (new, old) in new.chunks_mut(row).zip(data[from..].chunks_mut(stride)) {
                    ink::harden(&old[..row], new);
                    old[..row].copy_from_slice(new);
                }
            } else {
                image.resample(side as usize, at, &mut data[from..], stride);
            }
        }
        Some(IRect { x: x + x0, y: y + y0, w: x1 - x0, h: y1 - y0 })
    }

    /// Copies the changed rectangles into a free buffer and commits them.
    fn present(&mut self, dev: &[IRect]) {
        let (Some(bw), Some(bh)) = (self.canvas.as_ref().map(|c| c.width()), self.canvas.as_ref().map(|c| c.height()))
        else {
            return;
        };
        self.unshown.extend_from_slice(dev);
        if self.unshown.is_empty() {
            return; // nothing on the screen changed: nothing is committed
        }
        let bound = dev.iter().fold(IRect::default(), |a, b| a.union(*b));
        for b in self.bufs.iter_mut() {
            b.need = b.need.union(bound);
        }
        let Some(bi) = self.free_buffer(bw, bh) else {
            self.dirty = true; // both are on screen: when one is given back
            return;
        };
        let s = self.scale();
        let (w, h) = self.size;
        let Some(canvas) = self.canvas.as_mut() else { return };
        let b = &mut self.bufs[bi];
        if b.fresh {
            b.need = IRect { x: 0, y: 0, w: bw, h: bh };
        }
        let stride = bw as usize * 4;
        {
            let Ok(data) = canvas.data() else { return };
            if let Some(px) = b.buffer.canvas(&mut self.pool) {
                for y in b.need.y..b.need.y + b.need.h {
                    let o = y as usize * stride + b.need.x as usize * 4;
                    let n = b.need.w as usize * 4;
                    px[o..o + n].copy_from_slice(&data[o..o + n]);
                }
            }
        }
        b.need = IRect::default();
        let surface = self.window.wl_surface().clone();
        if let Some(vp) = &self.viewport {
            surface.set_buffer_scale(1);
            vp.set_destination(w.round() as i32, h.round() as i32);
        } else {
            surface.set_buffer_scale(s as i32);
        }
        // (damage is what differs from the frame shown before, whichever buffer carries it: a
        // new buffer is no reason to have the whole screen redrawn)
        b.fresh = false;
        for r in &self.unshown {
            surface.damage_buffer(r.x, r.y, r.w, r.h);
        }
        let _ = b.buffer.attach_to(&surface);
        surface.frame(&self.qh, surface.clone());
        self.frame_pending = true;
        self.window.commit();
        self.unshown.clear();
    }

    /// A buffer the compositor is not holding.
    fn free_buffer(&mut self, bw: i32, bh: i32) -> Option<usize> {
        for i in 0..self.bufs.len() {
            if self.bufs[i].buffer.canvas(&mut self.pool).is_some() {
                return Some(i);
            }
        }
        if self.bufs.len() < 2 {
            let (buffer, _) = self.pool.create_buffer(bw, bh, bw * 4, wl_shm::Format::Xrgb8888).ok()?;
            self.bufs.push(ShmBuf { buffer, need: IRect::default(), fresh: true });
            return Some(self.bufs.len() - 1);
        }
        None
    }
}

// ---- Wayland handlers ----

impl CompositorHandler for App {
    fn scale_factor_changed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, f: i32) {
        if f != self.int_scale {
            self.int_scale = f;
            self.canvas = None;
            self.redraw();
        }
    }
    fn transform_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: wl_output::Transform,
    ) {
    }
    fn frame(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: u32) {
        self.frame_pending = false;
    }
    fn surface_enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: &wl_output::WlOutput,
    ) {
    }
    fn surface_leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: &wl_output::WlOutput,
    ) {
    }
}

impl OutputHandler for App {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.output_state
    }
    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
}

impl WindowHandler for App {
    fn request_close(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &Window) {
        self.exit = true;
    }
    fn configure(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &Window, c: WindowConfigure, _: u32) {
        let w = c.new_size.0.map(|v| v.get()).unwrap_or(DEFAULT_SIZE.0);
        let h = c.new_size.1.map(|v| v.get()).unwrap_or(DEFAULT_SIZE.1);
        self.size = (w as f64, h as f64);
        self.configured = true;
        self.redraw();
    }
}

impl SeatHandler for App {
    fn seat_state(&mut self) -> &mut SeatState {
        &mut self.seat_state
    }
    /// Only for a seat that appears later: `run` takes the one that is there at the start.
    fn new_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, seat: wl_seat::WlSeat) {
        self.text_input(&seat);
    }
    fn new_capability(&mut self, _: &Connection, qh: &QueueHandle<Self>, seat: wl_seat::WlSeat, cap: Capability) {
        match cap {
            Capability::Keyboard if self.keyboard.is_none() => {
                self.keyboard = self
                    .seat_state
                    .get_keyboard_with_repeat(
                        qh,
                        &seat,
                        None,
                        self.loop_handle.clone(),
                        Box::new(|app: &mut App, _, e: KeyEvent| app.key(e)),
                    )
                    .ok();
            }
            Capability::Pointer if self.pointer.is_none() => self.pointer = self.seat_state.get_pointer(qh, &seat).ok(),
            Capability::Touch if self.touch.is_none() => self.touch = self.seat_state.get_touch(qh, &seat).ok(),
            _ => {}
        }
    }
    fn remove_capability(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat, cap: Capability) {
        match cap {
            Capability::Keyboard => drop(self.keyboard.take().map(|k| k.release())),
            Capability::Pointer => drop(self.pointer.take().map(|p| p.release())),
            Capability::Touch => drop(self.touch.take().map(|t| t.release())),
            _ => {}
        }
    }
    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}
}

impl App {
    fn text_input(&mut self, seat: &wl_seat::WlSeat) {
        if let (None, Some(m)) = (&self.ti, &self.ti_manager) {
            self.ti = Some(m.get_text_input(seat, &self.qh, ()));
        }
    }
}

impl KeyboardHandler for App {
    fn enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: &wl_surface::WlSurface,
        _: u32,
        _: &[u32],
        _: &[Keysym],
    ) {
    }
    fn leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: &wl_surface::WlSurface,
        _: u32,
    ) {
    }
    fn press_key(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_keyboard::WlKeyboard, _: u32, e: KeyEvent) {
        self.key(e);
    }
    fn repeat_key(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_keyboard::WlKeyboard, _: u32, e: KeyEvent) {
        self.key(e);
    }
    fn release_key(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_keyboard::WlKeyboard, _: u32, _: KeyEvent) {
    }
    fn update_modifiers(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        m: Modifiers,
        _: RawModifiers,
        _: u32,
    ) {
        self.ctrl = m.ctrl;
    }
}

impl TouchHandler for App {
    fn down(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_touch::WlTouch,
        _: u32,
        _: u32,
        _: wl_surface::WlSurface,
        id: i32,
        p: (f64, f64),
    ) {
        if self.press.is_none() {
            self.touch_pos = p;
        }
        self.down(Device::Touch(id), p.0, p.1);
    }
    fn up(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_touch::WlTouch, _: u32, _: u32, id: i32) {
        let p = self.touch_pos;
        self.up(Device::Touch(id), p.0, p.1);
    }
    fn motion(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_touch::WlTouch, _: u32, id: i32, p: (f64, f64)) {
        if self.press.as_ref().is_some_and(|x| x.id == Device::Touch(id)) {
            self.touch_pos = p;
        }
        self.moved(Device::Touch(id), p.0, p.1);
    }
    fn shape(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_touch::WlTouch, _: i32, _: f64, _: f64) {}
    fn orientation(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_touch::WlTouch, _: i32, _: f64) {}
    fn cancel(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_touch::WlTouch) {
        // the compositor took the touch: what it drew wasn't meant
        self.press = None;
        self.model.ink_cancel();
        self.rough.forget();
        self.redraw();
    }
}

impl PointerHandler for App {
    fn pointer_frame(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_pointer::WlPointer,
        events: &[PointerEvent],
    ) {
        for e in events {
            if &e.surface != self.window.wl_surface() {
                continue;
            }
            let (x, y) = e.position;
            let d = if self.as_finger { Device::Touch(0) } else { Device::Pointer };
            match e.kind {
                PointerEventKind::Press { button: 0x110, .. } => self.down(d, x, y),
                PointerEventKind::Motion { .. } => self.moved(d, x, y),
                PointerEventKind::Release { button: 0x110, .. } => self.up(d, x, y),
                _ => {}
            }
        }
    }
}

impl ShmHandler for App {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
}

impl ProvidesRegistryState for App {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry_state
    }
    registry_handlers![OutputState, SeatState];
}

impl Dispatch<WpFractionalScaleV1, ()> for App {
    fn event(
        app: &mut Self,
        _: &WpFractionalScaleV1,
        e: wp_fractional_scale_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wp_fractional_scale_v1::Event::PreferredScale { scale } = e {
            if scale != app.frac {
                app.frac = scale;
                app.canvas = None;
                app.redraw();
            }
        }
    }
}

impl Dispatch<ZwpTextInputV3, ()> for App {
    fn event(
        app: &mut Self,
        _: &ZwpTextInputV3,
        e: zwp_text_input_v3::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use zwp_text_input_v3::Event::*;
        match e {
            Enter { .. } => {
                app.ti_in = true;
                app.ti_on = false;
                app.ti_sync(ChangeCause::Other);
            }
            Leave { .. } => {
                app.ti_in = false;
                app.ti_on = false;
            }
            CommitString { text } => app.ti_commit = text,
            PreeditString { text, .. } => app.ti_pending = text,
            DeleteSurroundingText { before_length, after_length } => app.ti_delete = (before_length, after_length),
            Done { .. } => {
                // the protocol's order: the pending text goes, then delete, insert, pending text
                let (before, after) = std::mem::take(&mut app.ti_delete);
                let (commit, pending) = (app.ti_commit.take(), app.ti_pending.take().unwrap_or_default());
                let had = app.model.name.has_pending();
                app.model.name.set_pending("");
                if !app.model.focus {
                    return; // on its way when the person left the field
                }
                if before > 0 || after > 0 {
                    app.model.name.delete_around(before as usize, after as usize);
                }
                if let Some(t) = &commit {
                    app.model.type_name(t);
                }
                if commit.is_some() || before > 0 || after > 0 {
                    app.edited(ChangeCause::InputMethod);
                }
                if had || !pending.is_empty() {
                    app.model.name.set_pending(&pending);
                    app.redraw();
                }
            }
            _ => {}
        }
    }
}

delegate_noop!(App: WpFractionalScaleManagerV1);
delegate_noop!(App: GlassineInkManagerV1);
delegate_noop!(App: GlassineInkSurfaceV1);
delegate_noop!(App: WpViewporter);
delegate_noop!(App: WpViewport);
delegate_noop!(App: ZwpTextInputManagerV3);

delegate_compositor!(App);
delegate_output!(App);
delegate_shm!(App);
delegate_seat!(App);
delegate_keyboard!(App);
delegate_pointer!(App);
delegate_touch!(App);
delegate_xdg_shell!(App);
delegate_xdg_window!(App);
delegate_registry!(App);

/// The system's on-screen keyboard is up (GlassineOS's keyboard helper leaves this mark). On
/// another system there is no mark, and asking for the keyboard again does no harm.
fn keyboard_shown() -> bool {
    std::env::var_os("XDG_RUNTIME_DIR").is_some_and(|d| std::path::Path::new(&d).join("glassine-osk.shown").exists())
}

fn bind<I, D>(globals: &GlobalList, qh: &QueueHandle<D>) -> Option<I>
where
    I: wayland_client::Proxy + 'static,
    D: Dispatch<I, ()> + 'static,
{
    globals.bind::<I, D, ()>(qh, 1..=1, ()).ok()
}

pub fn run(link: Sender<Out>, rx: channel::Channel<Msg>) -> Result<(), String> {
    let conn = Connection::connect_to_env().map_err(|e| format!("no Wayland display: {e}"))?;
    let (globals, queue) = registry_queue_init(&conn).map_err(|e| e.to_string())?;
    let qh = queue.handle();
    let mut event_loop: EventLoop<App> = EventLoop::try_new().map_err(|e| e.to_string())?;
    let handle = event_loop.handle();
    WaylandSource::new(conn.clone(), queue).insert(handle.clone()).map_err(|e| e.to_string())?;
    handle
        .insert_source(rx, |ev, _, app: &mut App| {
            if let channel::Event::Msg(m) = ev {
                app.on_msg(m)
            }
        })
        .map_err(|e| e.to_string())?;

    let compositor = CompositorState::bind(&globals, &qh).map_err(|e| format!("no wl_compositor: {e}"))?;
    let xdg = XdgShell::bind(&globals, &qh).map_err(|e| format!("no xdg-shell: {e}"))?;
    let shm = Shm::bind(&globals, &qh).map_err(|e| format!("no wl_shm: {e}"))?;
    let surface = compositor.create_surface(&qh);
    let viewporter: Option<WpViewporter> = bind(&globals, &qh);
    let viewport = viewporter.map(|v| v.get_viewport(&surface, &qh, ()));
    if viewport.is_some() {
        if let Some(m) = bind::<WpFractionalScaleManagerV1, App>(&globals, &qh) {
            m.get_fractional_scale(&surface, &qh, ());
        }
    }
    let panel = globals.bind::<GlassineInkManagerV1, App, ()>(&qh, 1..=ink::VERSION, ()).ok();
    let panel = Panel::new(panel.map(|m| m.get_ink_surface(&surface, &qh, ())));
    let window = xdg.create_window(surface, WindowDecorations::RequestServer, &qh);
    window.set_title(tr!("Circles"));
    window.set_app_id("org.glassine.Circles");
    window.set_min_size(Some((360, 480)));
    window.commit();

    glassine_ui::init();
    let v = voice(&voice_name());
    let pool = SlotPool::new(1 << 20, &shm).map_err(|e| e.to_string())?;
    let mut app = App {
        registry_state: RegistryState::new(&globals),
        seat_state: SeatState::new(&globals, &qh),
        output_state: OutputState::new(&globals, &qh),
        shm,
        window,
        pool,
        qh: qh.clone(),
        loop_handle: event_loop.handle(),
        exit: false,
        configured: false,
        keyboard: None,
        pointer: None,
        touch: None,
        ctrl: false,
        press: None,
        touch_pos: (0.0, 0.0),
        viewport,
        frac: 0,
        int_scale: 1,
        ti_manager: bind(&globals, &qh),
        ti: None,
        ti_in: false,
        ti_on: false,
        ti_commit: None,
        ti_delete: (0, 0),
        ti_pending: None,
        voice: v,
        tap: metrics(v),
        measure: UiMeasure::new(v).map_err(|e| e.to_string())?,
        canvas: None,
        bufs: Vec::new(),
        scene: Scene::default(),
        size: (DEFAULT_SIZE.0 as f64, DEFAULT_SIZE.1 as f64),
        dirty: false,
        frame_pending: false,
        unshown: Vec::new(),
        as_finger: std::env::var_os("GLASSINE_CIRCLES_FINGER").is_some(),
        panel,
        compositor,
        rough: Rough::default(),
        inked: Area::default(),
        timer: None,
        model: Model::default(),
        link,
    };
    // the toolkit announces only seats that appear later, not the one that is there already
    if let Some(seat) = app.seat_state.seats().next() {
        app.text_input(&seat);
    }
    while !app.exit {
        event_loop.dispatch(None, &mut app).map_err(|e| e.to_string())?;
        app.flush();
    }
    Ok(())
}
