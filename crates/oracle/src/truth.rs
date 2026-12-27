//! What TeX says about a mutant, recorded once per document (`tests/mutants/truth/AREA/NAME.tsv`), so the test needs no
//! TeX; the ledger of known failures; and the documents that mark their own faults (`%^ CODE words`).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use super::mutant::*;
use super::mutate::{Base, Claim, Corpus, Fresh, Op, Site, Skips, Swept, sites, write};
use crate::project::config::Config;

/// What TeX's last run said.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Tex {
    Ok,
    /// The first error, and how many follow.
    Error {
        file: String,
        line: u32,
        text: String,
        more: usize,
    },
    /// No error, but warnings of what is not defined, or twice.
    Warned(Vec<String>),
}

/// One recorded mutant.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub op: String,
    pub file: String,
    pub line: u32,
    pub col: u32,
    pub old: String,
    pub new: String,
    pub tex: Tex,
    /// Whether the page's text is the base's; `None` without a page.
    pub same: Option<bool>,
    /// TeX contradicts the operator here: no test site.
    pub refuted: bool,
}

/// A document's rows, valid for the files and operators they were recorded with.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Truth {
    pub hash: u64,
    pub engine: String,
    pub ops: BTreeMap<String, u32>,
    pub rows: Vec<Row>,
}

/// The hash of a document's files, engine and number of runs.
pub fn hash(doc: &Doc) -> u64 {
    let mut digest = crate::util::digest::Digest::new();
    digest.put(&(&doc.files, &doc.engine, doc.runs));
    digest.0
}

pub fn path(root: &Path, id: &str) -> PathBuf {
    root.join("tests/mutants/truth").join(format!("{id}.tsv"))
}

fn escape(text: &str) -> String {
    text.replace('\\', "\\\\").replace('\n', "\\n").replace('\t', "\\t")
}

fn unescape(text: &str) -> String {
    let (mut out, mut chars) = (String::new(), text.chars());
    while let Some(c) = chars.next() {
        out.push(match c {
            '\\' => match chars.next() {
                Some('n') => '\n',
                Some('t') => '\t',
                other => other.unwrap_or('\\'),
            },
            c => c,
        });
    }
    out
}

impl Tex {
    fn render(&self) -> String {
        match self {
            Tex::Ok => "ok".into(),
            Tex::Error { file, line, text, more } => format!("E {file}:{line} +{more} {text}"),
            Tex::Warned(what) => format!("W {}", what.join(" | ")),
        }
    }

    fn parse(text: &str) -> Option<Tex> {
        if text == "ok" {
            return Some(Tex::Ok);
        }
        if let Some(what) = text.strip_prefix("W ") {
            return Some(Tex::Warned(what.split(" | ").map(str::to_string).collect()));
        }
        let mut parts = text.strip_prefix("E ")?.splitn(3, ' ');
        let (file, line) = parts.next()?.rsplit_once(':')?;
        let more = parts.next()?.strip_prefix('+')?.parse().ok()?;
        let text = parts.next().unwrap_or_default().to_string();
        Some(Tex::Error { file: file.into(), line: line.parse().ok()?, text, more })
    }
}

impl Truth {
    pub fn render(&self) -> String {
        let ops: Vec<String> = self.ops.iter().map(|(op, v)| format!("{op}={v:08x}")).collect();
        let mut out = format!("# {:016x}\t{}\n# {}\n", self.hash, self.engine, ops.join(" "));
        for r in &self.rows {
            let page = match (r.refuted, r.same) {
                (true, _) => "!claim",
                (_, Some(true)) => "same",
                (_, Some(false)) => "differs",
                (_, None) => "none",
            };
            let (old, new) = (escape(&r.old), escape(&r.new));
            out += &format!(
                "{}\t{}:{}:{}\t{old}\t{new}\t{}\t{page}\n",
                r.op,
                r.file,
                r.line,
                r.col,
                escape(&r.tex.render())
            );
        }
        out
    }

    pub fn parse(text: &str) -> Option<Truth> {
        let mut lines = text.lines();
        let (hash, engine) = lines.next()?.strip_prefix("# ")?.split_once('\t')?;
        let ops = lines.next()?.strip_prefix("# ")?.split(' ');
        let ops = ops
            .filter_map(|o| o.split_once('='))
            .filter_map(|(o, v)| Some((o.into(), u32::from_str_radix(v, 16).ok()?)));
        let row = |l: &str| {
            let [op, at, old, new, tex, page] = l.split('\t').collect::<Vec<_>>().try_into().ok()?;
            let mut at = at.rsplitn(3, ':');
            let (col, line) = (at.next()?.parse().ok()?, at.next()?.parse().ok()?);
            Some(Row {
                op: op.into(),
                file: at.next()?.into(),
                line,
                col,
                old: unescape(old),
                new: unescape(new),
                tex: Tex::parse(&unescape(tex))?,
                same: ["same", "differs"].contains(&page).then_some(page == "same"),
                refuted: page == "!claim",
            })
        };
        Some(Truth {
            hash: u64::from_str_radix(hash, 16).ok()?,
            engine: engine.into(),
            ops: ops.collect(),
            rows: lines.map(row).collect::<Option<_>>()?,
        })
    }

    pub fn read(path: &Path) -> Option<Truth> {
        Truth::parse(&std::fs::read_to_string(path).ok()?)
    }

    /// The row of `m`, which must make the same edit.
    pub fn row(&self, m: &Mutant) -> Option<usize> {
        let (old, new) = shown(m);
        self.rows.iter().position(|r| {
            (&r.op, &r.file, r.line, r.col) == (&m.op, &m.file, m.line, m.col)
                && (r.old.as_str(), r.new.as_str()) == (old, new)
        })
    }
}

/// The edit a row shows: the first in the text.
fn shown(m: &Mutant) -> (&str, &str) {
    m.edits.last().map_or(("", ""), |e| (&e.old, &e.new))
}

// ---- the documents ----

/// `%! NAME: value`.
fn head<'t>(text: &'t str, name: &str) -> Option<&'t str> {
    text.lines().find_map(|l| l.strip_prefix("%!")?.trim_start().strip_prefix(name)?.strip_prefix(':')).map(str::trim)
}

/// The document at `main`, with the files beside it that its head line lists, or without one those it names.
pub fn document(main: &Path, id: String) -> Option<Doc> {
    let (dir, name) = (crate::project::paths::dir_of(main), main.file_name()?.to_str()?.to_string());
    let text = std::fs::read_to_string(main).ok()?;
    let mut files = Files::from([(name.clone(), text.clone())]);
    let listed = head(&text, "files").map(|l| l.split_whitespace().map(str::to_string).collect::<Vec<_>>());
    let beside = || {
        let mut names: Vec<String> = std::fs::read_dir(&dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|f| f.file_name().into_string().ok())
            .collect();
        names.retain(|n| {
            let (stem, ext) = n.rsplit_once('.').unwrap_or((n.as_str(), ""));
            *n != name && ["tex", "bib", "sty", "cls"].contains(&ext) && text.contains(&format!("{{{stem}}}"))
        });
        names
    };
    for f in listed.unwrap_or_else(beside) {
        files.insert(f.clone(), std::fs::read_to_string(dir.join(&f)).ok()?);
    }
    let engine = head(&text, "engine").unwrap_or("pdflatex").to_string();
    let runs = head(&text, "runs").and_then(|r| r.parse().ok()).unwrap_or(2);
    Some(Doc { id, main: name, files, engine, runs })
}

/// `.tex` files below `dir`, sorted.
fn sources(dir: &Path) -> Vec<PathBuf> {
    let walk = walkdir::WalkDir::new(dir).sort_by_file_name().into_iter().flatten().map(|e| e.into_path());
    walk.filter(|p| p.extension().is_some_and(|e| e == "tex")).collect()
}

/// The clean documents of a checkout: `tests/truth/AREA/NAME.fixed.tex`, the site's examples and the samples.
pub fn documents(root: &Path) -> Vec<Doc> {
    let mut out = Vec::new();
    for (dir, area) in [("tests/truth", ""), ("doc/site/examples", "examples/"), ("samples", "samples/")] {
        let dir = root.join(dir);
        for path in sources(&dir) {
            let name = path.strip_prefix(&dir).unwrap_or(&path).to_string_lossy().replace('\\', "/");
            let Some(name) =
                (if area.is_empty() { name.strip_suffix(".fixed.tex") } else { name.strip_suffix(".tex") })
            else {
                continue;
            };
            let whole = |d: &Doc| d.files[&d.main].contains("\\documentclass");
            out.extend(document(&path, format!("{area}{name}")).filter(whole));
        }
    }
    out
}

// ---- TeX ----

/// Seconds a run of TeX may take: a mutant may loop.
const PATIENCE: Duration = Duration::from_secs(60);

fn run(dir: &Path, program: &str, args: &[&str]) -> Option<Vec<u8>> {
    let until = Instant::now() + PATIENCE;
    let mut command = Command::new(program);
    // one line of the log per message
    command
        .args(args)
        .current_dir(dir)
        .env("max_print_line", "2000")
        .env("error_line", "254")
        .env("half_error_line", "238");
    crate::util::process::output_unless(&mut command, || (Instant::now() > until).then(|| "too long".to_string()))
        .ok()
        .map(|o| o.stdout)
}

/// The files TeX reads back: a run that leaves them alone is the last.
const KEPT: [&str; 6] = ["aux", "toc", "lof", "lot", "out", "bbl"];

fn kept(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|f| f.path()).collect();
    files.retain(|p| p.extension().and_then(|e| e.to_str()).is_some_and(|e| KEPT.contains(&e)));
    files.sort();
    files.into_iter().map(|p| (p.clone(), std::fs::read(p).unwrap_or_default())).collect()
}

/// What `doc`'s engine says about `files` in `dir` (with what an earlier run left there), and the page's text.
fn tex(doc: &Doc, dir: &Path) -> Option<(Tex, String)> {
    let job = doc.main.strip_suffix(".tex")?;
    let engine =
        ["pdflatex", "xelatex", "lualatex", "pdftex", "xetex", "luatex", "tex"].iter().find(|e| **e == doc.engine)?;
    let _ = std::fs::remove_file(dir.join(format!("{job}.pdf")));
    for _ in 0..doc.runs.max(1) {
        let before = kept(dir);
        run(dir, engine, &["-interaction=nonstopmode", "-file-line-error", "-no-shell-escape", &doc.main]);
        if std::fs::read_to_string(dir.join(format!("{job}.aux"))).is_ok_and(|a| a.contains("\\bibdata")) {
            run(dir, "bibtex", &[job]);
        } else if dir.join(format!("{job}.bcf")).exists() {
            run(dir, "biber", &[job]);
        }
        if kept(dir) == before {
            break;
        }
    }
    let log = std::fs::read(dir.join(format!("{job}.log"))).ok()?;
    let text = run(dir, "pdftotext", &[&format!("{job}.pdf"), "-"]).unwrap_or_default();
    Some((read_log(&String::from_utf8_lossy(&log), &doc.main), String::from_utf8_lossy(&text).into_owned()))
}

/// The errors and the warnings of a log written with `-file-line-error`.
pub fn read_log(log: &str, main: &str) -> Tex {
    let error = |l: &str| {
        let mut parts = l.splitn(3, ':');
        let (file, line, text) = (parts.next()?, parts.next()?, parts.next()?);
        let named = !file.is_empty() && !file.contains(' ');
        named.then(|| {
            Some((file.trim_start_matches("./").to_string(), line.parse::<u32>().ok()?, text.trim().to_string()))
        })?
    };
    let mut errors: Vec<_> = log.lines().filter_map(error).collect();
    let fatal = |l: &&str| l.starts_with("! Emergency stop") || l.starts_with("!") && l.contains("Fatal error");
    errors.extend(log.lines().filter(fatal).map(|l| (main.to_string(), 0, l.trim_start_matches("! ").to_string())));
    // a file that is missing is asked for, not raised: only the stop after it has a place
    if let (Some(first), Some(asked)) = (errors.first_mut(), log.lines().find(|l| l.starts_with("! LaTeX Error: File")))
    {
        first.2 = asked.trim_start_matches("! ").to_string();
    }
    if let Some((file, line, text)) = errors.first().cloned() {
        return Tex::Error { file, line, text, more: errors.len() - 1 };
    }
    let mut warned: Vec<String> = Vec::new();
    for l in log.lines() {
        let quoted = || Some(l.split_once(['`', '\''])?.1.split(['\'', '`']).next()?.to_string());
        let what = match l {
            _ if l.contains("Warning: Reference ") => "Reference",
            _ if l.contains("Warning: Citation ") => "Citation",
            _ if l.contains("Warning: Label ") && l.contains("multiply defined") => "Label",
            _ if l.contains("\\end occurred inside a group") => "open group",
            _ => continue,
        };
        let said = quoted().map_or(what.to_string(), |k| format!("{what} {k}"));
        if !warned.contains(&said) {
            warned.push(said);
        }
    }
    if warned.is_empty() { Tex::Ok } else { Tex::Warned(warned) }
}

/// Whether TeX's word agrees with the operator's claim.
fn holds(claim: &Claim, tex: &Tex, same: Option<bool>) -> bool {
    match (claim, tex) {
        (Claim::Any, _) => true,
        (Claim::Error(texts), Tex::Error { text, .. }) => texts.all().iter().any(|t| text.contains(t.as_str())),
        (Claim::Warning(w), Tex::Warned(all)) => all.iter().any(|a| a.contains(w.as_str())),
        (Claim::Silent, t) => !matches!(t, Tex::Error { .. }),
        (Claim::Same, t) => *t == Tex::Ok && same == Some(true),
        _ => false,
    }
}

// ---- commands ----

/// The settings of a run whose end no clock decides.
pub fn settings(dir: &Path) -> Config {
    let mut cfg = Config::discover(dir);
    cfg.limits.seconds = 0;
    cfg.cache.document = false;
    cfg
}

/// Records every mutant of `doc`, or says why it is no clean document.
fn record(
    doc: &Doc,
    ops: &[Op],
    work: &Path,
    jobs: usize,
    skips: &mut Skips,
) -> Result<(Truth, Vec<(Site, Row)>), String> {
    let dir = work.join("base");
    let run = Fresh::new(doc, &dir, settings(&dir)).map_err(|e| e.to_string())?;
    let said: Vec<String> = (run.base().found.iter().filter(|f| ["error", "warning"].contains(&f.severity.as_str())))
        .map(|f| format!("{}:{}: {} {}", f.file, f.line, f.code, f.message))
        .collect();
    if !said.is_empty() {
        return Err(format!("not clean for SaTeX: {}", said.join(", ")));
    }
    let clean = tex(doc, &dir).ok_or("the engine did not run")?;
    if clean.0 != Tex::Ok {
        return Err(format!("not clean for TeX: {}", clean.0.render()));
    }
    let base = Base::new(doc, &run.analysis);
    let all: Vec<Site> = ops.iter().flat_map(|op| sites(&base, op, skips)).collect();
    let left = kept(&dir);
    let numbered: Vec<(usize, &Site)> = all.iter().enumerate().collect();
    let said = crate::util::parallel(jobs, &numbered, |(i, site)| {
        let dir = work.join(format!("m{i}"));
        let (m, files) = (&site.mutant, apply(&doc.files, &site.mutant.edits));
        write(&dir, &files).ok()?;
        left.iter().try_for_each(|(p, bytes)| std::fs::write(dir.join(p.file_name()?), bytes).ok())?;
        let said = tex(doc, &dir);
        let _ = std::fs::remove_dir_all(&dir);
        let (tex, text) = said?;
        let (old, new) = shown(m);
        let same = (!text.is_empty()).then_some(text == clean.1);
        let op = ops.iter().find(|o| o.id == m.op)?;
        let refuted = !holds(&op.tex, &tex, same);
        let (op, file) = (m.op.clone(), m.file.clone());
        Some(Row { op, file, line: m.line, col: m.col, old: old.into(), new: new.into(), tex, same, refuted })
    });
    let rows: Vec<Row> = said.into_iter().collect::<Option<_>>().ok_or("a mutant's engine did not run")?;
    let both = all.into_iter().zip(rows.iter().cloned()).collect();
    let ops = ops.iter().map(|o| (o.id.clone(), o.v)).collect();
    Ok((Truth { hash: hash(doc), engine: doc.engine.clone(), ops, rows }, both))
}

/// `satex-oracle --mutants record|verify|run [--jobs N] [--work DIR] [--share N[/SEED]] [--op ID]… [DOC…] [OP@[FILE:]LINE:COL…]`.
///
/// `record` writes the truth of the documents whose text or operators changed (all named ones), `verify` records a share
/// again and compares, `run` sweeps them and lists what is wrong, with `--all` the ledger's rows as well.
pub fn command(args: &[String]) -> i32 {
    let root = Path::new(".");
    let (mut jobs, mut work, mut share) = (4usize, PathBuf::from("target/scratch/mutants"), (1u64, 0u64));
    let (mut names, mut places, mut ops, mut all) = (Vec::new(), Vec::new(), Vec::new(), false);
    let mut it = args.iter().skip(1);
    while let Some(arg) = it.next() {
        let mut value = || it.next().cloned().unwrap_or_default();
        match arg.as_str() {
            "--jobs" => jobs = value().parse().unwrap_or(jobs),
            "--work" => work = value().into(),
            "--op" => ops.push(value()),
            "--all" => all = true,
            "--share" => share = parse_share(&value()),
            "--then" => {}
            place if place.contains('@') => places.push(place.to_string()),
            name => names.push(name.to_string()),
        }
    }
    let mut corpus = match Corpus::read(root) {
        Ok(corpus) => corpus,
        Err(why) => {
            eprintln!("satex-oracle: {why}");
            return 2;
        }
    };
    if all {
        corpus.known.clear();
    }
    let named = !names.is_empty();
    corpus.docs.retain(|d| names.is_empty() || names.iter().any(|n| d.id.starts_with(n.as_str())));
    corpus.ops.retain(|o| ops.is_empty() || ops.contains(&o.id));
    std::fs::create_dir_all(&work).unwrap_or_default();
    // the documents find no satex.yaml of the checkout
    let work = std::fs::canonicalize(&work).unwrap_or(work);
    let _ = std::fs::write(work.join("satex.yaml"), "project:\n  ignore_other_configs: true\n");
    let mut bad = 0;
    let mut skips = Skips::new();
    let (mut total, mut covered) = (Swept::default(), vec![0usize; corpus.known.len()]);
    let mut refuted: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    let start = Instant::now();
    for doc in &corpus.docs {
        let dir = work.join(doc.id.replace('/', "-"));
        let _ = std::fs::remove_dir_all(&dir);
        match args.first().map(String::as_str) {
            Some("record" | "verify") => {
                let old = corpus.truth.get(&doc.id);
                let verify = args[0] == "verify";
                let fresh =
                    |t: &Truth| t.hash == hash(doc) && corpus.ops.iter().all(|o| t.ops.get(&o.id) == Some(&o.v));
                if !verify && !named && old.is_some_and(fresh) {
                    continue;
                }
                let made = record(doc, &corpus.ops, &dir, jobs, &mut skips);
                let (mut truth, both) = match made {
                    Ok(made) => made,
                    Err(why) => {
                        println!("{}: refused, {why}", doc.id);
                        let _ = std::fs::remove_file(path(root, &doc.id));
                        continue;
                    }
                };
                for (site, row) in &both {
                    let of = refuted.entry(row.op.clone()).or_default();
                    *of = (of.0 + usize::from(row.refuted), of.1 + 1);
                    if row.refuted {
                        println!(
                            "{} {}: against the claim: {}",
                            doc.id,
                            site.mutant.place(&doc.main),
                            row.tex.render()
                        );
                    }
                }
                if let Some(old) = old.filter(|_| !ops.is_empty() || verify) {
                    if verify {
                        let changed = old
                            .rows
                            .iter()
                            .filter(|r| corpus.ops.iter().any(|o| o.id == r.op) && !truth.rows.contains(r));
                        for r in changed {
                            bad += 1;
                            println!(
                                "{} {}@{}:{}: TeX says otherwise than recorded ({})",
                                doc.id,
                                r.op,
                                r.line,
                                r.col,
                                r.tex.render()
                            );
                        }
                        continue;
                    }
                    // only the operators asked for were recorded again
                    truth.rows.extend(old.rows.iter().filter(|r| !ops.contains(&r.op)).cloned());
                    let others = old.ops.iter().filter(|(o, _)| !ops.contains(o));
                    truth.ops.extend(others.map(|(o, v)| (o.clone(), *v)));
                }
                truth.rows.sort_by(|a, b| (&a.op, &a.file, a.line, a.col).cmp(&(&b.op, &b.file, b.line, b.col)));
                let to = path(root, &doc.id);
                let _ = std::fs::create_dir_all(crate::project::paths::dir_of(&to));
                if let Err(e) = std::fs::write(&to, truth.render()) {
                    eprintln!("satex-oracle: {}: {e}", to.display());
                    return 2;
                }
                println!("{}: {} mutants", doc.id, truth.rows.len());
            }
            Some("run") => {
                let Ok(mut runner) = Fresh::new(doc, &dir, settings(&dir)) else { continue };
                let analysis = runner.analysis.clone();
                let base = Base::new(doc, &analysis);
                let wanted = |m: &Mutant| match places.is_empty() {
                    true => pick(share.1, share.0, &doc.id, m),
                    false => places.iter().any(|p| *p == m.place(&doc.main) || *p == m.place("")),
                };
                let mut swept = super::mutate::sweep(doc, &base, &corpus, &wanted, &mut runner);
                if !places.is_empty() {
                    swept.failures.retain(|f| f.chain.iter().any(wanted));
                    for m in corpus
                        .ops
                        .iter()
                        .flat_map(|op| sites(&base, op, &mut Skips::new()))
                        .map(|s| s.mutant)
                        .filter(wanted)
                    {
                        println!("{} {}: {:#?}", doc.id, m.place(&doc.main), m.edits);
                        runner.edit(&m.edits).found.iter().for_each(|f| println!("  {f:?}"));
                        runner.undo();
                    }
                }
                for f in &swept.failures {
                    println!(
                        "{:?} {} {}: {}",
                        f.kind,
                        f.doc,
                        f.chain.iter().map(|m| m.place(&doc.main)).collect::<Vec<_>>().join(" "),
                        f.what
                    );
                }
                bad += swept.failures.len();
                total.mutants += swept.mutants;
                swept.known.iter().for_each(|(k, n)| covered[*k] += n);
                swept.skips.into_iter().for_each(|(k, n)| *skips.entry(k).or_default() += n);
                swept.sites.into_iter().for_each(|(k, n)| *total.sites.entry(k).or_default() += n);
            }
            _ => {
                eprintln!(
                    "satex-oracle --mutants record|verify|run [--jobs N] [--share N/SEED] [--op ID] [DOC…] [OP@LINE:COL…]"
                );
                return 2;
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
    for op in &corpus.ops {
        let reasons: Vec<String> =
            skips.iter().filter(|(k, _)| k.0 == op.id).map(|(k, n)| format!("{} {n}", k.1)).collect();
        let (wrong, of) = refuted.get(&op.id).copied().unwrap_or_default();
        let count = of.max(total.sites.get(&op.id).copied().unwrap_or_default());
        println!("{}: {count} places, {wrong} against the claim, left out: {}", op.id, reasons.join(", "));
        if wrong * 100 > op.tolerance * of {
            bad += 1;
            println!("  more than the {} in a hundred it allows: its filters are too weak", op.tolerance);
        }
    }
    let seconds = start.elapsed().as_secs_f64();
    let known: usize = covered.iter().sum();
    println!(
        "mutants: {} run, {known} known in {} entries, {bad} new, {:.1} a second",
        total.mutants,
        corpus.known.len(),
        total.mutants as f64 / seconds.max(f64::MIN_POSITIVE)
    );
    if args[0] == "run" && share.0 <= 1 && places.is_empty() && !named && ops.is_empty() {
        for (k, _) in corpus.known.iter().zip(&covered).filter(|(_, n)| **n == 0) {
            bad += 1;
            println!("nothing matches the ledger's {} {} {}: remove it", k.kind, k.op, k.place);
        }
    }
    i32::from(bad > 0)
}

/// `N/SEED`: one mutant in `N`; `all`: every one.
pub fn parse_share(text: &str) -> (u64, u64) {
    let (share, seed) = text.split_once('/').unwrap_or((text, "0"));
    (share.parse().unwrap_or(1), seed.parse().unwrap_or(0))
}

// ---- the ledger ----

/// A root known to fail: `kind  operator  place  owner  date  root  test`. A place is `AREA/NAME`, its end `*` for any
/// ending, and after a space words the failure says.
#[derive(Clone, Debug)]
pub struct Known {
    pub kind: String,
    pub op: String,
    pub place: String,
    pub owner: String,
    pub root: String,
    pub test: String,
}

impl Known {
    pub fn covers(&self, f: &Failure) -> bool {
        let (doc, words) = self.place.split_once(' ').unwrap_or((&self.place, ""));
        let named = doc.strip_suffix('*').map_or(f.doc == doc, |d| f.doc.starts_with(d));
        named
            && f.what.contains(words)
            && f.chain.iter().any(|m| m.op == self.op)
            && !matches!(f.kind, Kind::Incremental | Kind::Work | Kind::Order | Kind::Stale)
    }
}

/// The entries of `known.tsv`. One without an owner or a root, or a fault of soundness without its red test, is an error.
pub fn ledger(text: &str) -> Result<Vec<Known>, String> {
    let row = |l: &str| {
        let [kind, op, place, owner, _date, root, test] =
            <[String; 7]>::try_from(l.split('\t').map(|c| c.trim().to_string()).collect::<Vec<_>>())
                .map_err(|_| format!("known.tsv: not seven columns: {l}"))?;
        match owner.is_empty() || root.is_empty() || kind == "soundness" && test.is_empty() {
            true => Err(format!("known.tsv: no owner, root or test: {l}")),
            false => Ok(Known { kind, op, place, owner, root, test }),
        }
    };
    text.lines().filter(|l| !l.starts_with('#') && !l.trim().is_empty()).map(row).collect()
}

// ---- marked documents ----

/// `%^N CODE words` below a line of `text`: the line it speaks of, the code and the words. Marks are no lines above.
fn marks(text: &str) -> Vec<(u32, String, String)> {
    let (mut real, mut out) = (Vec::new(), Vec::new());
    for (i, l) in text.lines().enumerate() {
        let Some(mark) = l.trim_start().strip_prefix("%^") else {
            if !l.starts_with("%!") {
                real.push(i as u32 + 1);
            }
            continue;
        };
        let digits = mark.chars().take_while(char::is_ascii_digit).count();
        let back: usize = mark[..digits].parse().unwrap_or(1);
        let (code, words) = mark[digits..].trim().split_once(' ').unwrap_or((mark[digits..].trim(), ""));
        if let Some(line) = real.len().checked_sub(back).and_then(|n| real.get(n)) {
            out.push((*line, code.trim_end_matches(':').to_string(), words.trim().to_string()));
        }
    }
    out
}

/// What contradicts the marks of a document in `found`: a fault not reported, a report of no fault.
pub fn against_marks(text: &str, main: &str, found: &[Found]) -> Vec<String> {
    let marks = marks(text);
    let own: Vec<&Found> = found.iter().filter(|f| f.file == main).collect();
    let mut out = Vec::new();
    for (line, code, words) in &marks {
        let here = |f: &&&Found| f.line == *line && f.message.to_lowercase().contains(&words.to_lowercase());
        match code.split('@').next().unwrap_or_default() {
            "may" | "norule" => {}
            "tex" => {
                let cause = code.split_once('@').and_then(|c| c.1.parse().ok()).unwrap_or(*line);
                // it stands where TeX stops, and may name its cause beside it
                let names = |f: &Found| f.line == cause || f.related.iter().any(|(p, l)| p == main && *l == cause);
                if !own.iter().any(|f| f.severity == "error" && names(f)) {
                    out.push(format!("line {cause}: no error for what makes TeX say {words:?}"));
                }
            }
            code if !own.iter().filter(here).any(|f| f.code == code) => {
                let at: Vec<u32> = own.iter().filter(|f| f.code == code).map(|f| f.line).collect();
                out.push(format!("line {line}: no {code} {words} (it stands on {at:?})"));
            }
            _ => {}
        }
    }
    let marked = |f: &Found| {
        let may = |words: &str| words.split_whitespace().next() == Some(f.code.as_str());
        marks.iter().any(|(l, c, words)| *l == f.line && (*c == f.code || c == "may" && may(words)))
    };
    let loud = own.iter().filter(|f| ["error", "warning"].contains(&f.severity.as_str()) && !marked(f));
    out.extend(loud.map(|f| format!("line {}: {} {} is no fault: {}", f.line, f.severity, f.code, f.message)));
    out
}

/// The documents below `tests/truth` that mark their faults.
pub fn marked(root: &Path) -> Vec<Doc> {
    let dir = root.join("tests/truth");
    let id = |p: &Path| p.strip_prefix(&dir).unwrap_or(p).with_extension("").to_string_lossy().replace('\\', "/");
    sources(&dir).iter().filter_map(|p| document(p, id(p))).filter(|d| !marks(&d.files[&d.main]).is_empty()).collect()
}

#[cfg(test)]
mod broken_input {
    use super::*;

    /// A log cut anywhere gives the errors it holds.
    #[test]
    fn no_engine_log_is_too_broken() {
        const OWN: [&str; 14] = [
            "! ",
            ":",
            "\n",
            "./a.tex",
            "Emergency stop",
            "Fatal error",
            "LaTeX Error: File",
            "LaTeX Warning: ",
            "on input line ",
            "(",
            ")",
            "l.",
            "[",
            "]",
        ];
        for text in satex_core::util::broken(&OWN, 16, 8000) {
            read_log(&text, "a.tex");
        }
    }
}
