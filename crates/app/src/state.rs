// SPDX-License-Identifier: GPL-2.0-or-later
//! The whole state as the service tells it (docs/service.md). Keys that aren't known are
//! ignored, missing ones are empty. Names come from other people: they are made plain here.

use serde_json::Value;

pub const DOODLE_CAP: &str = "org.glassine.Doodle";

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
}

/// A name as it is shown: one line, without control characters or characters that turn the
/// direction of the text around, and not endlessly long.
pub fn plain(s: &str) -> String {
    let bad = |c: char| matches!(c, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{ad}' | '\u{feff}');
    let s: String = s.chars().map(|c| if c.is_control() { ' ' } else { c }).filter(|c| !bad(*c)).take(64).collect();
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
                waiting: n(l, "waiting"),
            }
        });
        let doodles = list(v, "doodles").map(|d| Doodle {
            id: s(d, "id"),
            link: s(d, "link"),
            secs: n(d, "secs"),
            seen: b(d, "seen"),
        });
        let outbox = list(v, "outbox").filter(|o| o["cap"] == DOODLE_CAP || o["cap"].is_null()).map(|o| Out {
            id: s(o, "id"),
            link: s(o, "link"),
            secs: n(o, "secs"),
            state: match o["state"].as_str() {
                Some("delivered") => OutState::Delivered,
                Some("refused") => OutState::Refused,
                Some("ended") => OutState::Ended,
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
                       {"id": "ef", "link": "3f", "cap": "org.glassine.File", "secs": 1, "state": "waiting"}]});
        let s = State::parse(&v);
        assert_eq!((s.name.as_str(), s.links[0].doodles, s.links[0].waiting, s.links[0].me), ("Clara", true, 2, false));
        assert_eq!((s.add.unwrap().stage, s.doodles.len(), s.outbox.len()), (Stage::Other, 1, 1));
        assert_eq!(State::parse(&json!({})), State::default());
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
