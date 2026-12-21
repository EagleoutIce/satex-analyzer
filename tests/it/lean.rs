//! The Lean model (`semantics/lean`) against the code it describes. The model
//! is proved, the engine is tested, and nothing else says that both mean the
//! same TeX. Here the same small inputs run through the model, the engine and
//! pdftex. The cases are rows of `semantics/agreement.tsv`, and generated ones
//! of a fixed seed. `semantics_coverage` holds the static half: names and variants.
//!
//! Without Lean each test says `SKIPPED` on the terminal, past libtest's
//! capture, and `SATEX_REQUIRE_LEAN=1` makes that a failure.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

use satex::analysis::roles::Ty;
use satex::engine::env::SetLimits;
use satex::engine::tex::{Catcode, CatcodeTable, EndLineChar, Interner, Mouth, TextClass, Tok};
use satex::engine::value::{GlueHull, Num, Quantity, Value};
use satex::project::paths::which;

fn lean_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("semantics/lean")
}

fn say(text: &str) {
    let _ = writeln!(std::io::stderr(), "{text}");
}

/// `lake`, if it is there with the pinned toolchain: a missing one would be downloaded.
fn lake() -> Result<PathBuf, String> {
    let tool = |name: &str| {
        which(name)
            .ok()
            .or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".elan/bin").join(name)))
            .filter(|p| p.is_file())
    };
    let lake = tool("lake").ok_or("no `lake` on PATH")?;
    let pinned = std::fs::read_to_string(lean_dir().join("lean-toolchain")).map_err(|e| e.to_string())?;
    if let Some(elan) = tool("elan") {
        let have = Command::new(elan).args(["toolchain", "list"]).output().map_err(|e| e.to_string())?;
        if !String::from_utf8_lossy(&have.stdout).contains(pinned.trim()) {
            return Err(format!("the toolchain {} is not installed", pinned.trim()));
        }
    }
    Ok(lake)
}

/// Builds the model once per process, one process at a time. `None` without Lean, after saying so.
fn built(test: &str) -> Option<PathBuf> {
    /// Why there is no Lean, else `lake` and why the model does not build.
    type State = Result<(PathBuf, Result<(), String>), String>;
    static BUILT: OnceLock<State> = OnceLock::new();
    let state = BUILT.get_or_init(|| {
        let lake = lake()?;
        let lock = std::fs::File::create(crate::support::test_cache().with_file_name("lean.lock")).and_then(|f| {
            f.lock()?;
            Ok(f)
        });
        let done = Command::new(&lake).arg("build").current_dir(lean_dir()).output().map_err(|e| e.to_string())?;
        drop(lock);
        let said = format!("{}{}", String::from_utf8_lossy(&done.stdout), String::from_utf8_lossy(&done.stderr));
        let from = said.find("error:").unwrap_or(0);
        let shown: Vec<&str> = said[from..].lines().take(40).collect();
        Ok((lake, if done.status.success() { Ok(()) } else { Err(shown.join("\n")) }))
    });
    match state {
        Err(why) => {
            assert!(
                !std::env::var("SATEX_REQUIRE_LEAN").is_ok_and(|v| v != "0"),
                "SATEX_REQUIRE_LEAN is set, but {why}"
            );
            say(&format!("SKIPPED lean::{test}: {why}, the Lean model was NOT checked"));
            None
        }
        Ok((_, Err(said))) => panic!("the Lean model does not build:\n{said}"),
        Ok((lake, Ok(()))) => Some(lake.clone()),
    }
}

/// `lake env lean --run test/<script>`: whether it succeeded, and what it printed.
fn script(lake: &Path, name: &str, args: &[String]) -> (bool, String) {
    let out = Command::new(lake)
        .args(["env", "lean", "--run", &format!("test/{name}")])
        .args(args)
        .current_dir(lean_dir())
        .output()
        .expect("lake runs");
    (out.status.success(), format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr)))
}

/// A proof is worth what it rests on: no `sorry`, no axiom of the model's own,
/// in any theorem. The main ones (those `Axioms.lean` prints) must exist.
#[test]
fn the_model_is_proved() {
    let Some(lake) = built("the_model_is_proved") else { return };
    let listed = std::fs::read_to_string(lean_dir().join("Satex/Axioms.lean")).expect("Axioms.lean");
    let mut mains: BTreeSet<String> = listed
        .lines()
        .filter_map(|l| l.split_once("#print axioms "))
        .map(|(_, name)| format!("Satex.Soundness.{}", name.trim()))
        .collect();
    // The claims the wiki makes, also should Axioms.lean stop naming them.
    mains.extend(
        ["satex_sound_and_terminating", "step_covered", "run_covered_families"].map(|n| format!("Satex.Soundness.{n}")),
    );
    let (ok, said) = script(&lake, "Verify.lean", &mains.into_iter().collect::<Vec<_>>());
    assert!(ok, "the Lean model is not proved:\n{said}");
    let theorems: usize = said.lines().find_map(|l| l.strip_prefix("theorems ")?.parse().ok()).unwrap_or(0);
    assert!(theorems > 100, "only {theorems} theorems were read:\n{said}");
}

/// One row: its kind, name, whether the model has no transfer for it, and the kind's columns.
#[derive(Clone)]
struct Case {
    kind: String,
    name: String,
    stops: bool,
    cols: Vec<String>,
}

impl Case {
    fn new(kind: &str, name: String, cols: &[&str]) -> Case {
        Case { kind: kind.into(), name, stops: false, cols: cols.iter().map(|c| c.to_string()).collect() }
    }

    fn line(&self) -> String {
        let mark = if self.stops { "stops" } else { "=" };
        [&[self.kind.clone(), self.name.clone(), mark.into()], &self.cols[..]].concat().join("\t")
    }

    fn parse(line: &str) -> Case {
        let cols: Vec<String> = line.split('\t').map(str::to_string).collect();
        assert!(cols.len() >= 3 && matches!(cols[2].as_str(), "=" | "stops"), "kind, name, mark: {line:?}");
        Case { kind: cols[0].clone(), name: cols[1].clone(), stops: cols[2] == "stops", cols: cols[3..].to_vec() }
    }
}

/// A character as results print it: itself, or `<code>`.
fn shown(c: char) -> String {
    if c.is_ascii_graphic() { c.to_string() } else { format!("<{}>", c as u32) }
}

// ---- The Rust engine ----

fn rust_lex(codes: &str, text: &str) -> String {
    let (mut cats, mut it, mut end) = (CatcodeTable::initex(), Interner::default(), EndLineChar::default());
    for (key, value) in codes.split(' ').filter_map(|kv| kv.split_once('=')) {
        let value: i32 = value.parse().expect("a number");
        match key.parse::<u8>() {
            Ok(c) => cats.set(c as char, Catcode::from_u8(value as u8).expect("a category code")),
            Err(_) => end = EndLineChar(value),
        }
    }
    let mut mouth = Mouth::file(&text.replace('¶', "\n"), 0);
    let mut out = Vec::new();
    while let Some(token) = mouth.next_with(&cats, &mut it, end) {
        out.push(match token.tok {
            Tok::Cs(sym) => format!("\\{}", it.name(sym).chars().map(shown).collect::<String>()),
            Tok::Chr(c, cat) => format!("{}_{}", shown(c), cat as u8),
            Tok::Param(n) => format!("#{n}"),
        });
        assert!(out.len() < 1000, "the mouth does not end on {text:?}");
    }
    out.join(" ")
}

/// The TeX program of a `run` or `args` case, and the names it observes. Afterwards
/// `\satexobs` prints each into `\satexoa`, `\satexob`, …
fn tex_program(case: &Case) -> (String, Vec<String>) {
    let (names, source) = match case.kind.as_str() {
        "run" => (case.cols[0].clone(), case.cols[1].clone()),
        _ => {
            let [prefix, params, body, input] = &case.cols[..] else { panic!("args takes four columns") };
            let source = format!(
                "\\def\\collect#1\\stop{{\\def\\s{{#1}}}}{prefix}\\def\\m {params}{{\\def\\r{{{body}}}\\collect.}}¶\\m {input}\\stop¶¶"
            );
            ("r s".to_string(), source)
        }
    };
    let names: Vec<String> = names.split(' ').map(str::to_string).collect();
    let mut observe = String::new();
    for (i, name) in names.iter().enumerate() {
        let value = name.ends_with(|c: char| c.is_ascii_digit())
            || ["endlinechar", "globaldefs", "tolerance"].contains(&name.as_str());
        let read = if value { "the" } else { "meaning" };
        observe.push_str(&format!("\\xdef\\satexo{}{{\\{read}\\{name}}}", (b'a' + i as u8) as char));
    }
    (format!("\\def\\satexobs{{{observe}}}¶{source}¶\\satexobs ").replace('¶', "\n"), names)
}

fn joined(names: &[String], value: impl Fn(char) -> String) -> String {
    let one = |(i, n): (usize, &String)| format!("{n}={}", value((b'a' + i as u8) as char).trim_end());
    names.iter().enumerate().map(one).collect::<Vec<_>>().join("; ")
}

fn rust_run(case: &Case) -> String {
    let (source, names) = tex_program(case);
    let analysis = crate::support::analyze_plain(&source);
    joined(&names, |i| crate::support::last_body(&analysis, &format!("satexo{i}")))
}

fn interval(text: &str) -> Num {
    let (lo, hi) = text.split_once("..").unwrap_or((text, text));
    Num { lo: lo.parse().expect("a number"), hi: hi.parse().expect("a number"), nz: false }
}
fn intervals(text: &str) -> Vec<Num> {
    text.split(',').map(interval).collect()
}
fn show(n: Num) -> String {
    format!("{}..{}", n.lo, n.hi)
}
fn show_all(ns: &[Num]) -> String {
    ns.iter().map(|n| show(*n)).collect::<Vec<_>>().join(",")
}
fn value(members: &[Num]) -> Value {
    let mut set: Vec<Value> = members.iter().map(|n| Value::from_num(Quantity::Int, *n)).collect();
    if set.len() == 1 { set.remove(0) } else { Value::OneOf(set.into()) }
}
/// The members of a value, as `value` takes them.
fn members(v: &Value) -> Option<Vec<Num>> {
    match v {
        Value::OneOf(set) => set.iter().map(|v| v.num().map(|n| n.1)).collect(),
        v => v.num().map(|n| vec![n.1]),
    }
}

fn rust_num(op: &str, a: &str, b: &str) -> String {
    let yes = |b: Option<bool>| b.map_or("undecided".to_string(), |b| b.to_string());
    let relation = |r: &str| r.chars().next().expect("a relation");
    match op.split(' ').collect::<Vec<_>>()[..] {
        ["join"] => show(interval(a).join(&interval(b))),
        ["widen"] => show(interval(a).widen(&interval(b))),
        // The order is the join's: `a` is below `b` when `b` already covers it.
        ["le"] => (interval(a).join(&interval(b)) == interval(b)).to_string(),
        ["full"] => show(Num::full(a == "dimen")),
        ["compare", r] => yes(interval(a).compare(relation(r), &interval(b))),
        ["narrow", r, holds] => {
            interval(a).narrow(relation(r), b.parse().expect("a number"), holds == "true").map_or("empty".into(), show)
        }
        ["set-join"] => {
            let limits = crate::support::config().limits;
            let sets = SetLimits {
                values: limits.value_set.into(),
                intervals: limits.interval_set.into(),
                ..SetLimits::default()
            };
            members(&value(&intervals(a)).join(&value(&intervals(b)), sets)).map_or("top".into(), |m| show_all(&m))
        }
        // A box's fields widen as a slot of its own does.
        ["set-widen"] => {
            let facts = |t: &str| Value::Facts(vec![value(&intervals(t))].into());
            match facts(a).widen_fields(&facts(b)) {
                Some(Value::Facts(f)) => members(&f[0]).map_or("top".into(), |m| show_all(&m)),
                _ => "top".into(),
            }
        }
        ["glue-join"] => {
            let glue = |t: &str| match intervals(t)[..] {
                [width, stretch, stretch_order, shrink, shrink_order] => {
                    GlueHull { width, stretch, stretch_order, shrink, shrink_order }
                }
                _ => panic!("glue has five parts: {t}"),
            };
            let g = glue(a).join(&glue(b));
            show_all(&[g.width, g.stretch, g.stretch_order, g.shrink, g.shrink_order])
        }
        _ => panic!("no operation {op}"),
    }
}

fn rust_class(op: &str, a: &str, b: &str) -> String {
    let class = |t: &str| TextClass::parse(t).expect("a class");
    match op {
        "union" => class(a).union(class(b)).spell(),
        "le" => class(b).contains(class(a)).to_string(),
        "of" => {
            let c = char::from(a.parse::<u8>().expect("a character code"));
            TextClass::of(Tok::Chr(c, Catcode::from_u8(b.parse().expect("a number")).expect("a category code"))).spell()
        }
        _ => panic!("no operation {op}"),
    }
}

fn rust_limits() -> String {
    let l = crate::support::config().limits;
    format!(
        "meaning_set={} value_set={} interval_set={} meaning_splits={} choices={} widen_after={} call_summary_after={}",
        l.meaning_set, l.value_set, l.interval_set, l.meaning_splits, l.choices, l.widen_after, l.call_summary_after
    )
}

/// `Reg(Count)` as `reg:count`, the name `test/Agree.lean` gives it.
fn type_name(t: Ty) -> String {
    format!("{t:?}").to_lowercase().replace('(', ":").replace(')', "")
}

/// Every pair of types the model has. Those it leaves out are in `semantics/correspondence.tsv`.
fn type_cases() -> Vec<(Case, String)> {
    let left_out = crate::semantics_coverage::left_out();
    let modelled = |t: &Ty| {
        let name = format!("{t:?}");
        let (outer, inner) = name.trim_end_matches(')').split_once('(').unwrap_or((&name, ""));
        let kind = match outer {
            "Reg" | "Named" => "RegKind",
            "Key" => "KeyKind",
            "File" => "FileKind",
            _ => "VarKind",
        };
        !left_out.contains(&format!("Ty::{outer}")) && !left_out.contains(&format!("{kind}::{inner}"))
    };
    let all: Vec<Ty> = Ty::all().into_iter().filter(modelled).collect();
    let pair = |a: &Ty, b: &Ty| {
        let (x, y) = (type_name(*a), type_name(*b));
        let case = |op: &str| Case::new("ty", format!("{op} {x} {y}"), &[op, &x, &y]);
        [(case("join"), type_name(a.join(*b))), (case("le"), a.leq(*b).to_string())]
    };
    all.iter().flat_map(|a| all.iter().flat_map(move |b| pair(a, b))).collect()
}

fn rust(case: &Case) -> String {
    let col = |i: usize| case.cols.get(i).map_or("", String::as_str);
    match case.kind.as_str() {
        "lex" => rust_lex(col(0), col(1)),
        "run" | "args" => rust_run(case),
        "num" => rust_num(col(0), col(1), col(2)),
        "class" => rust_class(col(0), col(1), col(2)),
        "limits" => rust_limits(),
        kind => panic!("no kind {kind}"),
    }
}

// ---- pdftex ----

/// Reads the tokens of a file one by one: `\let` gives a character and its category code,
/// and a control sequence goes to `\grab`, which prints its name.
const READER: &str = r"\long\def\grab#1{\immediate\write-1{T:c\string#1}\step}\def\stop{}
\def\eat{\afterassignment\char\let\t= }\def\char{\immediate\write-1{T:t\meaning\t}\step}
\def\step{\futurelet\t\look}\def\look{\ifx\t\stop\let\next=\relax\else\ifcat\noexpand\t\relax\let\next=\grab\else\let\next=\eat\fi\fi\next}
";

/// The log of `pdftex -ini -etex` on `source`, with `files` beside it.
fn pdftex(source: &str, files: &[String]) -> String {
    static RUN: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let run = RUN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join(format!("lean-{run}")));
    std::fs::write(dir.join("p.tex"), format!("{}{source}\n\\end\n", crate::support::PRELUDE)).expect("writable");
    for (i, text) in files.iter().enumerate() {
        std::fs::write(dir.join(format!("l{i}.tex")), text).expect("writable");
    }
    Command::new(which("pdftex").expect("pdftex"))
        .args(["-ini", "-etex", "-interaction=batchmode", "p.tex"])
        .current_dir(&dir)
        .env("max_print_line", "1000000")
        .output()
        .expect("pdftex runs");
    let log = std::fs::read(dir.join("p.log")).expect("a log");
    let _ = std::fs::remove_dir_all(&dir);
    String::from_utf8_lossy(&log).into_owned()
}

/// `print` writes an unprintable character as `^^M` (tex.web § 48).
fn unhat(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        let code = rest.strip_prefix("^^").and_then(|r| r.chars().next()).filter(char::is_ascii);
        let (shown_char, len) = match code {
            Some(x) => (char::from(x as u8 ^ 64), 3),
            None => (c, c.len_utf8()),
        };
        out.push_str(&shown(shown_char));
        rest = &rest[len..];
    }
    out
}

/// The tokens of every `lex` case: one run, a group per case, since reading changes nothing else.
fn tex_lex(cases: &[&Case]) -> Vec<String> {
    let mut source = format!("{READER}\\everyeof{{\\stop}}");
    for (i, case) in cases.iter().enumerate() {
        let codes: String = case.cols[0]
            .split(' ')
            .filter_map(|kv| kv.split_once('='))
            .map(|(k, v)| if k == "endlinechar" { format!("\\endlinechar={v} ") } else { format!("\\catcode{k}={v} ") })
            .collect();
        // All inside one macro: its tokens are made before the codes change.
        // PRELUDE's own go back to INITEX's.
        source.push_str(&format!(
            "\n\\def\\go{{\\begingroup\\catcode123=12 \\catcode125=12 \\catcode35=12 \\catcode94=12 {codes}\
             \\immediate\\write-1{{T:n}}\\expandafter\\step\\input l{i}.tex \\endgroup}}\\go"
        ));
    }
    let kinds = [
        ("begin-group character ", 1),
        ("end-group character ", 2),
        ("math shift character ", 3),
        ("alignment tab character ", 4),
        ("macro parameter character ", 6),
        ("superscript character ", 7),
        ("subscript character ", 8),
        ("blank space ", 10),
        ("the letter ", 11),
        ("the character ", 12),
    ];
    let token = |line: &str| -> Option<String> {
        let line = line.strip_prefix("T:")?;
        if let Some(name) = line.strip_prefix('c') {
            return Some(match name.strip_prefix('\\') {
                Some("csname\\endcsname") => "\\".to_string(),
                Some(name) => format!("\\{}", unhat(name)),
                None => format!("{}_13", unhat(name)),
            });
        }
        let (kind, code) = kinds.iter().find(|(k, _)| line[1..].starts_with(k))?;
        Some(format!("{}_{code}", unhat(&line[1 + kind.len()..])))
    };
    let texts: Vec<String> = cases.iter().map(|c| c.cols[1].replace('¶', "\n")).collect();
    let log = pdftex(&source, &texts);
    let runs = log.split("T:n\n").skip(1);
    runs.map(|run| run.lines().filter_map(token).collect::<Vec<_>>().join(" ")).collect()
}

fn tex_run(case: &Case) -> String {
    let (source, names) = tex_program(case);
    let mut print = String::new();
    for i in 0..names.len() {
        let i = (b'a' + i as u8) as char;
        print.push_str(&format!("\\immediate\\write-1{{O:{i}=\\satexo{i}}}"));
    }
    let log = pdftex(&format!("\\def\\satexprint{{{print}}}{source}\\satexprint"), &[]);
    joined(&names, |i| {
        let tag = format!("O:{i}=");
        log.lines().find_map(|l| l.strip_prefix(&tag)).unwrap_or("not printed").to_string()
    })
}

// ---- Comparing ----

/// Whether the engine's number set says what the model's does. The engine drops double members
/// and merges intervals that touch, so it may say less than the model, never less than the operands.
fn sets_agree(case: &Case, model: &str, engine: &str) -> bool {
    let (a, b) = (intervals(&case.cols[1]), intervals(&case.cols[2]));
    let within = |xs: &[Num], ys: &[Num]| xs.iter().all(|x| ys.iter().any(|y| y.lo <= x.lo && x.hi <= y.hi));
    if model == "top" || engine == "top" {
        return model == "top";
    }
    let (mut m, mut e) = (intervals(model), intervals(engine));
    let mut given = [a, b].concat();
    for set in [&mut m, &mut e, &mut given] {
        set.sort_by_key(|n| (n.lo, n.hi));
    }
    if given.windows(2).all(|w| w[0].hi + 1 < w[1].lo) {
        return m == e;
    }
    let merged = m.iter().fold(Vec::new(), |mut out: Vec<Num>, n| {
        match out.last_mut().filter(|l| n.lo <= l.hi + 1) {
            Some(last) => last.hi = last.hi.max(n.hi),
            None => out.push(*n),
        }
        out
    });
    within(&given, &e) && within(&e, &merged)
}

/// The cases that differ, each with what every judge says.
fn differences(lake: &Path, cases: Vec<(Case, Option<String>)>) -> Vec<String> {
    let names: BTreeSet<&str> = cases.iter().map(|(c, _)| c.name.as_str()).collect();
    assert_eq!(names.len(), cases.len(), "two cases have the same name");
    let file = crate::support::scratch_dir(crate::support::tmp_root().join(format!("lean-cases-{}", cases[0].0.name)))
        .join("cases.tsv");
    let text: String = cases.iter().map(|(c, _)| c.line() + "\n").collect();
    std::fs::write(&file, text).expect("writable");
    let (ok, said) = script(lake, "Agree.lean", &[file.to_string_lossy().into_owned()]);
    assert!(ok, "test/Agree.lean fails:\n{}", said.lines().take(30).collect::<Vec<_>>().join("\n"));
    let model: BTreeMap<&str, &str> = said.lines().filter_map(|l| l.split_once('\t')).collect();
    let judge = which("pdftex").is_ok();
    if !judge {
        say("SKIPPED the pdftex half of lean::*: no `pdftex` on PATH, the model and the engine were compared alone");
    }
    let lexed: Vec<&Case> = cases.iter().map(|(c, _)| c).filter(|c| judge && c.kind == "lex").collect();
    let lexes: BTreeMap<&str, String> = if lexed.is_empty() {
        BTreeMap::new()
    } else {
        lexed.iter().map(|c| c.name.as_str()).zip(tex_lex(&lexed)).collect()
    };
    assert_eq!(lexes.len(), lexed.len(), "pdftex ended early");
    let tex = |case: &Case| match case.kind.as_str() {
        "lex" => lexes.get(case.name.as_str()).cloned(),
        "run" | "args" => Some(tex_run(case)),
        _ => None,
    };
    let check = |(case, engine): &(Case, Option<String>)| -> Option<String> {
        let engine = engine.clone().unwrap_or_else(|| rust(case));
        let model = model.get(case.name.as_str()).map_or("no answer", |m| m.trim_end()).replace(" ;", ";");
        let engine = engine.replace(" ;", ";");
        let tex = judge.then(|| tex(case)).flatten().map(|t| t.replace(" ;", ";"));
        let models = match () {
            () if case.stops => model == "stops",
            () if case.cols.first().is_some_and(|op| op.starts_with("set-")) => sets_agree(case, &model, &engine),
            () => model == engine,
        };
        if models && tex.as_ref().is_none_or(|t| *t == engine) {
            return None;
        }
        let why = if case.stops && !models { "\n  the model goes on now: mark the row `=`" } else { "" };
        let tex = tex.map_or(String::new(), |t| format!("\n  pdftex {t}"));
        Some(format!("{}{why}\n  model  {model}\n  engine {engine}{tex}", case.line()))
    };
    // pdftex starts once per case: four at a time.
    let chunks: Vec<&[(Case, Option<String>)]> = cases.chunks(cases.len().div_ceil(4)).collect();
    std::thread::scope(|s| {
        let run = |chunk: &'_ [(Case, Option<String>)]| chunk.iter().filter_map(check).collect::<Vec<_>>();
        let threads: Vec<_> = chunks.into_iter().map(|c| s.spawn(move || run(c))).collect();
        threads.into_iter().flat_map(|t| t.join().expect("a judge panicked")).collect()
    })
}

fn agree(test: &str, cases: Vec<(Case, Option<String>)>) {
    let Some(lake) = built(test) else { return };
    let total = cases.len();
    let mut differ = differences(&lake, cases);
    // The smallest first: it is the one to look at.
    differ.sort_by_key(String::len);
    assert!(
        differ.is_empty(),
        "{} of {total} cases differ:\n{}",
        differ.len(),
        differ.iter().take(12).cloned().collect::<Vec<_>>().join("\n")
    );
}

/// The cases written by hand, each a rule of TeX or of the lattices that is easy to get wrong.
#[test]
fn shared_cases_agree() {
    let file = lean_dir().with_file_name("agreement.tsv");
    let text = std::fs::read_to_string(&file).expect("semantics/agreement.tsv");
    agree("shared_cases_agree", text.lines().filter(|l| !l.starts_with('#')).map(|l| (Case::parse(l), None)).collect());
}

/// The editor's types form the same tree on both sides: every pair has the same join and order.
#[test]
fn the_type_lattice_agrees() {
    agree("the_type_lattice_agrees", type_cases().into_iter().map(|(c, r)| (c, Some(r))).collect());
}

// ---- Generated cases ----

/// xorshift of a fixed seed: the same cases every run.
struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }
    fn pick<'a>(&mut self, of: &[&'a str]) -> &'a str {
        of[self.below(of.len())]
    }
    fn text(&mut self, of: &[&str], most: usize) -> String {
        (0..1 + self.below(most)).map(|_| self.pick(of)).collect()
    }
}

/// Category codes for a few characters, then text made mostly of them.
/// No `^` of category 7: the model stops at `^^`.
fn lex_case(r: &mut Rng) -> Vec<String> {
    const CODES: [&str; 15] = ["0", "1", "2", "3", "4", "5", "6", "8", "9", "10", "11", "12", "13", "14", "15"];
    let mut codes: Vec<String> = ["64", "66", "95", "126", "47"]
        .iter()
        .filter(|_| r.below(2) == 0)
        .collect::<Vec<_>>()
        .into_iter()
        .map(|c| format!("{c}={}", r.pick(&CODES)))
        .collect();
    if r.below(4) == 0 {
        codes.push(format!("endlinechar={}", r.pick(&["-1", "65", "66", "32"])));
    }
    vec![codes.join(" "), r.text(&["a", "b", "B", "@", "_", "~", "/", "1", " ", " ", "\\", "\\", "¶", "%"], 16)]
}

/// Assignments, groups and decided conditionals. `\a`, `\b` and `\c` hold letters and never run:
/// the model has no transfer for typeset text. `\p` and `\q` hold assignments and do run.
fn statement(r: &mut Rng, depth: usize) -> String {
    let name = r.pick(&["\\a", "\\b", "\\c"]);
    let global = r.pick(&["", "", "\\global"]);
    let n = r.below(3);
    let body = |r: &mut Rng| (0..1 + r.below(3)).map(|_| statement(r, depth + 1)).collect::<String>();
    match r.below(if depth < 3 { 13 } else { 8 }) {
        0 | 1 => format!("{global}\\def{name}{{{}}}", r.pick(&["x", "y", "z", "\\b", "x{y}"])),
        2 => format!("\\gdef{name}{{g{n}}}"),
        3 => format!("{global}\\let{name}={}", r.pick(&["\\a", "\\b", "\\c", "\\relax", "z", "\\undefined"])),
        4 => format!("{global}\\count{}={} ", 1 + n, r.below(1000)),
        5 => r.pick(&["\\p", "\\q"]).into(),
        6 => format!("\\afterassignment{}", r.pick(&["\\p", "\\q"])),
        7 => format!("{global}\\lccode{}={} ", 65 + n, r.below(256)),
        8 | 9 => format!("{{{}{}}}", r.pick(&["", "\\aftergroup\\p", "\\aftergroup\\q"]), body(r)),
        10 => format!("\\begingroup {}\\endgroup ", body(r)),
        11 => format!("\\iftrue {}\\else {}\\fi ", body(r), body(r)),
        _ => format!("\\iffalse {}\\else {}\\fi ", body(r), body(r)),
    }
}

fn run_case(r: &mut Rng) -> Vec<String> {
    // The last assignment takes a pending `\afterassignment`, else the observation would.
    let body: String = (0..2 + r.below(5)).map(|_| statement(r, 0)).collect();
    let start = "\\def\\p{\\def\\a{p}\\global\\count1=1 }\\def\\q{\\gdef\\b{q}\\count2=2 }";
    vec!["a b c count1 count2 count3 lccode65".into(), format!("{start}{body}\\count9=0 ")]
}

/// Delimiters that overlap with themselves and with the input's letters.
fn args_case(r: &mut Rng) -> Vec<String> {
    let mut params = r.pick(&["", "", "a", "."]).to_string();
    let count = 1 + r.below(3);
    for i in 1..=count {
        params.push_str(&format!("#{i}{}", r.pick(&["", "", ".", "a", "aab", "\\x"])));
    }
    let body: String = (1..=count).rev().map(|i| format!("[#{i}]")).collect();
    let letters = ["a", "a", "b", ".", " ", "\\x "];
    let mut input = String::new();
    for _ in 0..2 + r.below(5) {
        match r.below(3) {
            0 => input.push_str(&format!("{{{}}}", r.text(&["a", ".", "{b}", "{}"], 3))),
            _ => input.push_str(&r.text(&letters, 4)),
        }
    }
    // Behind `\m ` a line has no more space.
    vec![String::new(), params, body, input.trim_start().to_string()]
}

fn num_case(r: &mut Rng) -> Vec<String> {
    const ENDS: [i64; 11] = [-2147483648, -1073741823, -7, -2, -1, 0, 1, 2, 7, 1073741823, 2147483647];
    let one = |r: &mut Rng| {
        let (a, b) = (ENDS[r.below(ENDS.len())], ENDS[r.below(ENDS.len())]);
        format!("{}..{}", a.min(b), a.max(b))
    };
    let set = |r: &mut Rng| {
        let (mut at, many) = (r.below(5) as i64, 1 + r.below(6));
        let member = |_| {
            let lo = at;
            let hi = lo + [0, 0, 0, 2][r.below(4)];
            at = hi + 1 + r.below(4) as i64;
            if lo == hi { lo.to_string() } else { format!("{lo}..{hi}") }
        };
        (0..many).map(member).collect::<Vec<_>>().join(",")
    };
    let op = r.pick(&["join", "widen", "le", "compare", "narrow", "set-join", "set-widen"]);
    let relation = r.pick(&["<", ">", "="]);
    match op {
        "compare" => vec![format!("compare {relation}"), one(r), one(r)],
        "narrow" => {
            let bound = ENDS[r.below(ENDS.len())].to_string();
            vec![format!("narrow {relation} {}", r.pick(&["true", "false"])), one(r), bound]
        }
        "set-join" | "set-widen" => vec![op.into(), set(r), set(r)],
        _ => vec![op.into(), one(r), one(r)],
    }
}

fn class_case(r: &mut Rng) -> Vec<String> {
    let class = |r: &mut Rng| {
        let bits = r.below(256) as u8;
        TextClass::new(bits).spell()
    };
    vec![r.pick(&["union", "le"]).into(), class(r), class(r)]
}

/// Makes the columns of one case.
type Make = fn(&mut Rng) -> Vec<String>;

/// What nobody thought of: programs of a fixed seed, inside what the model follows.
/// A case worth keeping moves to `semantics/agreement.tsv`.
#[test]
fn generated_cases_agree() {
    let mut r = Rng(0x9E37_79B9_7F4A_7C15);
    let kinds: [(&str, usize, Make); 5] = [
        ("lex", 80, lex_case),
        ("run", 60, run_case),
        ("args", 60, args_case),
        ("num", 400, num_case),
        ("class", 300, class_case),
    ];
    let mut cases = Vec::new();
    for (kind, count, make) in kinds {
        for i in 0..count {
            let cols = make(&mut r);
            cases.push((
                Case::new(kind, format!("{kind}-{i}"), &cols.iter().map(String::as_str).collect::<Vec<_>>()),
                None,
            ));
        }
    }
    agree("generated_cases_agree", cases);
}
