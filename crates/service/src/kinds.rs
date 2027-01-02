// SPDX-License-Identifier: GPL-2.0-or-later
//! What can be proposed: the `propose` of the tools that installed packages declare
//! (GlassineOS/assistant, docs/tools.md), and the calls to their programs.

use circles_core::proposals::{plain, Field, Fields, Filled, Kind, What, MOST};
use circles_core::store::Cap;
use circles_core::{err, Res};
use serde_json::{json, Map, Value};
use std::io::{Read, Write};
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};
use std::sync::mpsc::channel;
use std::time::{Duration, Instant};

/// Only what was installed with the system counts (spec 003, FR-201).
const DECLARATIONS: &str = "/usr/share/glassine/tools";
const DECLARATION: u64 = 256 << 10;
/// A conversation has room for 64 capabilities.
const MOST_KINDS: usize = 40;
const TIME: Duration = Duration::from_secs(15);
const ANSWER: u64 = 64 << 10;
const PLAN: usize = 32 << 10;

/// One thing that can be proposed.
#[derive(Clone)]
pub struct Offer {
    pub id: String,
    version: u64,
    kind: Kind,
    tool: String,
    command: Vec<String>,
    /// for the app: the words, in this person's language, and the fields
    pub shown: Value,
}

impl Offer {
    pub fn cap(&self) -> Cap {
        Cap {
            id: self.id.clone(),
            major: self.version,
            least: 1,
            most: MOST,
            days: 30,
            keep: 0,
            on: false,
            file: false,
            ask: false,
            kind: Some(self.kind.clone()),
        }
    }
}

/// The languages to look for, the closest first.
fn languages() -> Vec<String> {
    let v = ["LC_ALL", "LC_MESSAGES", "LANG"].iter().filter_map(|k| std::env::var(k).ok()).find(|v| !v.is_empty());
    let v = v.unwrap_or_default();
    let full = v.split(['.', '@']).next().unwrap_or_default().to_string();
    let short = full.split('_').next().unwrap_or_default().to_string();
    vec![full, short]
}

/// A short text for the person, translated if there is one.
fn words(v: &Value, key: &str, lang: &[String]) -> Res<String> {
    let t = lang.iter().find_map(|l| v[format!("{key}[{l}]")].as_str()).or(v[key].as_str());
    let t = t.ok_or_else(|| format!("no {key}"))?;
    if t.trim().is_empty() || t.chars().count() > 80 || !plain(t) {
        return Err(format!("bad {key}"));
    }
    Ok(t.into())
}

fn is_name(s: &str) -> bool {
    s.len() <= 48
        && s.starts_with(|c: char| c.is_ascii_lowercase())
        && s.bytes().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
}
fn is_id(s: &str) -> bool {
    s.len() <= 128
        && s.contains('.')
        && s.split('.').all(|p| !p.is_empty() && p.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-'))
}

fn field(v: &Value, lang: &[String]) -> Res<(Field, Value)> {
    let name = v["name"].as_str().filter(|n| is_name(n)).ok_or("bad name of a field")?;
    let title = words(v, "title", lang)?;
    let required = v["required"].as_bool().unwrap_or(false);
    let t = v["type"].as_str().ok_or("no type")?;
    let mut shown = json!({"name": name, "type": t, "title": title, "required": required});
    let what = match t {
        "text" => {
            let max = v["max"].as_u64().filter(|m| (1..=1000).contains(m)).ok_or("bad max")?;
            shown["max"] = max.into();
            What::Text { max: max as u32 }
        }
        "day" => What::Day,
        "moment" => What::Moment,
        "day-or-moment" => What::DayOrMoment,
        "number" => {
            let n = |k: &str, or: i64| if v[k].is_null() { Ok(or) } else { v[k].as_i64().ok_or(format!("bad {k}")) };
            let (min, max) = (n("min", -(1 << 53))?, n("max", 1 << 53)?);
            if min > max {
                return Err("bad min".into());
            }
            (shown["min"], shown["max"]) = (min.into(), max.into());
            What::Number { min, max }
        }
        "yes-no" => What::YesNo,
        "choice" => {
            let c = v["choices"].as_array().filter(|c| (2..=20).contains(&c.len())).ok_or("bad choices")?;
            let (mut values, mut all) = (vec![], vec![]);
            for x in c {
                let value =
                    x["value"].as_str().filter(|s| !s.is_empty() && s.len() <= 48 && plain(s)).ok_or("bad value")?;
                if values.iter().any(|v| v == value) {
                    return Err("a value twice".into());
                }
                all.push(json!({"value": value, "title": words(x, "title", lang)?}));
                values.push(value.to_string());
            }
            shown["choices"] = all.into();
            What::Choice(values)
        }
        _ => return Err("no such type".into()),
    };
    Ok((Field { name: name.into(), what, required }, shown))
}

fn offer(all: &Value, tool: &Value, lang: &[String]) -> Res<Offer> {
    let p = &tool["propose"];
    if tool["changes"] != json!(true) {
        return Err("it changes nothing".into());
    }
    let id = p["kind"].as_str().filter(|k| is_id(k)).ok_or("bad kind")?;
    let version = p["version"].as_u64().filter(|v| (1..1 << 32).contains(v)).ok_or("bad version")?;
    let days = if p["days"].is_null() { 14 } else { p["days"].as_u64().ok_or("bad days")? };
    if !(1..=30).contains(&days) {
        return Err("bad days".into());
    }
    let (mut fields, mut shown) = (vec![], vec![]);
    for f in p["fields"].as_array().filter(|f| (1..=16).contains(&f.len())).ok_or("bad fields")? {
        let (f, s) = field(f, lang)?;
        if fields.iter().any(|x: &Field| x.name == f.name) {
            return Err("a field twice".into());
        }
        fields.push(f);
        shown.push(s);
    }
    let command: Option<Vec<String>> =
        all["command"].as_array().and_then(|c| c.iter().map(|x| Some(x.as_str()?.to_string())).collect());
    let command = command.filter(|c| c.first().is_some_and(|c| c.starts_with('/'))).ok_or("bad command")?;
    let tool = tool["name"].as_str().filter(|n| is_name(n)).ok_or("bad name of a tool")?;
    let shown = json!({"id": id, "app": words(all, "name", lang)?, "name": words(p, "name", lang)?,
        "title": words(p, "title", lang)?, "fields": shown});
    Ok(Offer { id: id.into(), version, kind: Kind { fields, days: days as u32 }, tool: tool.into(), command, shown })
}

/// Those of one declaration. What is wrong is left out, and the log says why.
fn read(name: &str, text: &[u8], lang: &[String], into: &mut Vec<Offer>) {
    let Ok(v) = serde_json::from_slice::<Value>(text) else { return };
    if v["version"] != json!(1) || v["id"].as_str() != Some(name) {
        return;
    }
    for t in v["tools"].as_array().into_iter().flatten().filter(|t| !t["propose"].is_null()) {
        match offer(&v, t, lang) {
            Ok(o) if into.len() < MOST_KINDS && !into.iter().any(|x| x.id == o.id) => into.push(o),
            Ok(o) => eprintln!("{name}: {} is there already, or there are too many", o.id),
            Err(e) => eprintln!("{name}: propose: {e}"),
        }
    }
}

/// What is installed now. Another one counts from the next start.
pub fn installed() -> Vec<Offer> {
    let mut files: Vec<_> = std::fs::read_dir(DECLARATIONS).into_iter().flatten().flatten().map(|e| e.path()).collect();
    files.sort();
    let (lang, mut v) = (languages(), vec![]);
    for p in files.iter().filter(|p| p.extension().is_some_and(|e| e == "json")) {
        let mut b = vec![];
        let r = std::fs::File::open(p).and_then(|f| f.take(DECLARATION + 1).read_to_end(&mut b));
        let Some(name) = p.file_stem().and_then(|n| n.to_str()) else { continue };
        if r.is_ok() && b.len() as u64 <= DECLARATION {
            read(name, &b, &lang, &mut v);
        }
    }
    v
}

// ---- fields, for the app and the programs ----

pub fn to_json(f: &Fields) -> Value {
    let one = |v: &Filled| match v {
        Filled::Text(s) => json!(s),
        Filled::Number(n) => json!(n),
        Filled::YesNo(b) => json!(b),
    };
    Value::Object(f.iter().map(|(k, v)| (k.clone(), one(v))).collect::<Map<_, _>>())
}

pub fn from_json(v: &Value) -> Res<Fields> {
    let one = |v: &Value| match v {
        Value::String(s) => Some(Filled::Text(s.clone())),
        Value::Number(n) => n.as_i64().map(Filled::Number),
        Value::Bool(b) => Some(Filled::YesNo(*b)),
        _ => None,
    };
    let m = v.as_object().ok_or("no fields")?;
    m.iter().map(|(k, v)| Ok((k.clone(), one(v).ok_or("bad fields")?))).collect()
}

// ---- the program ----

/// What would happen, in the app's words, and the plan that Circles keeps without looking into it.
pub struct Planned {
    pub summary: String,
    pub plan: String,
}

pub enum Did {
    Done,
    /// The app is sure that nothing was done: `stale` or `failed`, and its words.
    Not(&'static str, String),
    /// It isn't known.
    Unknown,
}

/// Text of the app for the person, as one line.
fn line(v: &Value) -> String {
    let t: String = v.as_str().unwrap_or_default().chars().map(|c| if c.is_whitespace() { ' ' } else { c }).collect();
    t.chars().filter(|c| plain(c.encode_utf8(&mut [0; 4]))).take(2000).collect::<String>().trim().into()
}

/// Calls the program once. An error: it gave no proper answer, or not in time.
fn call(command: &[String], request: &Value, time: Duration) -> Res<Value> {
    let end = Instant::now() + time;
    let mut c = Command::new(&command[0]);
    c.args(&command[1..]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).process_group(0);
    let mut c = c.current_dir("/").spawn().map_err(err)?;
    let (stdin, stdout) = (c.stdin.take(), c.stdout.take());
    let request = request.to_string();
    std::thread::spawn(move || stdin.map(|mut s| s.write_all(request.as_bytes())));
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let mut b = vec![];
        let r = stdout.map(|s| s.take(ANSWER + 1).read_to_end(&mut b));
        let _ = tx.send(r.is_some_and(|r| r.is_ok()).then_some(b));
    });
    let out = rx.recv_timeout(time).ok().flatten().filter(|b| b.len() as u64 <= ANSWER);
    let mut status = None;
    while out.is_some() && status.is_none() && Instant::now() < end {
        status = c.try_wait().map_err(err)?;
        if status.is_none() {
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    if status.is_none() {
        // SAFETY: no memory is involved. It isn't waited for yet, so the group is still its own.
        unsafe { libc::kill(-(c.id() as i32), libc::SIGKILL) };
        let _ = c.wait();
        return Err("no answer in time".into());
    }
    if !status.is_some_and(|s| s.success()) {
        return Err("it failed".into());
    }
    let v: Value = serde_json::from_slice(&out.unwrap_or_default()).map_err(|_| "not an answer")?;
    if v["ok"].is_boolean() {
        Ok(v)
    } else {
        Err("not an answer".into())
    }
}

impl Offer {
    /// What would happen? Changes nothing. An error is the app's own words, or empty.
    pub fn plan(&self, fields: &Fields, own: bool) -> Result<Planned, String> {
        let from = if own { "own-device" } else { "person" };
        let r = json!({"version": 1, "op": "plan", "tool": self.tool, "from": from, "fields": to_json(fields)});
        let v = call(&self.command, &r, TIME).map_err(|e| {
            eprintln!("{}: plan: {e}", self.id);
            String::new()
        })?;
        let (summary, plan) = (line(&v["summary"]), v["plan"].to_string());
        if v["ok"] != json!(true) {
            return Err(line(&v["error"]));
        }
        // what is shown has to be all of it
        let whole = v["summary"].as_str().is_some_and(|s| s.chars().count() <= 2000);
        if summary.is_empty() || !whole || !v["plan"].is_object() || plan.len() > PLAN {
            eprintln!("{}: plan: not an answer", self.id);
            return Err(String::new());
        }
        Ok(Planned { summary, plan })
    }

    /// Does what the plan says. Comes again with the same mark until there is an answer.
    pub fn act(&self, plan: &str, mark: &[u8; 16]) -> Did {
        let Ok(plan) = serde_json::from_str::<Value>(plan) else { return Did::Not("stale", String::new()) };
        let r = json!({"version": 1, "op": "do", "tool": self.tool, "plan": plan, "mark": circles_core::hex(mark)});
        match call(&self.command, &r, TIME) {
            Ok(v) if v["ok"] == json!(true) => Did::Done,
            Ok(v) => Did::Not(if v["stale"] == json!(true) { "stale" } else { "failed" }, line(&v["error"])),
            Err(e) => {
                eprintln!("{}: do: {e}", self.id);
                Did::Unknown
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn declaration() -> Value {
        json!({"version": 1, "id": "org.example.App", "name": "App", "name[de]": "Programm", "command": ["/bin/x"], "tools": [
            {"name": "look", "changes": false},
            {"name": "add", "changes": true, "propose": {"kind": "org.example.App.Thing", "version": 2, "name": "Things",
             "name[de]": "Dinge", "title": "Propose a thing", "days": 3, "fields": [
                {"name": "title", "type": "text", "title": "What", "title[de]": "Was", "max": 200, "required": true},
                {"name": "start", "type": "day-or-moment", "title": "Start"},
                {"name": "n", "type": "number", "title": "How many", "min": -1},
                {"name": "c", "type": "choice", "title": "Which", "choices": [{"value": "a", "title": "A"}, {"value": "b", "title": "B"}]}]}}]})
    }
    fn offers(v: &Value, lang: &str) -> Vec<Offer> {
        let mut o = vec![];
        read("org.example.App", v.to_string().as_bytes(), &[lang.into()], &mut o);
        o
    }

    #[test]
    fn a_declaration_is_read() {
        let o = offers(&declaration(), "de");
        assert_eq!(o.len(), 1);
        let c = o[0].cap();
        assert_eq!((c.id.as_str(), c.major, c.on), ("org.example.App.Thing", 2, false));
        assert_eq!(c.kind.unwrap().days, 3);
        let s = &o[0].shown;
        assert_eq!(
            (&s["app"], &s["name"], &s["title"]),
            (&json!("Programm"), &json!("Dinge"), &json!("Propose a thing"))
        );
        assert_eq!(
            s["fields"][0],
            json!({"name": "title", "type": "text", "title": "Was", "required": true, "max": 200})
        );
        assert_eq!(offers(&declaration(), "fr")[0].shown["name"], "Things");
    }

    #[test]
    fn a_wrong_one_is_left_out() {
        let p = "/tools/1/propose";
        for (at, v) in [
            ("/version", json!(2)),
            ("/id", json!("org.example.Other")),
            ("/command", json!(["x"])),
            ("/tools/1/changes", json!(false)),
            (&format!("{p}/kind"), json!("thing")),
            (&format!("{p}/version"), json!(0)),
            (&format!("{p}/days"), json!(31)),
            (&format!("{p}/title"), json!("a\nb")),
            (&format!("{p}/fields"), json!([])),
            (&format!("{p}/fields/0/max"), json!(1001)),
            (&format!("{p}/fields/0/type"), json!("file")),
            (&format!("{p}/fields/1/name"), json!("title")),
            (&format!("{p}/fields/2/min"), json!("x")),
            (&format!("{p}/fields/3/choices"), json!([{"value": "a", "title": "A"}])),
        ] {
            let mut d = declaration();
            *d.pointer_mut(at).unwrap() = v;
            assert!(offers(&d, "de").is_empty(), "{at}");
        }
    }

    #[test]
    fn a_program_that_misbehaves_is_no_answer() {
        let sh = |s: &str| {
            let c = ["/bin/sh", "-c", s].map(String::from);
            call(&c, &json!({"op": "x", "long": "y".repeat(60_000)}), Duration::from_millis(700))
        };
        assert_eq!(sh(r#"cat >/dev/null; echo '{"ok": true}'"#).unwrap(), json!({"ok": true}));
        assert!(sh(r#"echo '{"ok": false, "error": "no"}'"#).is_ok(), "it needn't read all");
        for s in [
            r#"echo '{"ok": true}'; exit 1"#,
            "true",
            "echo hello",
            "echo '{}'",
            "sleep 9",
            "sleep 9 & sleep 9",
            r#"echo '{"ok": true}'; exec >&-; sleep 9"#,
            "yes",
        ] {
            let t = Instant::now();
            assert!(sh(s).is_err(), "{s}");
            assert!(t.elapsed() < Duration::from_secs(3), "{s}");
        }
        assert!(call(&["/no/such".into()], &json!({}), TIME).is_err());
    }
}
