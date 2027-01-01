// SPDX-License-Identifier: GPL-2.0-or-later
//! What the person sees and does, without a window: which page is open, what is chosen on it,
//! and what is sent to the service for it (docs/service.md).

use crate::doodle::{self, Area, Canvas, Grey};
use crate::edit::Edit;
use crate::link::{Msg, Out};
use crate::pick::Pick;
use crate::state::{Stage, State};
use crate::ui::Action;
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// After this long with nobody found, "Add someone" says what the reason can be (FR-037).
pub const HINT_AFTER: Duration = Duration::from_secs(20);
/// the longest name, in bytes
const NAME_MAX: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Conn {
    #[default]
    Starting,
    Up,
    Failed,
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub enum Page {
    #[default]
    Home,
    Add,
    Draw,
    /// who gets the drawing
    Choose,
    View(String),
    Person(String),
    /// what was sent and came, and how it went
    Status,
    /// files to send
    Pick,
    /// the name field: our own (None) or ours for a link
    Name(Option<String>),
}

/// What the "Add someone" page keeps for itself.
#[derive(Clone, Debug, Default)]
pub struct AddPage {
    /// the service has shown it open
    pub seen: bool,
    pub taps: Vec<u8>,
    pub ring: Option<bool>,
    /// confirmed here, the other may not have yet
    pub confirmed: bool,
    /// when looking began
    since: Option<Instant>,
    /// nobody for long enough
    pub hint: bool,
}

/// Where ink comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Device {
    /// a mouse, or a pen (the compositor turns a tablet tool into a pointer)
    Pointer,
    Touch(i32),
}

pub struct Model {
    pub conn: Conn,
    pub state: Option<State>,
    pub page: Page,
    /// the body's page, of a page that is too long for the window
    pub body_page: usize,
    back: Page,
    /// where the first page was left
    home_page: usize,
    pub add: AddPage,

    pub canvas: Canvas,
    pub width: usize,
    pub eraser: bool,
    /// the links chosen to get the drawing
    pub chosen: BTreeSet<String>,
    /// the pen or mouse was used on this drawing: a finger on the canvas is a palm
    pen_seen: bool,
    inking: Option<Device>,

    pub name: Edit,
    pub focus: bool,
    pub asking_delete: bool,
    pub asking_remove: bool,
    /// a note on the page, in plain words
    pub notice: Option<String>,

    /// small pictures of received doodles
    pub thumbs: HashMap<String, Arc<Grey>>,
    /// the doodle that is looked at
    pub full: Option<(String, Arc<Grey>)>,
    /// `doodle-get` under way: its number and the doodle
    asked: HashMap<u64, String>,
    n: u64,
    /// the number of a `doodle-send` that isn't answered yet
    pub sending: Option<u64>,
    pub pick: Pick,
    /// the same for `file-send`
    pub sending_files: Option<u64>,
    /// and for `file-accept`
    accepting: Option<u64>,
    pub out: Vec<Out>,
}

impl Default for Model {
    fn default() -> Model {
        Model {
            conn: Conn::default(),
            state: None,
            page: Page::default(),
            body_page: 0,
            back: Page::default(),
            home_page: 0,
            add: AddPage::default(),
            canvas: Canvas::default(),
            // the middle one of the three
            width: 1,
            eraser: false,
            chosen: BTreeSet::new(),
            pen_seen: false,
            inking: None,
            name: Edit::default(),
            focus: false,
            asking_delete: false,
            asking_remove: false,
            notice: None,
            thumbs: HashMap::new(),
            full: None,
            asked: HashMap::new(),
            n: 0,
            sending: None,
            pick: Pick::default(),
            sending_files: None,
            accepting: None,
            out: Vec::new(),
        }
    }
}

impl Model {
    fn command(&mut self, mut v: Value) -> u64 {
        self.n += 1;
        v["n"] = json!(self.n);
        self.out.push(Out::Send(v));
        self.n
    }

    pub fn state(&self) -> Option<&State> {
        self.state.as_ref()
    }

    pub fn go(&mut self, p: Page) {
        if self.page == Page::Add && p != Page::Add && !matches!(p, Page::Name(None)) {
            self.command(json!({"do": "add-close"}));
        }
        if p != self.page {
            if self.page == Page::Home {
                self.home_page = self.body_page;
            }
            self.body_page = if p == Page::Home { self.home_page } else { 0 };
            self.notice = None;
        }
        self.asking_delete = false;
        self.asking_remove = false;
        self.focus = false;
        self.end_ink();
        self.page = p;
    }

    fn open_add(&mut self) {
        self.go(Page::Add);
        self.add = AddPage::default();
        self.command(json!({"do": "add-open"}));
    }

    fn open_name(&mut self, link: Option<String>) {
        let Some(s) = &self.state else { return };
        let text = match &link {
            None => s.name.clone(),
            Some(id) => s.link(id).map(|l| l.shown.clone()).unwrap_or_default(),
        };
        self.name = Edit::new(&text);
        self.back = self.page.clone();
        self.go(Page::Name(link));
        self.focus = true;
    }

    fn open_doodle(&mut self, id: String) {
        let Some(s) = &self.state else { return };
        let Some(seen) = s.doodles.iter().find(|d| d.id == id).map(|d| d.seen) else { return };
        if self.full.as_ref().is_none_or(|f| f.0 != id) {
            self.full = None;
            let n = self.command(json!({"do": "doodle-get", "id": id}));
            self.asked.insert(n, id.clone());
        }
        if !seen {
            self.command(json!({"do": "doodle-seen", "id": id}));
        }
        self.go(Page::View(id));
    }

    /// Fetches the small pictures a page shows.
    pub fn want(&mut self, ids: &[String]) {
        for id in ids {
            if !self.thumbs.contains_key(id) && !self.asked.values().any(|a| a == id) {
                let n = self.command(json!({"do": "doodle-get", "id": id}));
                self.asked.insert(n, id.clone());
            }
        }
    }

    /// The doodle `step` places further in the list than the one shown.
    pub fn neighbour(&self, step: isize) -> Option<&str> {
        let (Page::View(id), Some(s)) = (&self.page, &self.state) else { return None };
        let i = s.doodles.iter().position(|d| d.id == *id)?;
        s.doodles.get(i.checked_add_signed(step)?).map(|d| d.id.as_str())
    }

    fn back(&mut self) {
        match self.page.clone() {
            Page::Choose => self.go(Page::Draw),
            Page::Pick => self.go(Page::Person(self.pick.to.clone())),
            Page::Name(_) => {
                let to = self.back.clone();
                self.go(to);
            }
            _ => self.go(Page::Home),
        }
    }

    fn save_name(&mut self) {
        let text = self.name.text().trim().to_string();
        let Page::Name(link) = self.page.clone() else { return };
        if text.is_empty() {
            return;
        }
        match link {
            None => self.command(json!({"do": "name", "name": text})),
            Some(l) => self.command(json!({"do": "link-name", "link": l, "name": text})),
        };
        self.back();
    }

    pub fn act(&mut self, a: Action) {
        use Action as A;
        if a != A::Field {
            self.notice = None;
        }
        match a {
            A::Back => self.back(),
            A::PagePrev => self.body_page = self.body_page.saturating_sub(1),
            A::PageNext => self.body_page += 1,
            A::Retry => {
                self.conn = Conn::Starting;
                self.out.push(Out::Retry);
            }
            A::MyName => self.open_name(None),
            A::ShowAgain => {
                self.command(json!({"do": "hide", "on": false}));
            }
            A::OpenStatus => self.go(Page::Status),
            A::ClearStatus => {
                let here = |i: &&crate::state::FileIn| i.state == crate::state::InState::Here;
                let ids: Vec<String> =
                    self.state.iter().flat_map(|s| s.files.iter().filter(here)).map(|i| i.id.clone()).collect();
                for id in ids {
                    self.command(json!({"do": "file-forget", "id": id}));
                }
                self.command(json!({"do": "outbox-clear"}));
            }
            A::Person(id) => self.go(Page::Person(id)),
            A::Withdraw(id) => {
                self.command(json!({"do": "link-remove", "link": id}));
            }
            A::OpenDraw => {
                self.chosen.clear();
                self.go(Page::Draw);
            }
            A::DrawFor(id) => {
                self.chosen = BTreeSet::from([id]);
                self.go(Page::Draw);
            }
            A::OpenAdd => self.open_add(),
            A::OpenDoodle(id) => self.open_doodle(id),
            A::Connect(id) => {
                self.command(json!({"do": "add-pick", "id": id}));
            }
            A::Accept(id) => {
                self.command(json!({"do": "add-accept", "id": id}));
            }
            A::Decline(id) => {
                self.command(json!({"do": "add-decline", "id": id}));
            }
            A::Tap(at) => self.tap(at),
            A::TakeBack => {
                if self.add.taps.len() < 7 {
                    self.add.taps.pop();
                }
            }
            A::Missing => {
                self.command(json!({"do": "add-missing"}));
            }
            A::Ring(me) => self.add.ring = Some(me),
            A::Confirm => {
                if let (Some(me), false) = (self.add.ring, self.add.confirmed) {
                    self.add.confirmed = true;
                    self.command(json!({"do": "add-confirm", "ring": if me { "me" } else { "friend" }}));
                }
            }
            A::AddAgain => {
                // "failed" has its way back; a page the service closed is opened again
                if self.state.as_ref().is_some_and(|s| s.add.is_some()) {
                    self.command(json!({"do": "add-again"}));
                } else {
                    self.add = AddPage::default();
                    self.command(json!({"do": "add-open"}));
                }
            }
            A::Width(w) => {
                self.width = w;
                self.eraser = false;
            }
            A::Eraser => self.eraser = true,
            A::Undo => self.canvas.undo(),
            A::Clear => self.canvas.clear(),
            A::Choose => {
                // only those who can still get it stay chosen
                if let Some(s) = &self.state {
                    self.chosen.retain(|id| s.takers().any(|l| l.id == *id));
                }
                if !self.canvas.is_blank() {
                    self.go(Page::Choose);
                }
            }
            A::Toggle(id) => {
                if !self.chosen.remove(&id) {
                    self.chosen.insert(id);
                }
            }
            A::SendNow => self.send(),
            A::Prev | A::Next => {
                let step = if a == A::Prev { -1 } else { 1 };
                if let Some(id) = self.neighbour(step).map(str::to_string) {
                    self.open_doodle(id);
                }
            }
            A::Reply => {
                let from = match (&self.page, &self.state) {
                    (Page::View(id), Some(s)) => s.doodles.iter().find(|d| d.id == *id).map(|d| d.link.clone()),
                    _ => None,
                };
                if let Some(l) = from {
                    self.chosen = BTreeSet::from([l]);
                    self.go(Page::Draw);
                }
            }
            A::Delete => self.asking_delete = true,
            A::DeleteNo => self.asking_delete = false,
            A::DeleteYes => {
                if let Page::View(id) = self.page.clone() {
                    self.command(json!({"do": "doodle-delete", "id": id}));
                    self.thumbs.remove(&id);
                    self.full = None;
                    self.go(Page::Home);
                }
            }
            A::Rename(id) => self.open_name(Some(id)),
            A::Doodles(id, on) => {
                self.command(json!({"do": "link-cap", "link": id, "cap": crate::state::DOODLE_CAP, "on": on}));
            }
            A::Files(id, on) => {
                self.command(json!({"do": "link-cap", "link": id, "cap": crate::state::FILE_CAP, "on": on}));
            }
            A::PickFor(id) => {
                let home = std::env::var_os("HOME").map_or("/".into(), std::path::PathBuf::from);
                let dir = if self.pick.dir.is_dir() { self.pick.dir.clone() } else { home };
                self.pick = Pick { to: id, ..Pick::default() };
                self.pick.open(&dir);
                self.go(Page::Pick);
            }
            A::Folder(path) => {
                self.pick.open(path.as_ref());
                self.body_page = 0;
            }
            A::Mark(path) => self.pick.mark(path),
            A::SendFiles => {
                if self.sending_files.is_none() && !self.pick.chosen.is_empty() && self.conn == Conn::Up {
                    let v = json!({"do": "file-send", "links": [self.pick.to], "paths": self.pick.chosen});
                    self.sending_files = Some(self.command(v));
                }
            }
            A::FileYes(id) => {
                self.accepting = Some(self.command(json!({"do": "file-accept", "id": id})));
            }
            A::FileNo(id) => {
                self.command(json!({"do": "file-decline", "id": id}));
            }
            A::OutWithdraw(id) => {
                self.command(json!({"do": "outbox-withdraw", "id": id}));
            }
            A::Remove => {
                self.asking_remove = true;
                self.body_page = 0;
            }
            A::RemoveNo => self.asking_remove = false,
            A::RemoveYes => {
                if let Page::Person(id) = self.page.clone() {
                    self.command(json!({"do": "link-remove", "link": id}));
                    self.go(Page::Home);
                }
            }
            A::Field => self.focus = true,
            A::Save => self.save_name(),
            A::TheirName(id) => {
                self.command(json!({"do": "link-name", "link": id, "name": null}));
                self.back();
            }
        }
    }

    /// A tap in the grid. The seventh sends them; nothing ever says whether one was right.
    fn tap(&mut self, at: usize) {
        let grid = match self.state.as_ref().and_then(|s| s.add.as_ref()).map(|a| &a.stage) {
            Some(Stage::Tap(g)) => *g,
            _ => return,
        };
        if self.add.taps.len() >= 7 || at >= grid.len() {
            return;
        }
        self.add.taps.push(grid[at]);
        if self.add.taps.len() == 7 {
            let taps = self.add.taps.clone();
            self.command(json!({"do": "add-tap", "taps": taps}));
        }
    }

    fn send(&mut self) {
        if self.sending.is_some() || self.chosen.is_empty() || self.canvas.is_blank() || self.conn != Conn::Up {
            return;
        }
        let links: Vec<&String> = self.chosen.iter().collect();
        let data = doodle::to_base64(&doodle::pack(&self.canvas.image));
        let v = json!({"do": "doodle-send", "links": links, "data": data});
        self.sending = Some(self.command(v));
    }

    /// A line of text typed on the name page.
    pub fn type_name(&mut self, s: &str) {
        for c in s.chars().filter(|c| !c.is_control()) {
            if self.name.text().len() + c.len_utf8() <= NAME_MAX {
                self.name.insert(c.encode_utf8(&mut [0; 4]));
            }
        }
    }

    // ---- ink ----

    /// The pen or a finger went down on the canvas at `p` (in pixels of the doodle).
    pub fn ink_down(&mut self, d: Device, p: (f32, f32)) -> Area {
        if self.page != Page::Draw {
            return Area::default();
        }
        if d == Device::Pointer {
            self.pen_seen = true;
            if matches!(self.inking, Some(Device::Touch(_))) {
                // what the hand left before the pen arrived is not meant
                self.canvas.cancel();
                self.inking = None;
            }
        } else if self.pen_seen {
            return Area::default();
        }
        if self.inking.is_some() {
            return Area::default();
        }
        self.inking = Some(d);
        self.canvas.begin(p, self.width, self.eraser)
    }

    pub fn ink_move(&mut self, d: Device, p: (f32, f32)) -> Area {
        if self.inking != Some(d) {
            return Area::default();
        }
        self.canvas.extend(p)
    }

    pub fn ink_up(&mut self, d: Device) -> Area {
        if self.inking != Some(d) {
            return Area::default();
        }
        self.inking = None;
        self.canvas.end()
    }

    /// The system took the touch: what it drew wasn't meant.
    pub fn ink_cancel(&mut self) {
        if matches!(self.inking, Some(Device::Touch(_))) {
            self.inking = None;
            self.canvas.cancel();
        }
    }

    /// A finger is drawing.
    pub fn finger_inks(&self) -> bool {
        matches!(self.inking, Some(Device::Touch(_)))
    }

    pub fn inking(&self, d: Device) -> bool {
        self.inking == Some(d)
    }

    fn end_ink(&mut self) {
        self.inking = None;
        self.canvas.end();
    }

    // ---- what the service says ----

    pub fn on_msg(&mut self, m: Msg, now: Instant) {
        match m {
            Msg::Up => {
                self.conn = Conn::Up;
                if self.page == Page::Add {
                    self.add = AddPage::default();
                    self.command(json!({"do": "add-open"}));
                }
            }
            Msg::Down => {
                self.conn = Conn::Starting;
                self.asked.clear();
                self.sending = None;
                self.sending_files = None;
            }
            Msg::CantStart => self.conn = Conn::Failed,
            Msg::State(v) => self.on_state(State::parse(&v), now),
            Msg::Ok(n) => {
                if self.sending == Some(n) {
                    self.sending = None;
                    self.canvas.reset();
                    self.pen_seen = false;
                    self.chosen.clear();
                    self.go(Page::Home);
                    self.notice = Some(tr!("Sent.").to_string());
                }
                if self.sending_files == Some(n) {
                    self.sending_files = None;
                    self.pick.chosen.clear();
                    if self.page == Page::Pick {
                        self.back();
                    }
                }
            }
            Msg::Error(n, why) => {
                self.asked.remove(&n);
                let files = self.sending_files == Some(n);
                if files || self.accepting == Some(n) {
                    (self.sending_files, self.accepting) = (self.sending_files.filter(|x| *x != n), None);
                    let text = match why.as_str() {
                        "room" => tr!("There isn't enough room on this device."),
                        "full" => tr!("Too much is waiting already. Withdraw something, then send again."),
                        "no-file" => tr!("One of the files is gone or can't be read. Nothing was sent."),
                        _ if files => tr!("That couldn't be sent."),
                        _ => tr!("That didn't work."),
                    };
                    self.notice = Some(text.to_string());
                }
                if self.sending == Some(n) {
                    self.sending = None;
                    self.notice = Some(if why == "full" {
                        tr!("Too much is waiting already. Withdraw something, then send again.").to_string()
                    } else {
                        tr!("That couldn't be sent. Your drawing is still here.").to_string()
                    });
                }
            }
            Msg::Doodle(n, g) => {
                let Some(id) = self.asked.remove(&n) else { return };
                self.thumbs.insert(id.clone(), doodle::thumb(&g));
                if self.page == Page::View(id.clone()) {
                    self.full = Some((id, g));
                }
            }
        }
    }

    fn on_state(&mut self, s: State, now: Instant) {
        let was = self.state.as_ref().and_then(|s| s.add.as_ref()).map(|a| a.stage.clone());
        let is = s.add.as_ref().map(|a| a.stage.clone());
        self.thumbs.retain(|id, _| s.doodles.iter().any(|d| d.id == *id));
        let gone = match &self.page {
            Page::View(id) => !s.doodles.iter().any(|d| d.id == *id),
            Page::Person(id) | Page::Name(Some(id)) => s.link(id).is_none(),
            Page::Pick => s.link(&self.pick.to).is_none(),
            _ => false,
        };
        self.state = Some(s);
        if gone {
            self.go(Page::Home);
        }
        if self.page != Page::Add {
            return;
        }
        let same = match (&was, &is) {
            (Some(Stage::Tap(a)), Some(Stage::Tap(b))) => a == b,
            (a, b) => a.as_ref().map(std::mem::discriminant) == b.as_ref().map(std::mem::discriminant),
        };
        if !same {
            self.add.taps.clear();
            self.body_page = 0;
        }
        match is {
            None | Some(Stage::Looking { .. }) if self.add.confirmed => {
                // both are done with it: the list says how it stands
                self.go(Page::Home);
            }
            Some(Stage::Looking { secs, .. }) => {
                self.add.seen = true;
                let since = now.checked_sub(Duration::from_secs(secs)).unwrap_or(now);
                self.add.since = Some(self.add.since.map_or(since, |t| t.min(since)));
                self.add.ring = None;
                self.tick(now);
            }
            Some(_) => {
                self.add.seen = true;
                self.add.since = None;
                self.add.hint = false;
            }
            None => {}
        }
    }

    /// When the hint is due, if it still is to come.
    pub fn due(&self) -> Option<Instant> {
        self.add.since.filter(|_| !self.add.hint && self.page == Page::Add).map(|t| t + HINT_AFTER)
    }

    pub fn tick(&mut self, now: Instant) {
        if self.due().is_some_and(|t| now >= t) {
            self.add.hint = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sent(m: &mut Model) -> Vec<Value> {
        std::mem::take(&mut m.out)
            .into_iter()
            .filter_map(|o| match o {
                Out::Send(v) => Some(v),
                Out::Retry => None,
            })
            .collect()
    }

    fn state(m: &mut Model, v: Value) {
        m.on_msg(Msg::State(v), Instant::now());
    }

    const GRID: [u8; 16] = [10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25];

    #[test]
    fn seven_taps_with_take_back() {
        let mut m = Model::default();
        m.on_msg(Msg::Up, Instant::now());
        m.act(Action::OpenAdd);
        state(&mut m, json!({"add": {"stage": "tap", "name": "Lena", "grid": GRID}}));
        sent(&mut m);
        for i in [0, 1, 2, 3, 4, 5] {
            m.act(Action::Tap(i));
        }
        m.act(Action::TakeBack);
        m.act(Action::Tap(15));
        assert!(sent(&mut m).is_empty());
        m.act(Action::Tap(0));
        let out = sent(&mut m);
        assert_eq!((out[0]["do"].as_str(), &out[0]["taps"]), (Some("add-tap"), &json!([10, 11, 12, 13, 14, 25, 10])));
        // the seventh is final
        m.act(Action::TakeBack);
        m.act(Action::Tap(1));
        assert!(m.add.taps.len() == 7 && sent(&mut m).is_empty());
        // another grid starts over
        let mut other = GRID;
        other[0] = 1;
        state(&mut m, json!({"add": {"stage": "tap", "name": "Lena", "grid": other}}));
        assert!(m.add.taps.is_empty());
    }

    #[test]
    fn leaving_the_page_closes_adding_and_confirming_goes_home() {
        let mut m = Model::default();
        m.act(Action::OpenAdd);
        m.act(Action::Back);
        let out = sent(&mut m);
        assert_eq!((out[0]["do"].as_str(), out[1]["do"].as_str()), (Some("add-open"), Some("add-close")));
        m.act(Action::OpenAdd);
        state(&mut m, json!({"add": {"stage": "confirm", "name": "Lena"}}));
        m.act(Action::Confirm);
        assert!(!m.add.confirmed);
        m.act(Action::Ring(false));
        m.act(Action::Confirm);
        assert_eq!(sent(&mut m).last().unwrap()["ring"], "friend");
        state(&mut m, json!({"add": null}));
        assert_eq!(m.page, Page::Home);
    }

    #[test]
    fn the_hint_comes_after_twenty_seconds() {
        let mut m = Model::default();
        let t = Instant::now();
        m.act(Action::OpenAdd);
        m.on_msg(Msg::State(json!({"add": {"stage": "looking", "found": [], "asks": [], "secs": 0}})), t);
        assert!(!m.add.hint && m.due() == Some(t + HINT_AFTER));
        m.tick(t + HINT_AFTER);
        assert!(m.add.hint && m.due().is_none());
    }

    #[test]
    fn a_touch_the_system_took_is_undone_and_the_next_one_draws() {
        let mut m = Model::default();
        m.act(Action::OpenDraw);
        m.ink_down(Device::Touch(1), (10.0, 10.0));
        m.ink_cancel();
        assert!(m.canvas.is_blank() && !m.finger_inks());
        m.ink_down(Device::Touch(2), (20.0, 20.0));
        assert!(!m.canvas.is_blank() && m.finger_inks());
    }

    #[test]
    fn a_pen_makes_a_finger_on_the_canvas_a_palm() {
        let mut m = Model::default();
        m.act(Action::OpenDraw);
        m.ink_down(Device::Touch(1), (10.0, 10.0));
        m.ink_down(Device::Pointer, (500.0, 500.0));
        assert_eq!(m.canvas.image.px[10 * 1024 + 10], 255, "the palm is taken back");
        m.ink_up(Device::Pointer);
        assert_eq!(m.ink_down(Device::Touch(2), (20.0, 20.0)), Area::default());
        assert_eq!(m.canvas.image.px[500 * 1024 + 500], 0);
    }

    #[test]
    fn files_are_picked_and_sent_once() {
        let mut m = Model::default();
        m.on_msg(Msg::Up, Instant::now());
        state(
            &mut m,
            json!({"links": [{"id": "a", "name": "Lena", "active": true, "caps": {"org.glassine.File": true}}]}),
        );
        m.act(Action::Person("a".into()));
        m.act(Action::PickFor("a".into()));
        m.act(Action::SendFiles);
        assert!(sent(&mut m).is_empty());
        m.act(Action::Mark("/x/a".into()));
        m.act(Action::Mark("/x/b".into()));
        m.act(Action::Mark("/x/b".into()));
        m.act(Action::SendFiles);
        m.act(Action::SendFiles);
        let out = sent(&mut m);
        assert_eq!((out.len(), &out[0]["links"], &out[0]["paths"]), (1, &json!(["a"]), &json!(["/x/a"])));
        m.on_msg(Msg::Error(out[0]["n"].as_u64().unwrap(), "room".into()), Instant::now());
        assert!(m.page == Page::Pick && m.notice.is_some() && m.pick.chosen.len() == 1);
        m.act(Action::SendFiles);
        let n = sent(&mut m)[0]["n"].as_u64().unwrap();
        m.on_msg(Msg::Ok(n), Instant::now());
        assert!(m.page == Page::Person("a".into()) && m.pick.chosen.is_empty());
    }

    #[test]
    fn a_drawing_is_sent_once_and_kept_until_it_is_taken() {
        let mut m = Model::default();
        m.on_msg(Msg::Up, Instant::now());
        state(
            &mut m,
            json!({"links": [{"id": "a", "name": "Lena", "active": true, "caps": {"org.glassine.Doodle": true}}]}),
        );
        m.act(Action::OpenDraw);
        m.act(Action::Choose);
        assert_eq!(m.page, Page::Draw, "nothing drawn yet");
        m.ink_down(Device::Pointer, (5.0, 5.0));
        m.ink_up(Device::Pointer);
        m.act(Action::Choose);
        m.act(Action::Toggle("a".into()));
        m.act(Action::SendNow);
        m.act(Action::SendNow);
        let out = sent(&mut m);
        assert_eq!(out.len(), 1);
        assert_eq!(doodle::from_base64(out[0]["data"].as_str().unwrap()).unwrap().len(), doodle::BYTES);
        let n = out[0]["n"].as_u64().unwrap();
        m.on_msg(Msg::Error(n, "full".into()), Instant::now());
        assert!(!m.canvas.is_blank() && m.notice.is_some());
        m.act(Action::SendNow);
        let n = sent(&mut m)[0]["n"].as_u64().unwrap();
        m.on_msg(Msg::Ok(n), Instant::now());
        assert!(m.canvas.is_blank() && m.page == Page::Home);
    }
}
