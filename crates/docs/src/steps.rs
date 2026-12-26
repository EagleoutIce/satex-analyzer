//! The frames of a film read off `satex trace`, so any document can be stepped
//! through without a hand-written film: `{{steps: FILE}}` for the whole run,
//! `{{inside: FILE LINE:COL}}` for what one command runs in the kernel and the
//! packages (film.rs, `inner`).
use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;
use std::fs;
use std::sync::{Arc, Mutex, OnceLock};

use satex::queries::debug::Fields;
use serde_json::Value;

/// The most steps of a run and inside one command.
const MOST: usize = 48;
const INSIDE: usize = 10;
/// The names last given a meaning, as many as the store shows.
const NAMES: usize = 7;

/// A trace record with only the fields a film reads. A run with
/// `--include-internal` prints some 400 MB of JSON, and kept whole, four at once
/// took the site build past its memory.
#[derive(serde::Deserialize, serde::Serialize)]
struct Record {
    #[serde(default, skip_serializing_if = "Value::is_null")]
    index: Value,
    #[serde(default, skip_serializing_if = "Value::is_null")]
    depth: Value,
    #[serde(default, skip_serializing_if = "Value::is_null")]
    step: Value,
    #[serde(default, skip_serializing_if = "Value::is_null")]
    name: Value,
    #[serde(default, skip_serializing_if = "Value::is_null")]
    arguments: Value,
    #[serde(default, skip_serializing_if = "Value::is_null")]
    file: Value,
    #[serde(default, skip_serializing_if = "Value::is_null")]
    path: Value,
    #[serde(default, skip_serializing_if = "Value::is_null")]
    line: Value,
    #[serde(default, skip_serializing_if = "Value::is_null")]
    col: Value,
    #[serde(default, skip_serializing_if = "Value::is_null")]
    inserts: Value,
    #[serde(default, skip_serializing_if = "Value::is_null")]
    detail: Value,
    #[serde(default, skip_serializing_if = "Value::is_null")]
    state: Value,
}

/// A run's trace, once per file and kind, as [`Record`]s.
fn trace(file: &str, what: &str) -> Result<Arc<Vec<Value>>, String> {
    static SEEN: OnceLock<Mutex<HashMap<String, Arc<Vec<Value>>>>> = OnceLock::new();
    // a clock of its own: a picture that shows `\\time` was out of date a minute later
    let set = "--set limits.seconds=60 --set clock=2026-01-01T12:00:00";
    let command = format!("satex trace {what} --format json {set} -f {file}");
    if let Some(all) = SEEN.get_or_init(Mutex::default).lock().expect("traces").get(&command) {
        return Ok(all.clone());
    }
    // one at a time: with the internal steps a run and its text take gigabytes
    static ALONE: Mutex<()> = Mutex::new(());
    let _alone = what.contains("internal").then(|| ALONE.lock().expect("traces"));
    let records: Vec<Record> =
        serde_json::from_str(&super::run_satex(&command)?).map_err(|e| format!("satex trace {file}: {e}"))?;
    let all = Arc::new(records.into_iter().map(|r| serde_json::to_value(r).expect("a record")).collect::<Vec<_>>());
    SEEN.get_or_init(Mutex::default).lock().expect("traces").insert(command, all.clone());
    Ok(all)
}

fn num(r: &Value, key: &str) -> usize {
    r.num(key) as usize
}

/// On one line of a film: a digit after `#` would read as an escape of Mermaid's.
fn flat(text: &str) -> String {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    text.replace('#', "#35;") // not prose
}

/// A meaning as `\meaning` words it, without the words all macros have. A meaning
/// known as one of several is told as such.
fn meaning(text: &str) -> (String, bool) {
    if text.contains("unknown") || text.contains("one of:") {
        return ("one of several texts".into(), true);
    }
    let body = text.strip_prefix("macro:").map(|m| m.strip_prefix("->").unwrap_or(m));
    (flat(body.unwrap_or(text)), false)
}

/// The call as written: the name and the arguments it took.
fn call(r: &Value) -> String {
    let mut out = r.text("name").to_string();
    for a in r["arguments"].as_array().into_iter().flatten().filter_map(Value::as_str) {
        let _ = write!(out, "{{{a}}}");
    }
    flat(&out)
}

/// What the command is, where it stands in the kernel or a package, and what it does.
fn inner(steps: &[&Value], at: &str) -> String {
    let mut out = String::new();
    for r in steps {
        let (stage, why) = match r.text("step") {
            "expand" => (3, "A macro like any other: its body takes its place."),
            "open-file" => (9, "The file is run from its first line on."),
            _ => (4, "Changes the state."),
        };
        let _ = writeln!(out, "inner {at} {stage}\nwhy {stage} {why}\nstep {}", num(r, "index")); // not prose
        let _ = writeln!(out, "from {}:{}\nin {}", r.text("file"), num(r, "line"), call(r)); // not prose
        let to = match r.text("step") {
            "expand" => flat(r.text("inserts")),
            "define" => meaning(r.text("detail")).0,
            _ => flat(r.text("detail")),
        };
        if !to.is_empty() {
            let _ = writeln!(out, "to {to}");
        }
    }
    out
}

/// The steps the command at step `from` runs in its own body, up to step `to`:
/// one level down, without the glue (`\expandafter`, `\fi`) that changes nothing.
fn inside(all: &[Value], from: usize, to: usize) -> Vec<&Value> {
    let start = all.partition_point(|r| num(r, "index") <= from);
    let depth = start.checked_sub(1).map_or(0, |i| num(&all[i], "depth"));
    let run = all[start..].iter().take_while(|r| num(r, "index") < to);
    let told = |r: &&Value| matches!(r.text("step"), "expand" | "define" | "branch" | "assign" | "open-file");
    run.filter(|r| num(r, "depth") == depth + 1).filter(told).take(INSIDE).collect()
}

/// `{{inside: FILE LINE:COL}}`.
pub fn inside_of(spec: &str) -> Result<String, String> {
    let (file, at) = spec.split_once(' ').ok_or("inside: FILE LINE:COL")?;
    let all = trace(file, "--include-internal")?;
    let own = |r: &&Value| r.text("path") == file || r.text("file") == file;
    let here = |r: &&Value| own(r) && format!("{}:{}", num(r, "line"), num(r, "col")) == at;
    let first = all.iter().find(|r| here(r) && r.text("step") == "expand").ok_or("inside: no call there")?;
    let from = num(first, "index");
    let next = all.iter().filter(own).map(|r| num(r, "index")).find(|&i| i > from + INSIDE).unwrap_or(usize::MAX);
    let cols = format!("{at}-{}", num(first, "col") + first.text("name").chars().count() - 1);
    let found = inside(&all, from, next);
    if found.is_empty() { Err(format!("inside: nothing runs inside {at}")) } else { Ok(inner(&found, &cols)) }
}

/// `{{steps: FILE}}`: the whole film.
pub fn film(file: &str) -> Result<String, String> {
    let source = fs::read_to_string(file).map_err(|e| format!("{file}: {e}"))?;
    let lines: Vec<&str> = source.lines().collect();
    let all = trace(file, "--include-internal")?;
    let own: Vec<Value> = trace(file, "--state")?
        .iter()
        .filter(|r| r.text("path") == file && num(r, "line") > 0 && r.text("step") != "close-file")
        .cloned()
        .collect();
    // the records of one command: it is read, it decides, it defines
    let same = |a: &Value, b: &Value| {
        let place = |r: &Value| (num(r, "line"), num(r, "col"));
        let near = num(b, "index") <= num(a, "index") + 2 || b.text("step") == "open-file";
        place(a) == place(b) && b.text("step") != "execute" && near
    };
    let steps: Vec<&[Value]> = own.chunk_by(same).collect();
    let mut out = format!(
        "source {file}\nalt The run of this document step by step: the input, what it becomes, and the state after it.\n\n"
    );
    // the tokens of each line, which every step shows under its input
    out += &super::stdout_of(&format!("satex query tokens -f {file}"))?;
    out.push('\n');
    let mut state: BTreeMap<(char, String), (String, bool)> = BTreeMap::new();
    let mut latest: Vec<String> = Vec::new();
    let cut = steps.len().saturating_sub(MOST);
    for (k, step) in steps.iter().enumerate() {
        // a long run keeps its start and its last step
        if cut > 0 && k >= MOST && k + 1 < steps.len() {
            continue;
        }
        let (Some(first), Some(last)) = (step.first(), step.last()) else { continue };
        let (line, col) = (num(first, "line"), num(first, "col").max(1));
        let Some(read) = lines.get(line - 1) else { continue };
        let kind = |k: &str| step.iter().find(|r| r.text("step") == k);
        let (open, branch) = (kind("condition"), kind("branch"));
        let undecided = open.is_some_and(|r| r.text("detail") == "undecided");
        let name = first.text("name");
        // the next step of the document, past those inside this one
        let next = steps.get(k + 1).and_then(|s| s.first()).map_or(usize::MAX, |r| num(r, "index"));
        let here = inside(&all, num(last, "index"), next);
        let mut why: Vec<(usize, &str)> = Vec::new();
        match first.text("step") {
            "expand" => why.push((3, "A macro: its body takes its place in the input.")),
            _ if branch.is_some() && !undecided => why.push((4, "A test. SaTeX knows the values it compares.")),
            _ if undecided => why.push((4, "A test.")),
            _ if kind("define").is_some() => why.push((4, "Gives a name its meaning.")),
            _ => why.push((4, "Carried out by TeX itself.")),
        }
        if undecided {
            why.push((5, "The document does not say how it comes out, so both arms run, one after the other."));
        }
        if kind("open-file").is_some() {
            why.push((9, "Reads a file, which is run like the document."));
        }
        let wide = if read.get(col - 1..).is_some_and(|r| r.starts_with(name)) { name.chars().count() } else { 1 };
        let stages = why.iter().map(|w| w.0.to_string()).collect::<Vec<_>>().join(",");
        let _ = writeln!(out, "frame {line}:{col}-{} {stages}", col + wide - 1); // not prose
        for (stage, told) in why {
            let _ = writeln!(out, "why {stage} {told}");
        }
        let _ = writeln!(out, "step {}\nin {}", num(first, "index"), call(first)); // not prose
        let detail = branch.map_or("", |r| r.text("detail"));
        let to = match (first.text("step"), undecided) {
            ("expand", _) => flat(first.text("inserts")),
            (_, true) => format!("true or false? Now the arm for {}.", detail.rsplit(' ').next().unwrap_or(detail)),
            _ => flat(detail),
        };
        if !to.is_empty() {
            let _ = writeln!(out, "to {to}");
        }
        let mut now: BTreeMap<(char, String), (String, bool)> =
            state.iter().filter(|((part, _), _)| *part == 'S').map(|(k, v)| (k.clone(), v.clone())).collect();
        for d in step.iter().filter(|r| r.text("step") == "define") {
            now.insert(('S', flat(d.text("name"))), meaning(d.text("detail")));
        }
        for d in step.iter().filter(|r| r.text("step") == "assign") {
            let value = d.text("detail").rsplit("→ ").next().unwrap_or("").to_string();
            now.insert(('S', flat(d.text("name"))), (flat(&value), false));
        }
        for d in step.iter().filter(|r| matches!(r.text("step"), "define" | "assign")) {
            let name = flat(d.text("name"));
            latest.retain(|n| *n != name);
            latest.push(name);
        }
        let old = latest.len().saturating_sub(NAMES);
        latest.drain(..old);
        now.retain(|(part, name), _| *part != 'S' || latest.contains(name));
        let (file, s) = (last.text("file"), &last["state"]);
        let place = |r: &Value| r.text("at").strip_prefix(&format!("{file}:")).map(str::to_string);
        let line_of = |at: &str| format!("line {}", at.split(':').next().unwrap_or(at));
        for g in s["groups"].as_array().into_iter().flatten() {
            if let Some(at) = place(g) {
                now.insert(('G', format!("opened in {}", line_of(&at))), (String::new(), false));
            }
        }
        for c in s["choices"].as_array().into_iter().flatten() {
            if let Some(at) = place(c) {
                let arm = match (num(c, "arm"), num(c, "arms")) {
                    (0, 2) => "true".into(),
                    (1, 2) => "false".into(),
                    (arm, arms) => format!("arm {} of {arms}", arm + 1),
                };
                now.insert(('C', format!("{} in {}", flat(c.text("by")), line_of(&at))), (arm, true));
            }
        }
        let mode = s["mode"].as_array().and_then(|m| m.first()).and_then(Value::as_str);
        if let Some(mode) = mode {
            now.insert(('M', format!("{mode} mode")), (String::new(), false));
        }
        for (part, name) in state.keys().filter(|k| !now.contains_key(k)) {
            let _ = writeln!(out, "drop {part} {name}");
        }
        for ((part, name), (value, open)) in now.iter().filter(|(k, v)| state.get(k) != Some(v)) {
            let (bar, open) = (if value.is_empty() { "" } else { " | " }, if *open { " | open" } else { "" });
            let _ = writeln!(out, "set {part} {name}{bar}{value}{open}"); // not prose
        }
        state = now;
        out += &inner(&here, &format!("{line}:{col}-{}", col + wide - 1));
        out.push('\n');
    }
    Ok(out)
}
