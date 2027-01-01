// SPDX-License-Identifier: GPL-2.0-or-later
//! The whole state as the service tells it (docs/service.md). Keys that aren't known are
//! ignored, missing ones are empty. Names come from other people: they are made plain here.

use serde_json::Value;

pub const DOODLE_CAP: &str = "org.glassine.Doodle";
pub const FILE_CAP: &str = "org.glassine.File";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    pub name: String,
    pub hidden: bool,
    pub new_keys: bool,
    pub links: Vec<Link>,
    pub add: Option<Add>,
    /// received, newest first
    pub doodles: Vec<Doodle>,
    /// newest first
    pub outbox: Vec<Out>,
    /// asked about, on their way or here
    pub files: Vec<FileIn>,
    /// what the folder is called that files go to
    pub folder: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Link {
    pub id: String,
    /// what the other account calls itself
    pub name: String,
    pub shown: String,
    pub me: bool,
    pub active: bool,
    pub here: bool,
    pub new: bool,
    pub doodles: bool,
    pub files: bool,
    pub waiting: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Why {
    Pictures,
    Time,
    Same,
    #[default]
    Network,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Stage {
    Looking {
        found: Vec<(String, String)>,
        asks: Vec<(String, String)>,
        secs: u64,
    },
    Asking,
    Show([u8; 7]),
    Tap([u8; 16]),
    Confirm,
    Failed(Why),
    /// a stage this version doesn't know
    Other,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Add {
    /// ours while looking, else the other person's
    pub name: String,
    pub stage: Stage,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Doodle {
    pub id: String,
    pub link: String,
    pub secs: u64,
    pub seen: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutState {
    Waiting,
    /// the other person was asked
    Asked,
    Delivered,
    Refused,
    Ended,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Out {
    pub id: String,
    pub link: String,
    pub secs: u64,
    pub state: OutState,
    /// of a file; a doodle has none
    pub file: Option<File>,
    /// why it was refused
    pub why: String,
}

impl Out {
    /// It can still arrive.
    pub fn open(&self) -> bool {
        matches!(self.state, OutState::Waiting | OutState::Asked)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct File {
    pub name: String,
    pub size: u64,
    /// how much of it is over, while it moves
    pub have: Option<u64>,
}

impl File {
    pub fn percent(&self) -> Option<u64> {
        self.have.map(|h| (h.min(self.size) * 100).checked_div(self.size).unwrap_or(0))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InState {
    Asks,
    Coming,
    Here,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FileIn {
    pub id: String,
    pub link: String,
    pub secs: u64,
    pub state: InState,
    pub file: File,
}

/// A name as it is shown: one line, without control characters or characters that turn the
/// direction of the text around, and not endlessly long.
pub fn plain(s: &str) -> String {
    clean(s, 64)
}

/// A file's name as it is shown: a long one loses its middle, so that its ending can be seen.
pub fn file_name(s: &str) -> String {
    middle(s, 60)
}

/// The same with at most so many characters.
pub fn middle(s: &str, most: usize) -> String {
    let s = clean(s, 255);
    let n = s.chars().count();
    if n <= most {
        return s;
    }
    let end = (most / 3).max(1);
    let (a, b): (String, String) =
        (s.chars().take(most.saturating_sub(end + 1)).collect(), s.chars().skip(n - end).collect());
    format!("{}…{}", a.trim_end(), b.trim_start())
}

/// "2.3 MB"
pub fn size(n: u64) -> String {
    let (v, unit) = match n {
        0..=999 => return format!("{n} B"),
        1000..=999_949 => (n as f64 / 1e3, "kB"),
        999_950..=999_949_999 => (n as f64 / 1e6, "MB"),
        _ => (n as f64 / 1e9, "GB"),
    };
    let s = format!("{v:.1} {unit}");
    if crate::text::language() == "de" {
        s.replace('.', ",")
    } else {
        s
    }
}

fn clean(s: &str, most: usize) -> String {
    let bad = |c: char| matches!(c, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{ad}' | '\u{feff}');
    let s: String = s.chars().map(|c| if c.is_control() { ' ' } else { c }).filter(|c| !bad(*c)).take(most).collect();
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn s(v: &Value, k: &str) -> String {
    v[k].as_str().unwrap_or("").to_string()
}
fn b(v: &Value, k: &str) -> bool {
    v[k].as_bool().unwrap_or(false)
}
fn n(v: &Value, k: &str) -> u64 {
    v[k].as_u64().unwrap_or(0)
}
fn list<'a>(v: &'a Value, k: &str) -> impl Iterator<Item = &'a Value> {
    v[k].as_array().into_iter().flatten()
}

fn pictures<const N: usize>(v: &Value) -> Option<[u8; N]> {
    let a = v.as_array()?;
    let l: Vec<u8> = a.iter().filter_map(|x| x.as_u64()).filter(|&x| x < 64).map(|x| x as u8).collect();
    (a.len() == N).then_some(())?;
    l.try_into().ok()
}

fn add(v: &Value) -> Option<Add> {
    let people = |k| list(v, k).map(|p| (s(p, "id"), plain(&s(p, "name")))).collect();
    let stage = match v["stage"].as_str()? {
        "looking" => Stage::Looking { found: people("found"), asks: people("asks"), secs: n(v, "secs") },
        "asking" => Stage::Asking,
        "show" => pictures(&v["pictures"]).map_or(Stage::Other, Stage::Show),
        "tap" => pictures(&v["grid"]).map_or(Stage::Other, Stage::Tap),
        "confirm" => Stage::Confirm,
        "failed" => Stage::Failed(match v["why"].as_str() {
            Some("pictures") => Why::Pictures,
            Some("time") => Why::Time,
            Some("same") => Why::Same,
            _ => Why::Network,
        }),
        _ => Stage::Other,
    };
    Some(Add { name: plain(&s(v, "name")), stage })
}

impl State {
    /// `v` is what stands under the key "state".
    pub fn parse(v: &Value) -> State {
        let me = &v["me"];
        let links = list(v, "links").map(|l| {
            let name = plain(&s(l, "name"));
            let shown = Some(plain(&s(l, "shown"))).filter(|x| !x.is_empty()).unwrap_or_else(|| name.clone());
            Link {
                id: s(l, "id"),
                name,
                shown,
                me: l["ring"] == "me",
                active: b(l, "active"),
                here: b(l, "here"),
                new: b(l, "new"),
                doodles: b(&l["caps"], DOODLE_CAP),
                files: b(&l["caps"], FILE_CAP),
                waiting: n(l, "waiting"),
            }
        });
        let doodles = list(v, "doodles").map(|d| Doodle {
            id: s(d, "id"),
            link: s(d, "link"),
            secs: n(d, "secs"),
            seen: b(d, "seen"),
        });
        let file = |f: &Value| File { name: file_name(&s(f, "name")), size: n(f, "size"), have: f["have"].as_u64() };
        let files = list(v, "files").filter_map(|f| {
            let state = match f["state"].as_str()? {
                "asks" => InState::Asks,
                "coming" => InState::Coming,
                "here" => InState::Here,
                _ => return None,
            };
            let mut file = file(f);
            file.have = file.have.filter(|_| b(f, "moving"));
            Some(FileIn { id: s(f, "id"), link: s(f, "link"), secs: n(f, "secs"), state, file })
        });
        let known = |o: &&Value| o["cap"] == DOODLE_CAP || o["cap"] == FILE_CAP || o["cap"].is_null();
        let outbox = list(v, "outbox").filter(known).map(|o| Out {
            file: (o["cap"] == FILE_CAP).then(|| file(o)),
            why: s(o, "why"),
            id: s(o, "id"),
            link: s(o, "link"),
            secs: n(o, "secs"),
            state: match o["state"].as_str() {
                Some("delivered") => OutState::Delivered,
                Some("refused") => OutState::Refused,
                Some("ended") => OutState::Ended,
                Some("asked") => OutState::Asked,
                _ => OutState::Waiting,
            },
        });
        State {
            name: plain(&s(me, "name")),
            hidden: b(me, "hidden"),
            new_keys: b(me, "new_keys"),
            links: links.collect(),
            add: add(&v["add"]),
            doodles: doodles.collect(),
            outbox: outbox.collect(),
            files: files.collect(),
            folder: plain(&s(v, "folder")),
        }
    }

    pub fn link(&self, id: &str) -> Option<&Link> {
        self.links.iter().find(|l| l.id == id)
    }

    /// The name on screen: two with the same name are told apart by their ids (FR-010).
    pub fn title(&self, id: &str) -> String {
        let Some(l) = self.link(id) else { return tr!("Someone").to_string() };
        if self.links.iter().filter(|o| o.shown == l.shown).count() < 2 {
            return l.shown.clone();
        }
        let tail: String = l.id.chars().take(4).collect();
        format!("{} ({tail})", l.shown)
    }

    /// How much on the status page is worth a look: files that came, and what didn't get there.
    pub fn to_tell(&self) -> usize {
        self.files.iter().filter(|i| i.state == InState::Here).count()
            + self.outbox.iter().filter(|o| matches!(o.state, OutState::Refused | OutState::Ended)).count()
    }

    /// Those a doodle can be sent to.
    pub fn takers(&self) -> impl Iterator<Item = &Link> {
        self.links.iter().filter(|l| l.active && l.doodles)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn unknown_keys_and_stages_are_passed_over() {
        let v = json!({"v": 1, "later": [1], "me": {"name": "Clara", "x": 1},
            "links": [{"id": "3f", "name": "Lena", "shown": "Lena", "ring": "friend", "active": true, "new": false,
                       "caps": {"org.glassine.Doodle": true, "org.example.X": true}, "waiting": 2, "mood": "good"}],
            "add": {"stage": "dance", "name": "Lena"},
            "doodles": [{"id": "ab", "link": "3f", "secs": 40, "seen": false, "z": {}}],
            "outbox": [{"id": "cd", "link": "3f", "cap": "org.glassine.Doodle", "secs": 10, "state": "waiting"},
                       {"id": "ef", "link": "3f", "cap": "org.example.X", "secs": 1, "state": "waiting"}]});
        let s = State::parse(&v);
        assert_eq!((s.name.as_str(), s.links[0].doodles, s.links[0].waiting, s.links[0].me), ("Clara", true, 2, false));
        assert_eq!((s.add.unwrap().stage, s.doodles.len(), s.outbox.len()), (Stage::Other, 1, 1));
        assert_eq!(State::parse(&json!({})), State::default());
    }

    #[test]
    fn files_are_read_and_their_names_made_plain() {
        let f = |id, state, moving| json!({"id": id, "link": "3f", "name": "a\u{202e}b.txt", "size": 200, "have": 50, "state": state, "moving": moving});
        let s = State::parse(
            &json!({"folder": "Downloads", "files": [f("1", "asks", false), f("2", "coming", true), f("3", "later", true)],
            "outbox": [{"id": "x", "cap": FILE_CAP, "state": "asked", "name": "c", "size": 1}]}),
        );
        assert_eq!((s.files.len(), s.files[0].file.name.as_str(), s.files[0].file.percent()), (2, "ab.txt", None));
        assert_eq!((s.files[1].file.percent(), s.outbox[0].state), (Some(25), OutState::Asked));
        let long = file_name(&format!("{}.epub", "x".repeat(200)));
        assert!(long.chars().count() < 62 && long.ends_with(".epub"));
        assert_eq!(size(999_950), "1.0 MB");
    }

    #[test]
    fn the_stages_of_adding_are_read() {
        let stage = |v| add(&v).unwrap().stage;
        assert_eq!(stage(json!({"stage": "show", "pictures": [0,1,2,3,4,5,63]})), Stage::Show([0, 1, 2, 3, 4, 5, 63]));
        assert_eq!(stage(json!({"stage": "show", "pictures": [0,1,2,3,4,5,64]})), Stage::Other);
        assert_eq!(stage(json!({"stage": "tap", "grid": [1,2]})), Stage::Other);
        assert_eq!(stage(json!({"stage": "failed", "why": "time"})), Stage::Failed(Why::Time));
        assert_eq!(
            stage(json!({"stage": "looking", "found": [{"id": "1", "name": "A\u{202e}\nB"}], "asks": [], "secs": 3})),
            Stage::Looking { found: vec![("1".into(), "A B".into())], asks: vec![], secs: 3 }
        );
    }

    #[test]
    fn two_of_the_same_name_are_told_apart() {
        let l = |id| json!({"id": id, "name": "Lena", "active": true});
        let s = State::parse(&json!({"links": [l("aaaa1111"), l("bbbb2222")]}));
        assert_eq!((s.title("aaaa1111"), s.title("bbbb2222")), ("Lena (aaaa)".into(), "Lena (bbbb)".into()));
    }
}
