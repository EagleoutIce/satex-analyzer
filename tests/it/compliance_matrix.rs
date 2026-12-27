//! Every primitive, in every context and next to every kind of partner, against the engines' answers.
//!
//! The cases are the product of data files in `tests/compliance`: `probes.txt` (what each primitive does),
//! `contexts.txt` (what it can stand in), `combinations.txt` (what one primitive writes and another reads) and
//! `adjacent.txt` (the primitives real packages put side by side). The primitives come from
//! [`satex::engine::builtins::initial_meanings`], so a new one is probed without a new test.
//!
//! What the engines answer is stored in `tests/compliance/answers/ENGINE.txt`, written by
//! `SATEX_COMPLIANCE=record cargo test --test it compliance_matrix::the_stored_answers_are_the_engines`,
//! so the normal run needs no TeX. The files name the engine and a hash of the cases: a changed case fails
//! until they are written again, and the full tier compares them with the installed engine.
//!
//! A case is one line of a batch document: it resets the state the witnesses read, runs, and leaves its answer in
//! `\zR` and three witnesses (`\zX` registers, `\zY` codes and meanings, `\zZ` groups, mode, streams and parameters).
//! A case that breaks the batch, as the engine shows, runs in a document of its own on the same line. satex's
//! certain answer must be the engine's, an uncertain one must contain it, and a primitive of verdict `Exact` may
//! be uncertain only in the contexts marked `widen`.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use satex::analysis::machine::{Analysis, Machine};
use satex::engine::builtins::{self, Primitive, Verdict};
use satex::engine::tex::Meaning;
use satex::project::config::{Config, Engine, Interaction, Load, Texmf};

/// Line 1 of every batch: the category codes a format sets, the stream the engine answers on.
const PRELUDE: &str = r"\catcode`\{=1 \catcode`\}=2 \catcode`\#=6 \catcode`\^=7 \catcode`\$=3 \catcode`\&=4 \catcode`\_=8 \immediate\openout9=zout ";

/// LuaTeX's INITEX hides its extensions until `tex.enableprimitives` (LuaTeX manual, "Enabling primitives").
const LUA_PRELUDE: &str = r#"\directlua{tex.enableprimitives("",tex.extraprimitives())}"#;

/// The fonts, families and macros the probes name.
const FONTS: &str = r#"\font\zrm=cmr10 \font\zrms=cmr7 \font\zrmss=cmr5 \font\zmi=cmmi10 \font\zmis=cmmi7 \font\zmiss=cmmi5 \font\zsy=cmsy10 \font\zsys=cmsy7 \font\zsyss=cmsy5 \font\zex=cmex10 \font\zss=cmss10 \textfont0=\zrm \scriptfont0=\zrms \scriptscriptfont0=\zrmss \textfont1=\zmi \scriptfont1=\zmis \scriptscriptfont1=\zmiss \textfont2=\zsy \scriptfont2=\zsys \scriptscriptfont2=\zsyss \textfont3=\zex \scriptfont3=\zex \scriptscriptfont3=\zex \delcode`(="028300 \delcode`)="029301 \delcode`/="02F30E \def\zempty{}\def\gobble#1{}"#;

/// The state each case starts from, so one that leaks cannot make the next pass by accident.
const RESET: &str = r"\global\let\zR\relax \global\let\zT\relax \global\let\zX\relax \global\let\zY\relax \global\let\zZ\relax \global\let\zc\relax \count255=1 \dimen255=1pt \skip255=1pt plus 1pt \muskip255=1mu \toks255={q}\count0=1 \dimen0=1pt \skip0=1pt \toks0={q}\everyhbox={}\everyvbox={}\setbox255=\hbox{}\setbox0=\hbox{}\def\victim{v}\chardef\cvictim=7 \lccode`\A=`\a \uccode`\a=`\A \sfcode`\A=1000 \catcode`\@=12 \escapechar=92 \closein0 \closein3 \hsize=0pt \tolerance=10000 \nullfont ";

/// A hook a case set globally runs when the next case's box opens, before its reset.
/// An interaction mode it set would end the run at a later case's error.
const HOOKS: &str = r"\batchmode \global\everyvbox={}\global\everyhbox={}\global\everypar={}\global\everymath={}";

/// The state a construct could have touched, whatever its own value: a widening has to cover all of it.
const WITNESSES: &str = r"\edef\zX{\the\count255;\the\dimen255;\the\skip255;\the\muskip255;\the\toks255;\the\wd255;\the\ht255;\the\dp255;\the\count0;\the\dimen0;\the\skip0;\the\toks0;\the\wd0}\edef\zY{\the\catcode`\@;\the\lccode`\A;\the\uccode`\a;\the\sfcode`\A;\the\mathcode`\A;\the\escapechar;\the\endlinechar;\meaning\victim;\meaning\cvictim;\meaning\zabsent;\meaning\zc}\edef\zZ{\the\currentgrouplevel;\the\currentiflevel;\ifvmode V\else\ifhmode H\else\ifmmode M\else X\fi\fi\fi;\ifinner I\else O\fi;\ifeof0 E\else N\fi;\ifeof3 E\else N\fi;\the\hsize;\the\tolerance;\the\everypar;\fontname\font}\newlinechar=-1 \escapechar=92 ";

/// The macros an answer is read from.
const SLOTS: [&str; 4] = ["zR", "zX", "zY", "zZ"];

/// Cases in one document: more save no start-up, fewer lose less to a case that breaks it.
const BATCH: usize = 100;

/// Members of a kind that meet each context. All of a bigger kind run one code path (the integer parameters), so its
/// members take turns.
const TURNS: usize = 3;

/// The seeds of a context marked `seeds`, one engine run each. The others run under the first.
const SEEDS: [u32; 4] = [1, 2, 3, 5];

const ENGINES: [Engine; 3] = [Engine::PdfTeX, Engine::XeTeX, Engine::LuaTeX];

const RENEW: &str =
    "SATEX_COMPLIANCE=record cargo test --test it compliance_matrix::the_stored_answers_are_the_engines";

fn data() -> PathBuf {
    let checked_in = || Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/compliance");
    std::env::var_os("SATEX_COMPLIANCE_DATA").map_or_else(checked_in, PathBuf::from)
}

fn text(name: &str) -> String {
    let path = data().join(name);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// A data file's lines without comments, split at `::`, with one space around it.
fn lines(name: &str) -> Vec<Vec<String>> {
    let lines = text(name);
    let kept = lines.lines().filter(|l| !l.is_empty() && !l.starts_with('%'));
    let fields = |l: &str| {
        let fields: Vec<&str> = l.split("::").collect();
        let last = fields.len() - 1;
        let field = |(i, f): (usize, &&str)| {
            let f = if i > 0 { f.strip_prefix(' ').unwrap_or(f) } else { f };
            (if i < last { f.strip_suffix(' ').unwrap_or(f) } else { f }).to_string()
        };
        fields.iter().enumerate().map(field).collect()
    };
    kept.map(fields).collect()
}

// The primitives, and what a data file's key names.

struct Prim {
    /// The cheapest engine that has it, which answers for it, and all that do.
    engine: Engine,
    engines: Vec<Engine>,
    name: String,
    kind: String,
    primitive: Primitive,
    verdict: Verdict,
}

/// Every primitive of every engine.
fn table() -> Vec<Prim> {
    let mut seen: BTreeMap<String, Prim> = BTreeMap::new();
    for engine in ENGINES {
        let mut interner = satex::engine::tex::Interner::default();
        for (sym, meaning) in builtins::initial_meanings(&mut interner, engine) {
            let Meaning::Primitive(primitive) = meaning else { continue };
            let name = interner.name(sym).to_string();
            let verdict = builtins::verdict(primitive).0;
            let kind = format!("{primitive:?}");
            let first = || Prim { engine, engines: Vec::new(), name: name.clone(), kind, primitive, verdict };
            seen.entry(name.clone()).or_insert_with(first).engines.push(engine);
        }
    }
    seen.into_values().collect()
}

/// Whether `text` is `pattern`, in which `*` stands for any text.
fn glob(pattern: &str, text: &str) -> bool {
    match pattern.split_once('*') {
        None => pattern == text,
        Some((head, rest)) => text.strip_prefix(head).is_some_and(|tail| {
            rest.is_empty() || tail.char_indices().map(|(i, _)| &tail[i..]).chain([""]).any(|t| glob(rest, t))
        }),
    }
}

/// A key is names (`\skip \vskip*`) or a kind as `Debug` prints it.
fn named(key: &str) -> bool {
    key.starts_with('\\')
}

fn matches(key: &str, prim: &Prim) -> bool {
    if !named(key) {
        return glob(key, &prim.kind);
    }
    // `\ ` is the one name with a space.
    key.split(' ').any(|name| glob(if name.is_empty() { "\\ " } else { name }, &format!("\\{}", prim.name)))
}

/// `body` with the primitive's placeholder `\cs` spelled `name`, `first` only once.
fn spell(body: &str, name: &str, first: bool) -> String {
    let mut out = String::new();
    let mut rest = body;
    while let Some((head, tail)) = primitive_in(rest) {
        out.push_str(head);
        out.push_str(name);
        rest = tail;
        if first {
            break;
        }
    }
    out + rest
}

/// What stands before and after the first `\cs`.
fn primitive_in(body: &str) -> Option<(&str, &str)> {
    let at = body.match_indices("\\cs").find(|(i, _)| !body[i + 3..].starts_with(|c: char| c.is_ascii_alphabetic()))?.0;
    Some((&body[..at], &body[at + 3..]))
}

// The cases.

struct Case {
    engine: Engine,
    /// What is probed, a group of the answers file, and the context, unique in it.
    group: String,
    tag: String,
    verdict: Verdict,
    /// The line before the witnesses, `%W%` where they belong, and the file it reads as `%FILE%`.
    line: String,
    file: Option<String>,
    /// satex may be uncertain, the answer is not made on the line, one run per seed, a document of its own.
    widen: bool,
    outside: bool,
    seeds: bool,
    own: bool,
}

struct Context {
    tag: String,
    flags: BTreeMap<String, String>,
    line: String,
    file: Option<String>,
}

fn contexts() -> Vec<Context> {
    let read = |fields: Vec<String>| {
        let mut head = fields[0].split(' ');
        let tag = head.next().unwrap_or_default().to_string();
        let flags =
            head.map(|f| f.split_once('=').map_or((f.into(), String::new()), |(k, v)| (k.into(), v.replace('_', " "))));
        Context { tag, flags: flags.collect(), line: fields[1].clone(), file: fields.get(2).cloned() }
    };
    lines("contexts.txt").into_iter().map(read).collect()
}

/// Operand placeholders and what fills them where the context does not.
const OPERANDS: [(&str, &str); 5] = [("I", "7"), ("S", "3"), ("T", "3"), ("N", "3"), ("D", "3pt")];

/// A primitive's bodies in `probes.txt`: all lines with its name, else the first with its kind.
fn bodies<'a>(probes: &'a [(String, String)], prim: &Prim) -> Vec<&'a str> {
    let of = |names: bool| {
        probes.iter().filter(move |(key, _)| named(key) == names && matches(key, prim)).map(|(_, b)| b.as_str())
    };
    let by_name: Vec<&str> = of(true).collect();
    if by_name.is_empty() { of(false).take(1).collect() } else { by_name }
}

fn probes() -> Vec<(String, String)> {
    lines("probes.txt").into_iter().map(|f| (f[0].clone(), boxed(&f[1..].join(" :: ")))).collect()
}

/// `h:`, `v:`, `m:`: the body in an hbox, a vbox or a formula, whose size, badness and list tail are the answer.
fn boxed(body: &str) -> String {
    const TAIL: &str = r"\xdef\zT{\the\lastskip,\the\lastkern,\the\lastpenalty}";
    const READ: &str = r"\edef\zR{\the\wd%I%,\the\ht%I%,\the\dp%I%,\the\badness;\zT}";
    match body.split_at_checked(2) {
        Some(("h:", b)) => format!(r"\setbox%I%=\hbox{{\zrm {b}{TAIL}}}{READ}"),
        Some(("v:", b)) => format!(r"\setbox%I%=\vbox{{\zrm {b}{TAIL}}}{READ}"),
        Some(("m:", b)) => format!(r"\setbox%I%=\hbox{{\zrm${b}{TAIL}$}}{READ}"),
        _ => body.into(),
    }
}

/// A number no analysis can know and every run seeded alike agrees on, one below what follows it.
fn deviate(engine: Engine) -> &'static str {
    if engine == Engine::PdfTeX { r"\pdfuniformdeviate " } else { r"\uniformdeviate " }
}

/// `body` of `prim` in `context`, `None` where it has nothing the context works on.
fn case(prim: &Prim, body: &str, context: &Context) -> Option<Case> {
    let flag = |name: &str| context.flags.get(name);
    let set = |(key, _): &&(&str, &str)| flag(key).is_some();
    if OPERANDS.iter().any(|o| set(&o)) && !OPERANDS.iter().filter(set).any(|(k, _)| body.contains(&format!("%{k}%"))) {
        return None;
    }
    if flag("seeds").is_some() && prim.verdict == Verdict::Exact {
        return None;
    }
    let (before, after) = primitive_in(body).unwrap_or((body, ""));
    let wants = |what: &str| context.line.contains(what) || context.file.as_ref().is_some_and(|f| f.contains(what));
    if before.len() == body.len() && wants("%A%") {
        return None;
    }
    let name = format!("\\{}", prim.name);
    let respelled = flag("as").map(|by| {
        let by = by.replace("%M%", &prim.name);
        let space = if by.ends_with(|c: char| c.is_ascii_alphabetic()) { " " } else { "" };
        spell(body, &(by + space), false)
    });
    let fill = |frame: &str| {
        let filled = frame
            .replace("%BB%", &body.replace('#', "##"))
            .replace("%A%", before)
            .replace("%Z%", after)
            .replace("%B%", respelled.as_deref().unwrap_or(body));
        let mut filled = spell(&filled, &name, false);
        for (key, default) in OPERANDS {
            filled = filled.replace(&format!("%{key}%"), flag(key).map_or(default, String::as_str));
        }
        filled.replace("%C%", "`\\A").replace("%R%", deviate(prim.engine))
    };
    Some(Case {
        engine: prim.engine,
        group: name.clone(),
        tag: context.tag.clone(),
        verdict: prim.verdict,
        line: fill(&context.line),
        file: context.file.as_deref().map(fill),
        widen: flag("widen").is_some(),
        outside: flag("outside").is_some(),
        seeds: flag("seeds").is_some(),
        own: flag("own").is_some(),
    })
}

/// Every primitive in every context, the big kinds' members in turns.
fn single_cases(table: &[Prim]) -> Vec<Case> {
    let (probes, contexts) = (probes(), contexts());
    let kind = |p: &Prim| p.kind.replace(|c: char| c.is_ascii_digit(), "");
    let mut members: BTreeMap<String, Vec<&str>> = BTreeMap::new();
    for prim in table {
        members.entry(kind(prim)).or_default().push(&prim.name);
    }
    let mut out = Vec::new();
    for (at, context) in contexts.iter().enumerate() {
        for prim in table {
            let peers = &members[&kind(prim)];
            let place = peers.iter().position(|n| *n == prim.name).expect("a member");
            let turn = (place + peers.len() * TURNS - (at * TURNS) % peers.len()) % peers.len();
            if turn >= TURNS && !context.flags.contains_key("all") {
                continue;
            }
            // A context without the body asks something of the name alone.
            let alone = !["%B%", "%BB%", "%A%"].iter().any(|b| context.line.contains(b)) && context.file.is_none();
            let bodies = if alone { vec!["\\cs"] } else { bodies(&probes, prim) };
            let bodies = bodies.into_iter().filter(|b| !b.starts_with("! ") && !prim.name.is_empty());
            out.extend(bodies.filter_map(|body| case(prim, body, context)));
        }
    }
    out
}

/// One side of a combination: the text, and for a left side what reads it (`%Q%` on the right).
struct Side {
    key: String,
    text: String,
    quantity: String,
}

/// The sections of `combinations.txt`: each kind of left line meets each kind of right line, and each primitive a
/// line names is used at least once.
fn combined_cases(table: &[Prim]) -> Vec<Case> {
    let mut sections: Vec<(Context, Vec<Side>, Vec<Side>)> = Vec::new();
    for fields in lines("combinations.txt") {
        let (mark, key) = fields[0].split_once(' ').expect("a mark and a key");
        let side =
            || Side { key: key.into(), text: fields[1].clone(), quantity: fields.get(2).cloned().unwrap_or_default() };
        match mark {
            "=" => {
                let mut flags = key.split(' ');
                let tag = flags.next().unwrap_or_default().to_string();
                let flags = flags.map(|f| (f.to_string(), String::new())).collect();
                sections.push((Context { tag, flags, line: fields[1].clone(), file: None }, Vec::new(), Vec::new()));
            }
            // `+ NAME`: the right lines of an earlier section too.
            "+" => {
                let shared = sections.iter().find(|s| s.0.tag == key).expect("an earlier section").2.iter();
                let shared = shared.map(|s| Side { key: s.key.clone(), text: s.text.clone(), quantity: String::new() });
                let shared: Vec<Side> = shared.collect();
                sections.last_mut().expect("a section").2.extend(shared);
            }
            "l" => sections.last_mut().expect("a section").1.push(side()),
            _ => sections.last_mut().expect("a section").2.push(side()),
        }
    }
    let mut out = Vec::new();
    for (join, left, right) in &sections {
        for engine in ENGINES {
            let side = |lines: &[Side]| -> Vec<Vec<&Prim>> {
                let known = || table.iter().filter(|p| p.engines.contains(&engine));
                lines.iter().map(|s| known().filter(|p| matches(&s.key, p)).collect()).collect()
            };
            let (l, r) = (side(left), side(right));
            for (i, a) in left.iter().enumerate() {
                for (j, b) in right.iter().enumerate() {
                    if (l[i].is_empty() && a.key != "-") || (r[j].is_empty() && b.key != "-") {
                        continue;
                    }
                    let rounds = l[i].len().div_ceil(right.len()).max(r[j].len().div_ceil(left.len())).max(1);
                    for round in 0..rounds {
                        let (p, q) = (turn(&l[i], j + round * right.len()), turn(&r[j], i + round * left.len()));
                        // Pairs an earlier engine has too are its own.
                        if ![p, q].iter().flatten().any(|p| p.engine == engine) && engine != Engine::PdfTeX {
                            continue;
                        }
                        out.push(pair(engine, join, (a, p), (b, q)));
                    }
                }
            }
        }
    }
    out
}

fn turn<'a>(members: &[&'a Prim], at: usize) -> Option<&'a Prim> {
    members.get(at % members.len().max(1)).copied()
}

fn pair(engine: Engine, join: &Context, (a, p): (&Side, Option<&Prim>), (b, q): (&Side, Option<&Prim>)) -> Case {
    let put = |text: &str, prim: Option<&Prim>| match prim {
        Some(prim) => spell(text, &format!("\\{}", prim.name), false),
        None => text.to_string(),
    };
    let (left, right) = (put(&a.text, p), put(&b.text, q).replace("%Q%", &put(&a.quantity, p)));
    let verdicts = [p, q].into_iter().flatten().map(|p| p.verdict);
    let exact = join.flags.contains_key("exact") && verdicts.clone().all(|v| v == Verdict::Exact);
    Case {
        engine,
        group: format!("{} {}", join.tag, if left.is_empty() { put(&a.quantity, p) } else { left.clone() }),
        tag: q.map_or_else(|| right.clone(), |q| format!("\\{}", q.name)).replace(' ', "\u{2423}"),
        verdict: if exact { Verdict::Exact } else { Verdict::Approximated },
        line: join.line.replace("%L%", &left).replace("%R%", &right),
        file: None,
        widen: false,
        outside: false,
        seeds: false,
        own: false,
    }
}

/// The pairs `adjacent.txt` counts in the installed kernels and packages: the second's probe with the first before it.
fn adjacent_cases(table: &[Prim]) -> Vec<Case> {
    let probes = probes();
    let find = |name: &str| table.iter().find(|p| p.name == name);
    let plain = |file: &str| Context { tag: file.into(), flags: BTreeMap::new(), line: "%B%".into(), file: None };
    let mut out = Vec::new();
    for fields in lines("adjacent.txt") {
        let mut words = fields[0].split(' ').skip(1);
        let (Some(first), Some(second)) = (words.next(), words.next()) else { panic!("two names in {fields:?}") };
        let (Some(p), Some(q)) = (find(first), find(second)) else { continue };
        let both = |e: &&Engine| p.engines.contains(e) && q.engines.contains(e);
        let Some(engine) = ENGINES.iter().find(both) else { continue };
        for body in bodies(&probes, q).into_iter().filter(|b| !b.starts_with("! ") && primitive_in(b).is_some()) {
            let body = spell(body, &format!("\\{first}\\{second}"), true);
            let mut case = case(q, &body, &plain(second)).expect("no operand asked for");
            // What the first makes of the second is no plain use of either.
            (case.engine, case.verdict) = (*engine, Verdict::Approximated);
            case.group = format!("adjacent \\{first}");
            out.push(case);
        }
    }
    out
}

/// One engine's cases in the order of its documents. Equal labels are numbered.
fn cases(engine: Engine) -> Vec<Case> {
    let table = table();
    let all = [single_cases(&table), combined_cases(&table), adjacent_cases(&table)];
    let mut seen: BTreeMap<(String, String), usize> = BTreeMap::new();
    let mut out: Vec<Case> = all.into_iter().flatten().filter(|c| c.engine == engine).collect();
    for case in &mut out {
        let n = seen.entry((case.group.clone(), case.tag.clone())).or_default();
        *n += 1;
        if *n > 1 {
            let _ = write!(case.tag, "#{n}");
        }
    }
    out
}

/// 64-bit FNV-1a over everything the engines read.
fn hash(cases: &[Case]) -> String {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    let parts = cases.iter().flat_map(|c| [&c.group, &c.tag, &c.line, c.file.as_ref().unwrap_or(&c.tag)]);
    for part in [PRELUDE, LUA_PRELUDE, FONTS, HOOKS, RESET, WITNESSES].into_iter().chain(parts.map(String::as_str)) {
        for byte in part.bytes().chain([0]) {
            hash = (hash ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3);
        }
    }
    format!("{hash:016x}")
}

// The documents.

/// Case `i`'s line. The engine's writes the answers out and shows, before the case, that the one before left no group,
/// conditional or paragraph open.
fn line(case: &Case, i: usize, written: bool) -> String {
    let mut payload = String::from(WITNESSES);
    if written {
        for slot in SLOTS {
            let _ = write!(payload, r"\immediate\write9{{Q{i}{slot}:\expandafter\detokenize\expandafter{{\{slot}}}}}");
        }
        // Last: before them it would stand where a case's `\afterassignment` takes a token.
        let _ = write!(payload, r"\immediate\write9{{Q{i}m:\meaning\zR}}");
    }
    let body = case.line.replace("%FILE%", &format!("zb{i} "));
    let body = if body.contains("%W%") { body.replace("%W%", &payload) } else { body + &payload };
    let guard = if written { guard(i) } else { String::new() };
    match case.own {
        true => format!("{HOOKS}{guard}{RESET}{body}%\n"),
        false => format!("{HOOKS}{guard}\\setbox254=\\vbox{{{RESET}{body}}}%\n"),
    }
}

/// `\noindent\par` sets TeX's error count back (tex.web § 1096), or a hundred errors end the run (§ 82). It comes behind
/// the levels: a `\par` a case let to `}` would close the group that case left open, and hide it.
fn guard(i: usize) -> String {
    let levels = format!(r"\immediate\write9{{Q{i}g:\the\currentgrouplevel,\the\currentiflevel,\zc}}");
    format!(r"\edef\zc{{\ifvmode V\else H\fi}}{levels}\setbox254=\vbox{{\noindent\par}}")
}

/// The batch with the lines `runs` picks, the others empty, so each case keeps its line in every document.
fn document(cases: &[Case], first: &str, written: bool, runs: impl Fn(usize) -> bool) -> String {
    let mut out = format!("{PRELUDE}{first}\n");
    for (i, case) in cases.iter().enumerate() {
        out += &if runs(i) { line(case, i, written) } else { "%\n".into() };
    }
    if written {
        out += &guard(cases.len());
    }
    // Reading the terminal in batch mode ends the engine at once. `\end` would run the output routine a case left, for
    // good where that never empties the page.
    out + r"\immediate\closeout9 " + if written { r"\batchmode\read-1 to\zR " } else { r"\end" } + "\n"
}

/// A fresh directory with the files the cases read. What a probe asks of a file does not depend on when it was made.
fn scratch(tag: &str, cases: &[Case]) -> PathBuf {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/compliance").join(tag);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a scratch directory");
    for entry in std::fs::read_dir(data().join("files")).expect("tests/compliance/files").flatten() {
        std::fs::copy(entry.path(), dir.join(entry.file_name())).expect("a copy");
    }
    let old = std::time::UNIX_EPOCH + std::time::Duration::from_secs(EPOCH);
    let probe = std::fs::File::options().append(true).open(dir.join("zprobe.tex")).expect("zprobe.tex");
    probe.set_modified(old).expect("a time");
    for (i, file) in cases.iter().enumerate().filter_map(|(i, c)| Some((i, c.file.as_ref()?))) {
        std::fs::write(dir.join(format!("zb{i}.tex")), format!("{file}%\n")).expect("a file");
    }
    dir
}

/// The clock of [`crate::support::config`].
const EPOCH: u64 = 1_767_268_800;

fn binary(engine: Engine) -> &'static str {
    match engine {
        Engine::XeTeX => "xetex",
        Engine::LuaTeX => "luatex",
        _ => "pdftex",
    }
}

/// The engine's own first `--version` line.
fn banner(engine: Engine) -> Option<String> {
    let out = std::process::Command::new(binary(engine)).arg("--version").output().ok()?;
    Some(String::from_utf8_lossy(&out.stdout).lines().next()?.to_string())
}

/// Removes what an earlier run left in the scratch directory: `zout.tex` and what its cases wrote.
fn remove_written(dir: &Path) {
    let files = data().join("files");
    for entry in std::fs::read_dir(dir).expect("the scratch directory").flatten() {
        let name = entry.file_name();
        let read = files.join(&name).exists() || name.to_string_lossy().starts_with("zb");
        if !read {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// What the engine wrote for each `Q⟨case⟩⟨slot⟩:`.
fn run_engine(
    engine: Engine,
    dir: &Path,
    seed: u32,
    cases: &[Case],
    runs: impl Fn(usize) -> bool,
) -> BTreeMap<String, String> {
    let set = if engine == Engine::PdfTeX { r"\pdfsetrandomseed" } else { r"\setrandomseed" };
    let lua = if engine == Engine::LuaTeX { LUA_PRELUDE } else { "" };
    std::fs::write(dir.join("zbatch.tex"), document(cases, &format!("{lua}{FONTS}{set}{seed} "), true, runs)).unwrap();
    remove_written(dir);
    let mut command = std::process::Command::new(binary(engine));
    command.arg("-ini").args((engine != Engine::LuaTeX).then_some("-etex"));
    command.args(["-interaction=batchmode", "zbatch.tex"]).current_dir(dir);
    command.env("SOURCE_DATE_EPOCH", EPOCH.to_string()).env("FORCE_SOURCE_DATE", "1").env("TZ", "UTC");
    // A run over its limit fails the test: how busy the machine is must not become an answer.
    let start = std::time::Instant::now();
    let late = || (start.elapsed().as_secs() > 60).then(|| "no end after a minute".to_string());
    // A font the probe lacks is not made: an answer must not depend on what a run leaves in the user's tree.
    command.env("MKTEXTFM", "0").env("MKTEXPK", "0").env("MKTEXMF", "0");
    let ran =
        satex::util::process::output_unless(&mut command, late).unwrap_or_else(|e| panic!("{}: {e}", dir.display()));
    // Ended by a signal (pdfTeX divides by zero on some input): not an answer of the engine.
    let crashed = ran.status.code().is_none();
    let out = std::fs::read(dir.join("zout.tex")).unwrap_or_default();
    // pdfTeX without a format writes ASCII, the others UTF-8.
    let text = String::from_utf8_lossy(&out);
    let answers = text.lines().filter_map(|l| l.strip_prefix('Q')?.split_once(':'));
    let mut answers: BTreeMap<String, String> = answers.map(|(k, v)| (k.into(), v.into())).collect();
    if crashed {
        answers.insert("crashed".into(), String::new());
    }
    answers
}

// The engines' answers.

/// One run's answer.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Answer {
    /// The slots, in the order of [`SLOTS`].
    Read([String; 4]),
    /// The run ended or swallowed the line.
    Stopped,
    /// Another run answers otherwise: a time, an address.
    Volatile,
}

#[derive(Clone, Default, PartialEq, Debug)]
struct Recorded {
    alone: bool,
    /// The distinct answers, one per seed at most.
    answers: BTreeSet<Answer>,
}

/// The text of a macro with a parameter text, from its `\meaning`. Reading it out by its use is an error of the read-out.
fn body(meaning: &str) -> Option<String> {
    let (parameters, body) = meaning.split_once("macro:")?.1.split_once("->")?;
    (!parameters.is_empty()).then(|| body.to_string())
}

fn answer(out: &BTreeMap<String, String>, i: usize) -> Answer {
    let slot = |s: &str| out.get(&format!("{i}{s}")).cloned();
    match SLOTS.map(slot) {
        [Some(r), Some(x), Some(y), Some(z)] => {
            Answer::Read([slot("m").as_deref().and_then(body).unwrap_or(r), x, y, z])
        }
        _ if out.contains_key("crashed") => Answer::Volatile,
        _ => Answer::Stopped,
    }
}

/// Runs one batch: the cases that leave it as they found it in one document, the others alone.
fn record_batch(engine: Engine, tag: &str, cases: &[Case]) -> Vec<Recorded> {
    let dir = scratch(tag, cases);
    // A file one case writes, `}.tex` for `\openout\relax}`, would answer a later one's `\openin`.
    let writes = |c: &Case| c.line.contains("openout");
    let mut shared: Vec<bool> = cases.iter().map(|c| !c.own && !writes(c)).collect();
    let mut from = 0;
    // Each round finds the first case after which the state is not the one before it. The last is over all that are left:
    // the document the answers are read from, where an early case may still stop a later one.
    loop {
        let live = |i: usize| i >= from && shared[i];
        let out = run_engine(engine, &dir, SEEDS[0], cases, live);
        let clean = |i: usize| out.get(&format!("{i}g")).is_some_and(|g| g == "0,0,V");
        let live: Vec<usize> = (0..cases.len()).filter(|i| live(*i)).collect();
        let next = |k: usize| live.get(k + 1).copied().unwrap_or(cases.len());
        let Some(k) = (0..live.len()).find(|k| !clean(next(*k))) else {
            if from == 0 {
                break;
            }
            from = 0;
            continue;
        };
        shared[live[k]] = false;
        from = live[k] + 1;
    }
    let mut out: Vec<Recorded> = shared.iter().map(|s| Recorded { alone: !s, answers: BTreeSet::new() }).collect();
    let mut read = |picked: &[usize]| {
        let seeds = if picked.iter().any(|i| cases[*i].seeds) { &SEEDS[..] } else { &SEEDS[..1] };
        for seed in seeds {
            let runs = [(); 2].map(|()| run_engine(engine, &dir, *seed, cases, |i| picked.contains(&i)));
            for i in picked {
                let [first, second] = [&runs[0], &runs[1]].map(|r| answer(r, *i));
                out[*i].answers.insert(if first == second { first } else { Answer::Volatile });
            }
        }
    };
    let (together, alone): (Vec<usize>, Vec<usize>) = (0..cases.len()).partition(|i| shared[*i]);
    read(&together);
    alone.iter().for_each(|i| read(&[*i]));
    let _ = std::fs::remove_dir_all(&dir);
    out
}

/// `work` on each of `0..n`, on as many threads as `threads`, the results in order.
fn parallel<T: Send>(n: usize, threads: usize, work: impl Fn(usize) -> T + Sync) -> Vec<T> {
    let next = AtomicUsize::new(0);
    let mut out: Vec<(usize, T)> = std::thread::scope(|scope| {
        let run = || {
            let mut mine = Vec::new();
            loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                if i >= n {
                    return mine;
                }
                mine.push((i, work(i)));
            }
        };
        let threads: Vec<_> = (0..threads.min(n)).map(|_| scope.spawn(run)).collect();
        threads.into_iter().flat_map(|t| t.join().expect("a batch")).collect()
    });
    out.sort_by_key(|(i, _)| *i);
    out.into_iter().map(|(_, t)| t).collect()
}

fn cores() -> usize {
    std::thread::available_parallelism().map_or(1, usize::from)
}

fn record(engine: Engine, cases: &[Case]) -> Vec<Recorded> {
    let batches: Vec<&[Case]> = cases.chunks(BATCH).collect();
    let run = |n: usize| record_batch(engine, &format!("record-{}-{n}", binary(engine)), batches[n]);
    parallel(batches.len(), cores(), run).into_iter().flatten().collect()
}

// The file the answers are kept in.

/// The witnesses a case that touches nothing leaves.
fn baseline(cases: &[Case], recorded: &[Recorded]) -> Vec<String> {
    let mut seen: BTreeMap<&[String], usize> = BTreeMap::new();
    for answer in recorded.iter().flat_map(|r| &r.answers) {
        if let Answer::Read(slots) = answer {
            *seen.entry(&slots[1..]).or_default() += 1;
        }
    }
    assert_eq!(cases.len(), recorded.len());
    seen.into_iter().max_by_key(|(_, n)| *n).map(|(w, _)| w.to_vec()).unwrap_or_default()
}

/// `=⟨\zR⟩`, then `⟨witness⟩.⟨field⟩=⟨value⟩` for what is not the baseline's.
fn write_answer(answer: &Answer, base: &[String]) -> String {
    let slots = match answer {
        Answer::Stopped => return "!".into(),
        Answer::Volatile => return "~".into(),
        Answer::Read(slots) => slots,
    };
    let mut out = format!("={}", slots[0]);
    for (n, (value, base)) in slots[1..].iter().zip(base).enumerate() {
        let (fields, old): (Vec<&str>, Vec<&str>) = (value.split(';').collect(), base.split(';').collect());
        if fields.len() == old.len() {
            for (k, (new, _)) in fields.iter().zip(old).enumerate().filter(|(_, (new, old))| *new != old) {
                let _ = write!(out, "\t{n}.{k}={new}");
            }
        } else {
            let _ = write!(out, "\t{n}={value}");
        }
    }
    out
}

fn read_answer(text: &str, base: &[String]) -> Answer {
    let mut parts = text.split('\t');
    let first = match parts.next().unwrap_or_default() {
        "!" => return Answer::Stopped,
        "~" => return Answer::Volatile,
        first => first.strip_prefix('=').expect("an answer").to_string(),
    };
    let mut slots = [first, base[0].clone(), base[1].clone(), base[2].clone()];
    for part in parts {
        let (at, value) = part.split_once('=').expect("a field");
        let (slot, field) = at.split_once('.').map_or((at, None), |(s, f)| (s, Some(f)));
        let slot = &mut slots[1 + slot.parse::<usize>().expect("a witness")];
        *slot = match field.map(|f| f.parse::<usize>().expect("a field")) {
            None => value.to_string(),
            Some(k) => {
                slot.split(';').enumerate().map(|(i, v)| if i == k { value } else { v }).collect::<Vec<_>>().join(";")
            }
        };
    }
    Answer::Read(slots)
}

/// The file: its engine and cases, then per group `:⟨answered cases⟩ TAB ⟨group⟩`, `+⟨tags that ran alone⟩`, and `⟨tags⟩ TAB ⟨answer⟩`,
/// where `*` is every tag not named.
fn write_answers(banner: &str, cases: &[Case], recorded: &[Recorded]) -> String {
    let base = baseline(cases, recorded);
    let mut out = format!("% {banner}\n% cases {}\n% renew with {RENEW}\n{}\n", hash(cases), base.join("\t"));
    let mut groups: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (i, case) in cases.iter().enumerate() {
        groups.entry(&case.group).or_default().push(i);
    }
    for (group, members) in groups {
        // The count is what the wiki's primitive coverage shows.
        let read = |i: &&usize| recorded[**i].answers.iter().any(|a| matches!(a, Answer::Read(_)));
        let _ = writeln!(out, ":{}\t{group}", members.iter().filter(read).count());
        let alone: Vec<&str> = members.iter().filter(|i| recorded[**i].alone).map(|i| cases[*i].tag.as_str()).collect();
        if !alone.is_empty() {
            let _ = writeln!(out, "+{}", alone.join(" "));
        }
        let mut by: BTreeMap<String, Vec<&str>> = BTreeMap::new();
        for i in &members {
            for answer in &recorded[*i].answers {
                by.entry(write_answer(answer, &base)).or_default().push(&cases[*i].tag);
            }
        }
        // A case with an answer per seed is named at each.
        let single = |tags: &[&str]| tags.iter().all(|t| by.values().filter(|v| v.contains(t)).count() == 1);
        let most = by.iter().filter(|(_, tags)| tags.len() > 1 && single(tags)).max_by_key(|(_, tags)| tags.len());
        let most = most.map(|(answer, _)| answer.clone());
        for (answer, tags) in &by {
            let tags = if most.as_ref() == Some(answer) { "*".into() } else { tags.join(" ") };
            let _ = writeln!(out, "{tags}\t{answer}");
        }
    }
    out
}

/// The stored answers of `cases`, which the file has to be about.
fn read_answers(engine: Engine, cases: &[Case]) -> Vec<Recorded> {
    let file = format!("answers/{}.txt", binary(engine));
    let text = text(&file);
    let stale = !text.lines().nth(1).is_some_and(|l| l == format!("% cases {}", hash(cases)));
    assert!(!stale, "{file} answers other cases than the ones here: renew it with\n  {RENEW}");
    let base: Vec<String> = text.lines().nth(3).unwrap_or_default().split('\t').map(str::to_string).collect();
    let mut groups: BTreeMap<&str, (BTreeSet<&str>, Vec<(&str, Answer)>)> = BTreeMap::new();
    let mut group = "";
    for line in text.lines().skip(4) {
        if let Some(head) = line.strip_prefix(':') {
            group = head.split_once('\t').expect("a count and a group").1;
        } else if let Some(alone) = line.strip_prefix('+') {
            groups.entry(group).or_default().0.extend(alone.split(' '));
        } else {
            let (tags, answer) = line.split_once('\t').expect("tags and an answer");
            let answer = read_answer(answer, &base);
            groups.entry(group).or_default().1.extend(tags.split(' ').map(|t| (t, answer.clone())));
        }
    }
    let recorded = |case: &Case| {
        let (alone, answers) = &groups[case.group.as_str()];
        let of = |tag: &str| answers.iter().filter(|(t, _)| *t == tag).map(|(_, a)| a.clone()).collect::<BTreeSet<_>>();
        let named = of(&case.tag);
        Recorded { alone: alone.contains(case.tag.as_str()), answers: if named.is_empty() { of("*") } else { named } }
    };
    cases.iter().map(recorded).collect()
}

// satex's answers.

/// satex as the engines are started: INITEX, batch mode, DVI, no format, and no TeX installation.
fn satex_config(engine: Engine) -> Config {
    Config {
        engine: Some(engine),
        kernel: Some(satex::plugins::Kernel::None),
        output: Some(satex::plugins::Output::Dvi),
        interaction: Interaction::Batchmode,
        load: Load { packages: false, classes: false, format: false, ..Default::default() },
        texmf: Texmf { kpsewhich: false, ..Default::default() },
        ..crate::support::config()
    }
}

/// A text satex gave a slot: its spelling, whether it is certain, its tokens.
type Given = (String, bool, Vec<satex::engine::tex::Token>);

/// Every text satex gave a slot, by line.
fn given(analysis: &Analysis, main: &Path) -> BTreeMap<(u32, &'static str), Vec<Given>> {
    let slot_of = |name| SLOTS.iter().copied().find(|s| *s == analysis.interner.name(name));
    // Line 1 is the prelude, and `zb⟨case⟩.tex` is what the case's line reads.
    let line = |span: satex::engine::tex::Span| {
        let path = analysis.files.get(usize::from(span.file)).map(|f| Path::new(&f.path)).filter(|p| *p != main);
        let Some(path) = path else { return Some(span.line) };
        Some(path.file_stem()?.to_str()?.strip_prefix("zb")?.parse::<u32>().ok()? + 2)
    };
    let defs = || analysis.facts.defs.iter().filter_map(|d| Some((slot_of(d.name)?, line(d.span)?, d)));
    // The engine reads a slot where the witnesses are: one made deeper was taken back when its group ended.
    let mut depth: BTreeMap<u32, u16> = BTreeMap::new();
    depth.extend(defs().filter(|(slot, _, d)| *slot != "zR" && d.mac.is_some()).map(|(_, line, d)| (line, d.depth)));
    let mut out: BTreeMap<(u32, &'static str), Vec<Given>> = BTreeMap::new();
    for (slot, line, def) in defs() {
        // The reset `\let`s the slots away, so only a macro counts.
        let Some(mac) = &def.mac else { continue };
        if !def.global && depth.get(&line).is_some_and(|d| *d < def.depth) {
            continue;
        }
        let tokens = mac.replacement_text.to_vec();
        let text = satex_oracle::written(&tokens, analysis);
        let known = def.certain && tokens.iter().all(|t| satex_oracle::known(t, analysis));
        out.entry((line, slot)).or_default().push((text, known, tokens));
    }
    out
}

/// Without what a `\write` changes: spaces, and `##`.
fn normal(text: &str) -> String {
    text.replace("##", "#").split_whitespace().collect()
}

/// What satex got wrong in one slot of a case, `None` for nothing.
fn compare(case: &Case, slot: &str, engine: &str, satex: Option<&Vec<Given>>, analysis: &Analysis) -> Option<String> {
    let Some(given) = satex else {
        // Neither has a macro: the slot is still what the reset left.
        let left = engine.trim() == "\\relax" || engine.trim() == format!("\\{slot}");
        return (!left).then(|| format!("satex never sets it, the engine gives {:?}", normal(engine)));
    };
    let got = || given.iter().map(|(t, sure, _)| normal(t) + if *sure { "" } else { " (unsure)" }).collect::<Vec<_>>();
    let unsure = given.iter().any(|(_, sure, _)| !sure);
    // Some path's text, read with what its unknown parts stand for, spells the engine's.
    if !given.iter().any(|(_, _, tokens)| satex_oracle::covers_text(tokens, analysis, engine)) {
        let how = if unsure { "UNCOVERED" } else { "WRONG" };
        return Some(format!("{how}: satex gives {:?}, the engine {:?}", got(), normal(engine)));
    }
    (unsure && case.verdict == Verdict::Exact && !case.widen)
        .then(|| format!("UNSURE though exact: satex gives {:?}, the engine {:?}", got(), normal(engine)))
}

/// What one document's cases disagree on: the case, and what.
fn check(engine: Engine, dir: &Path, cases: &[Case], recorded: &[Recorded], picked: &[usize]) -> Vec<(usize, String)> {
    let main = dir.join("zbatch.tex");
    let source = document(cases, FONTS, false, |i| picked.contains(&i));
    std::fs::write(&main, &source).expect("a document");
    let analysis = Machine::analyze(&source, Some(&main), &satex_config(engine));
    let given = given(&analysis, &main);
    let mut out = Vec::new();
    for i in picked {
        let case = &cases[*i];
        // Line 1 is the prelude.
        let line = u32::try_from(*i).expect("a small batch") + 2;
        for answer in &recorded[*i].answers {
            let Answer::Read(slots) = answer else { continue };
            for (slot, engine) in SLOTS.iter().zip(slots).filter(|(s, _)| **s != "zR" || !case.outside) {
                let wrong = compare(case, slot, engine, given.get(&(line, *slot)), &analysis);
                out.extend(wrong.map(|w| (*i, format!("\\{slot} {w}"))));
            }
        }
    }
    out
}

/// A batch's disagreements. One in the shared document is asked again alone: a precision lost to an earlier case is no
/// failure, a certain wrong answer is one either way.
fn check_batch(engine: Engine, tag: &str, cases: &[Case], recorded: &[Recorded]) -> Vec<(usize, String)> {
    let dir = scratch(tag, cases);
    let run = |i: &usize| recorded[*i].answers.iter().any(|a| matches!(a, Answer::Read(_)));
    let (alone, shared): (Vec<usize>, Vec<usize>) = (0..cases.len()).filter(run).partition(|i| recorded[*i].alone);
    let mut out = Vec::new();
    let together = check(engine, &dir, cases, recorded, &shared);
    for i in together.iter().map(|(i, _)| *i).collect::<BTreeSet<_>>() {
        let again = check(engine, &dir, cases, recorded, &[i]);
        let leaked = together.iter().filter(|(k, w)| *k == i && w.contains("WRONG") && again.is_empty());
        let leaked: Vec<_> = leaked.map(|(_, w)| (i, format!("{w}, after an earlier case"))).collect();
        out.extend(again.into_iter().chain(leaked));
    }
    alone.iter().for_each(|i| out.extend(check(engine, &dir, cases, recorded, &[*i])));
    let _ = std::fs::remove_dir_all(&dir);
    out
}

/// The disagreements, those of one context and slot together.
fn report(engine: Engine, cases: &[Case], wrong: Vec<(usize, String)>, checked: usize) -> Vec<String> {
    println!("{}: {checked} cases, {} disagree", binary(engine), wrong.len());
    let mut by: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (i, what) in wrong {
        let case = &cases[i];
        let signature = format!("{} {}", case.tag, what.split(' ').take(2).collect::<Vec<_>>().join(" "));
        let file = case.file.as_ref().map(|f| format!("\n      file: {f}")).unwrap_or_default();
        by.entry(signature)
            .or_default()
            .push(format!("{} {}\n      {}{file}\n      {what}", case.group, case.tag, case.line));
    }
    let examples = |(signature, all): (&String, &Vec<String>)| {
        let shown = if std::env::var_os("SATEX_COMPLIANCE_ALL").is_some() { all.len() } else { 3 };
        format!("{}x {signature}\n   {}", all.len(), all.iter().take(shown).cloned().collect::<Vec<_>>().join("\n   "))
    };
    by.iter().map(|group| format!("{}: {}", binary(engine), examples(group))).collect()
}

/// Part `k` of the batches of `cases`, as ranges of them.
fn batches(cases: &[Case], k: usize) -> Vec<Range<usize>> {
    let ranges = (0..cases.len()).step_by(BATCH).map(|at| at..(at + BATCH).min(cases.len()));
    crate::part(ranges, k).collect()
}

/// Part `k` of every engine's cases, against the stored answers. satex answers as the engine installed, so where that is
/// another release than the stored one, a batch that disagrees is asked of it.
fn answers_match(k: usize) {
    let mut failed = Vec::new();
    for engine in ENGINES {
        let cases = cases(engine);
        let recorded = read_answers(engine, &cases);
        let stored = text(&format!("answers/{}.txt", binary(engine)));
        let other = banner(engine).is_some_and(|b| stored.lines().next() != Some(&format!("% {b}")));
        let batches = batches(&cases, k);
        let wrong = parallel(batches.len(), (cores() / crate::PARTS).max(1), |n| {
            let range = batches[n].clone();
            let at = range.start;
            let tag = format!("{}-{}", binary(engine), at / BATCH);
            let mut found = check_batch(engine, &tag, &cases[range.clone()], &recorded[range.clone()]);
            if other && !found.is_empty() {
                let cases = &cases[range];
                found = check_batch(engine, &tag, cases, &record_batch(engine, &tag, cases));
            }
            found.into_iter().map(|(i, w)| (at + i, w)).collect::<Vec<_>>()
        });
        failed.extend(report(engine, &cases, wrong.into_iter().flatten().collect(), batches.len() * BATCH));
    }
    assert!(failed.is_empty(), "{}", failed.join("\n"));
}

parts! {
    /// Every primitive in every context, every kind of writer before every kind of reader, every pair packages use:
    /// satex's certain answers are the engine's, its uncertain ones contain them. No TeX is needed.
    satex_answers_as_the_engines_did => answers_match
}

/// Writes `engine`'s answers to every case.
fn renew(engine: Engine) {
    let Some(banner) = banner(engine) else { return };
    let cases = cases(engine);
    let answers = write_answers(&banner, &cases, &record(engine, &cases));
    std::fs::create_dir_all(data().join("answers")).expect("a directory");
    std::fs::write(data().join(format!("answers/{}.txt", binary(engine))), answers).expect("the answers");
}

/// Part `k` of every engine's cases, asked of the installed engine. `SATEX_COMPLIANCE=record` writes the files.
fn engines_answer(k: usize) {
    if std::env::var("SATEX_COMPLIANCE").is_ok_and(|v| v == "record") {
        // one part writes: a file holds every case
        if k == 0 {
            ENGINES.into_iter().for_each(renew);
        }
        return;
    }
    let required = std::env::var("SATEX_COMPLIANCE").is_ok_and(|v| v == "required");
    for engine in ENGINES {
        let banner = banner(engine);
        let stored = text(&format!("answers/{}.txt", binary(engine)));
        let of_stored = banner.as_ref().is_some_and(|b| stored.lines().next() == Some(&format!("% {b}")));
        let found = banner.as_deref().unwrap_or("not installed");
        assert!(of_stored || !required, "{}: {found}, not the release the answers are stored for", binary(engine));
        let Some(banner) = banner else { continue };
        let cases = cases(engine);
        let batches = batches(&cases, k);
        let threads = (cores() / crate::PARTS).max(1);
        let recorded = parallel(batches.len(), threads, |n| {
            let tag = format!("record-{}-{}", binary(engine), batches[n].start);
            record_batch(engine, &tag, &cases[batches[n].clone()])
        });
        let file = data().join(format!("answers/{}.txt", binary(engine)));
        if of_stored {
            // the other parts' cases as stored, so the whole file is written again
            let mut now = read_answers(engine, &cases);
            for (i, mut fresh) in batches.iter().cloned().flatten().zip(recorded.into_iter().flatten()) {
                // a time may be the same in both runs by chance
                if now[i].answers.contains(&Answer::Volatile) {
                    fresh.answers = std::mem::take(&mut now[i].answers);
                }
                now[i] = fresh;
            }
            let now = write_answers(&banner, &cases, &now);
            let differs = stored.lines().zip(now.lines()).filter(|(a, b)| a != b).take(10);
            let differs: Vec<String> = differs.map(|(a, b)| format!("-{a}\n+{b}")).collect();
            assert!(stored == now, "{}: renew with\n  {RENEW}\n{}", file.display(), differs.join("\n"));
        } else {
            let wrong = parallel(batches.len(), threads, |n| {
                let range = batches[n].clone();
                let tag = format!("live-{}-{}", binary(engine), range.start);
                let found = check_batch(engine, &tag, &cases[range.clone()], &recorded[n]);
                found.into_iter().map(|(i, w)| (range.start + i, w)).collect::<Vec<_>>()
            });
            let checked = batches.iter().map(ExactSizeIterator::len).sum();
            report(engine, &cases, wrong.into_iter().flatten().collect(), checked);
        }
    }
}

parts! {
    /// The stored answers are the installed engine's. Another version of the engine is compared with satex on its own
    /// answers instead; CI's job `answers` sets `SATEX_COMPLIANCE=required`, which fails on any other version.
    the_stored_answers_are_the_engines => engines_answer
}

/// A primitive has a probe or a reason why none can be, and one satex calls exact is compared by equality at least
/// once, on an answer the engine gave.
#[test]
fn every_primitive_is_probed_or_says_why_not() {
    let probes = probes();
    let mut open = Vec::new();
    for prim in table() {
        let bodies = bodies(&probes, &prim);
        if bodies.is_empty() {
            open.push(format!("\\{} ({}): no line of probes.txt", prim.name, prim.kind));
        }
    }
    for engine in ENGINES {
        let cases = cases(engine);
        let recorded = read_answers(engine, &cases);
        let mut equal: BTreeSet<&str> = BTreeSet::new();
        for (case, recorded) in cases.iter().zip(&recorded) {
            let read = recorded.answers.iter().all(|a| matches!(a, Answer::Read(_)));
            // The meaning alone says nothing of what the primitive does.
            if read && !case.widen && !case.outside && case.verdict == Verdict::Exact && case.tag != "meaning" {
                equal.insert(&case.group);
            }
        }
        for prim in table().iter().filter(|p| p.engine == engine && p.verdict == Verdict::Exact) {
            let excused = bodies(&probes, prim).iter().any(|b| b.starts_with("! "));
            if !excused && !equal.contains(format!("\\{}", prim.name).as_str()) {
                open.push(format!("\\{} ({}): exact, and no case tests it for equality", prim.name, prim.kind));
            }
        }
    }
    assert!(open.is_empty(), "{}", open.join("\n"));
}

/// `\end` ends the run (tex.web § 1054), so no answer can come from after it: nothing is read behind it whether the page
/// is empty, must ship out first, or a group is open. Inside a box it is an error, and the run goes on.
#[test]
fn end_stops_the_run() {
    let ends = [("", true), ("\\hbox{}", true), ("\\begingroup", true), ("\\setbox1=\\vbox{", false)];
    let table = table();
    for (prim, (before, stops)) in
        table.iter().filter(|p| p.primitive == Primitive::End).flat_map(|p| ends.map(|e| (p, e)))
    {
        let source = format!("{PRELUDE}\n\\def\\zR{{A}}{before}\\{}\n\\def\\zR{{B}}\n", prim.name);
        let analysis = Machine::analyze(&source, None, &satex_config(prim.engine));
        let slots = analysis.facts.defs.iter().filter(|d| analysis.interner.name(d.name) == "zR");
        let lines: Vec<u32> = slots.map(|d| d.span.line).collect();
        assert_eq!(lines, if stops { vec![2] } else { vec![2, 3] }, "\\{} after {before:?}", prim.name);
    }
}
