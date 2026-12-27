//! Early lints: rules that need no run report on a sketch first, and the run
//! confirms or retracts each finding (`satex::linter::early`).

use satex::analysis::machine::{Analysis, Machine};
use satex::linter::early;
use satex::project::config::{Config, Load};
use satex::queries::query::Record;

const PART: &str = "% FIXME: say more\nText of the part.\n";

/// A document whose early findings are all certain: a marker in the main file and in an
/// input, one in a verbatim body (no comment), a user pattern, and a latexmkrc.
fn document(body: &str) -> String {
    format!("\\documentclass{{article}}\n\\begin{{document}}\n{body}\\end{{document}}\n")
}

struct Project(std::path::PathBuf);

impl Drop for Project {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// `files` written into a fresh directory, `doc.tex` the main one.
fn project(name: &str, files: &[(&str, &str)]) -> Project {
    let dir = crate::support::tmp_root().join(format!("satex-early-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for (file, text) in files {
        std::fs::write(dir.join(file), text).unwrap();
    }
    Project(dir)
}

fn config() -> Config {
    let mut cfg = Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() };
    cfg.lints.user_pattern.patterns = vec!["ChkTeX".into()];
    cfg
}

/// The early findings of `doc.tex` and the run's of the early-tier rules, without the marks.
fn both(project: &Project, cfg: &Config) -> (Vec<Record>, Vec<Record>, Analysis) {
    let path = project.0.join("doc.tex");
    let source = std::fs::read_to_string(&path).unwrap();
    let (_, early) = early::lint(&source, &path, cfg);
    let analysis = Machine::analyze(&source, Some(&path), cfg);
    let last: Vec<Record> = satex::linter::lint_document(&analysis)
        .into_iter()
        .filter(|r| r["code"].as_str().and_then(|c| c.parse().ok()).is_some_and(satex::linter::settled))
        .collect();
    (early, last, analysis)
}

fn messages(records: &[Record]) -> Vec<String> {
    let mut out: Vec<String> =
        records.iter().map(|r| format!("{} {}:{} {}", r["code"], r["file"], r["line"], r["message"])).collect();
    out.sort();
    out
}

/// A rule needing only the text and a few standard names finds on the sketch what
/// it finds on the run, so the editor's early findings are the final ones and nothing flickers.
/// Bug pinned: the sketch missed inputs or verbatim bodies, or read a verbatim `%` as a comment.
#[test]
fn early_findings_are_the_run_s() {
    if !crate::support::installed() {
        return;
    }
    let body = "% TODO: first\n\\input{part}\n\\begin{verbatim}\n% TODO not a comment\n\\end{verbatim}\nChkTeX here.\n";
    let project = project(
        "same",
        &[("doc.tex", &document(body)), ("part.tex", PART), ("latexmkrc", "$pdflatex = 'pdflatex';\n")],
    );
    let (early, last, analysis) = both(&project, &config());
    let said = messages(&early);
    assert!(early.iter().all(|r| r["provisional"] == true), "{said:?}");
    for code in ["comment-marker", "user-pattern", "build-command-placeholders", "build-engine-options"] {
        assert!(early.iter().any(|r| r["code"] == code), "no early {code}: {said:?}");
    }
    assert!(said.iter().any(|m| m.contains("FIXME")), "the input's marker: {said:?}");
    assert!(!said.iter().any(|m| m.contains("not a comment")), "a verbatim body: {said:?}");
    assert_eq!(said, messages(&last));
    assert!(early::retracted(&early, &last, &analysis).is_empty());
}

/// The sketch follows every `\input` it sees. Where the run cut an endless loop short
/// it cannot rule on the part after it, so that finding stays unconfirmed, and the part it did
/// read is confirmed. A part TeX skips is none of the document: its finding is withdrawn.
/// Bug pinned: a finding in a part the run never read was retracted as if the run had judged it.
#[test]
fn a_file_the_run_leaves_unread_keeps_its_early_finding_unconfirmed() {
    let mut cfg = crate::support::bare();
    cfg.load.inputs = true;
    for (name, before, said) in [
        ("unread", "\\catcode`\\{=1 \\catcode`\\}=2 \\def\\z{\\z}\\csname z\\endcsname\n", "1 unchecked"),
        ("skipped", "", "1 withdrawn"),
    ] {
        let body = format!("% TODO: kept\n{before}\\iffalse\n\\input{{old}}\n\\fi\n");
        let project = project(name, &[("doc.tex", &document(&body)), ("old.tex", "% TODO: stale\n")]);
        let (early, last, analysis) = both(&project, &cfg);
        let verdict = early::verdict(&early, &last, &analysis).unwrap();
        assert!(verdict.contains(&format!("early findings: 1 confirmed, {said}")), "{name}: {verdict}");
    }
}

/// A run a budget stopped read only part of the document, so it cannot tell a wrong
/// guess from a part it never reached. It retracts nothing.
/// Bug pinned: a thesis run cut by `limits.seconds` retracted every early finding.
#[test]
fn a_stopped_run_retracts_nothing() {
    let body = "% TODO: kept\n\\iffalse\n\\input{old}\n\\fi\n";
    let project = project("stopped", &[("doc.tex", &document(body)), ("old.tex", "% TODO: stale\n")]);
    let mut cfg = crate::support::bare();
    cfg.load.inputs = true;
    cfg.limits.steps = 1;
    let (early, last, analysis) = both(&project, &cfg);
    assert!(analysis.stopped(), "the budget stops the run");
    assert!(early::retracted(&early, &last, &analysis).is_empty(), "{:?}", messages(&last));
    assert!(early::verdict(&early, &last, &analysis).unwrap().contains("unchecked"));
}

/// `satex lint` prints early findings on stderr before the run's output, and with
/// `-v` says at the end which the run retracted. stdout is the run's alone and ends with whether
/// the run reached the end.
/// Bug pinned: early findings went to stdout, so scripts read them twice.
#[test]
fn the_cli_prints_early_findings_and_the_verdict() {
    if !crate::support::installed() {
        return;
    }
    let body = "% TODO: kept\n\\section{A}\n\\iffalse\\includegraphics{nofile}\\fi\n";
    let project = project("cli", &[("doc.tex", &document(body))]);
    let out = crate::support::satex()
        .args(["lint", "-v", "--set", "limits.seconds=0", "-f"])
        .arg(project.0.join("doc.tex"))
        .env("SATEX_CACHE", crate::support::test_cache())
        .output()
        .unwrap();
    let (stdout, stderr) = (String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    let early = stderr.find("early findings, to be confirmed").unwrap_or_else(|| panic!("{stderr}"));
    let row = stderr.find("doc.tex:3").unwrap_or_else(|| panic!("{stderr}"));
    let verdict =
        stderr.find("early findings: 1 confirmed, 1 withdrawn: doc.tex:5").unwrap_or_else(|| panic!("{stderr}"));
    assert!(early < row && row < verdict, "{stderr}");
    assert!(stdout.contains("kept") && !stdout.contains("nofile") && !stdout.contains("early"), "{stdout}");
    assert!(stdout.ends_with("complete: the run reached the end\n"), "{stdout}");
}

/// `satex lint` shows what the run found on the lines read so far, on stderr while it
/// goes on; stdout stays the end's alone. What a later build run takes back (a name the `.aux`
/// defines, undefined in the first run) is named at the end, never contradicted silently.
/// Bug pinned: a long `satex lint` printed nothing of its run until its end.
#[test]
fn the_cli_shows_findings_while_the_run_goes_on_and_names_what_its_end_took_back() {
    if !crate::support::installed() {
        return;
    }
    let body = "\\makeatletter\n\\ifcsname r@two\\endcsname\\else\\onlyinthefirstrun\\fi\n\nText \\stays.\n\n\\section{Two}\\label{two}\n";
    let project = project("cli-stream", &[("doc.tex", &document(body))]);
    let out = crate::support::satex()
        .args(["lint", "--set", "limits.seconds=0", "--set", "stream.command_line=true"])
        .args(["--set", "stream.after_ms=0", "--set", "stream.every_ms=0", "--set", "stream.share_percent=100", "-f"])
        .arg(project.0.join("doc.tex"))
        .env("SATEX_CACHE", crate::support::test_cache())
        .output()
        .unwrap();
    let (stdout, stderr) = (String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    let so_far = stderr.find("findings of the lines read so far").unwrap_or_else(|| panic!("{stderr}"));
    let row = stderr.find("onlyinthefirstrun").unwrap_or_else(|| panic!("{stderr}"));
    let back = stderr.find("its end took back 1: doc.tex:4").unwrap_or_else(|| panic!("{stderr}"));
    assert!(so_far < row && row < back, "{stderr}");
    assert!(stderr.matches("`\\stays` is never defined").count() == 1, "a finding shows once: {stderr}");
    assert!(stdout.contains("stays") && !stdout.contains("onlyinthefirstrun"), "{stdout}");
}

/// A lint on the command line runs its rules once, when the build's last run has
/// ended, unless `stream.command_line` asks for streaming; the result is the same. A streamed
/// set lints a copy of the concluded run.
/// Bug pinned: streaming cost a thesis 37.5 s of a 709 s lint with stdout in a file.
#[test]
fn a_lint_runs_its_rules_once_the_build_has_ended() {
    if !crate::support::installed() {
        return;
    }
    let body = "\\makeatletter\n\\ifcsname r@two\\endcsname\\else\\onlyinthefirstrun\\fi\n\nText \\stays.\n\n\\section{Two}\\label{two}\n";
    let project = project("cli-batch", &[("doc.tex", &document(body))]);
    let lint = |piped: &str| {
        let out = crate::support::satex()
            .args(["lint", "-vv", "--set", "limits.seconds=0", "--set", &format!("stream.command_line={piped}")])
            .args([
                "--set",
                "stream.after_ms=0",
                "--set",
                "stream.every_ms=0",
                "--set",
                "stream.share_percent=100",
                "-f",
            ])
            .arg(project.0.join("doc.tex"))
            .env("SATEX_CACHE", crate::support::test_cache())
            .output()
            .unwrap();
        (String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned())
    };
    let ((batch, quiet), (piped, shown)) = (lint("false"), lint("true"));
    assert!(!quiet.contains("lines read so far") && !quiet.contains("satex: prefix at step"), "{quiet}");
    assert!(shown.contains("satex: prefix at step"), "{shown}");
    assert_eq!(batch, piped, "the findings do not depend on who watches the run");
}

/// The early findings of `codes` and the run's, for a document with the kernel and packages.
fn of_codes(name: &str, body: &str, extra: &[(&str, &str)], codes: &[&str]) -> Option<(Vec<String>, Vec<String>)> {
    if !crate::support::installed() {
        return None;
    }
    let doc = format!(
        "\\documentclass{{article}}\n\\usepackage{{graphicx}}\n\\usepackage{{graphicx}}\n\\begin{{document}}\n{body}\\bibliographystyle{{plain}}\n\\bibliography{{refs}}\n\\end{{document}}\n"
    );
    let mut files = vec![("doc.tex", doc.as_str()), ("refs.bib", "@misc{known, title = {T}}\n")];
    files.extend_from_slice(extra);
    let project = project(name, &files);
    let mut cfg = config();
    cfg.load.packages = true;
    let (early, last) = both_all(&project, &cfg);
    let keep = |r: &[Record]| {
        messages(&r.iter().filter(|r| codes.iter().any(|c| r["code"] == *c)).cloned().collect::<Vec<_>>())
    };
    Some((keep(&early), keep(&last)))
}

/// [`both`], with the run's side holding every rule's findings, not only the settled ones.
fn both_all(project: &Project, cfg: &Config) -> (Vec<Record>, Vec<Record>) {
    let path = project.0.join("doc.tex");
    let source = std::fs::read_to_string(&path).unwrap();
    let (_, early) = early::lint(&source, &path, cfg);
    let analysis = Machine::analyze(&source, Some(&path), cfg);
    (early, satex::linter::lint_document(&analysis))
}

const KEYS: [&str; 3] = ["missing-graphic", "unresolved-file", "duplicate-package"];

/// `\usepackage`, `\input` and `\includegraphics` mean what the kernel and graphicx
/// make them, so the files they name are the run's, and each rule of the `keys` tier finds early
/// what it finds at the end. Labels and citations stay with the run: their keys come from too many
/// places (`label=` options of listings and floats) to guess.
/// Bug pinned: a guessed key differed from the run's (a list of keys, a trailing space), so an
/// early finding moved or vanished when the run ended. The missing input stands last: it might have set a
/// `\graphicspath`, so the run is in doubt about a graphic after it.
#[test]
fn keys_findings_are_the_run_s() {
    let body = "\\section{A}\\label{a}\\label{a}\nSee \\ref{a}, \\ref{gone} and \\cite{known,unknown}.\n\\includegraphics{pic}\\includegraphics{nofile}\n\\input{nothere}\n";
    let png = "\u{89}PNG\r\n";
    let Some((early, last)) = of_codes("keys", body, &[("pic.png", png)], &KEYS) else { return };
    for code in KEYS {
        assert!(early.iter().any(|m| m.contains(code)), "no early {code}: {early:#?}");
    }
    assert_eq!(early, last);
}

/// A graphic only a skipped branch includes is missing only to the sketch, and the run
/// retracts it.
/// Bug pinned: a provisional guess the run disagrees with stayed in the output.
#[test]
fn keys_guesses_the_run_disagrees_with_are_retracted() {
    let body = "\\section{A}\n\\iffalse\\includegraphics{nofile}\\fi\n";
    let Some((early, last)) = of_codes("keys-retract", body, &[], &KEYS) else { return };
    assert!(early.iter().any(|m| m.contains("nofile")), "{early:#?}");
    assert!(!last.iter().any(|m| m.contains("nofile")), "{last:#?}");
}

/// Graphics finds a name through `\IfFileExists`, which searches TeX's input path, so a
/// graphic the installation has (`example-image` of mwe) is no missing file early either.
/// Bug pinned: the sketch looked only beside the document and in `\graphicspath`, so every MWE
/// with `example-image` opened with an early error the run then dropped silently.
#[test]
fn an_installed_graphic_is_not_missing_early() {
    let installed = std::process::Command::new("kpsewhich").arg("example-image.pdf").output();
    if !installed.is_ok_and(|o| o.status.success()) {
        return;
    }
    let body = "\\section{A}\n\\includegraphics{example-image}\n";
    let Some((early, last)) = of_codes("keys-installed", body, &[], &KEYS) else { return };
    assert!(!early.iter().any(|m| m.contains("example-image")), "{early:#?}");
    assert_eq!(early, last);
}

/// `\input` searches TeX's input path (kpathsea) as well as the document's folder, so
/// a file the installation has is no missing file early either.
/// Bug pinned: linting `hyperref.sty` itself opened with "File `pd1enc.def' not found" for its own
/// `\input{pd1enc.def}`, which the run read from hyperref's tree.
#[test]
fn an_installed_input_is_not_missing_early() {
    let installed = std::process::Command::new("kpsewhich").arg("size10.clo").output();
    if !installed.is_ok_and(|o| o.status.success()) {
        return;
    }
    let Some((early, _)) = of_codes("input-installed", "\\input{size10.clo}\n", &[], &["raised-error"]) else { return };
    assert!(!early.iter().any(|m| m.contains("size10.clo")), "{early:#?}");
}

/// A verdict of `complete` is a claim. A run that gave up on a conditional, or lost an
/// argument to unknown text, says where (file:line), not that it reached the end.
/// Bug pinned: `satex lint` said "complete: the run reached the end" while the run raised
/// unsupported gaps, which the default `lint_off: analysis-imprecision` keeps out of the findings.
/// An input file ends inside a conditional whose `\fi` a name of any meaning in skipped text may have taken. (A file that
/// leaves one open for sure no longer serves: `\end` closes it with TeX's note, so that run is complete.)
#[test]
fn the_cli_verdict_names_where_the_run_gave_up() {
    if !crate::support::installed() {
        return;
    }
    let doc = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/early/open_conditional.tex");
    let out = crate::support::satex()
        .args(["lint", "--no-config", "--set", "limits.seconds=0", "--set", "cache.document=false", "-f"])
        .arg(&doc)
        .env("SATEX_CACHE", crate::support::test_cache())
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    let last = stdout.lines().last().unwrap_or_default();
    assert!(last.starts_with("incomplete: ") && last.contains("unbalanced-conditional"), "{stdout}");
    assert!(!stdout.contains("complete: the run reached the end"), "{stdout}");
}

/// TeX's fatal stop ends the run where it stands: what follows is read neither by TeX nor
/// by the analysis, so the verdict names the stop and no finding concludes from what is absent.
/// Bug pinned: pdflatex dies in `fontspec` (it needs XeTeX or LuaTeX), yet `satex lint` said
/// "complete: the run reached the end" and offered to delete `\usepackage{fontspec}` as unused.
#[test]
fn a_fatal_stop_is_no_complete_run() {
    if !crate::support::installed() {
        return;
    }
    let doc = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/early/fatal_package.tex");
    let out = crate::support::satex()
        .args(["lint", "--no-config", "--set", "cache.document=false", "-f"])
        .arg(&doc)
        .env("SATEX_CACHE", crate::support::test_cache())
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    let last = stdout.lines().last().unwrap_or_default();
    // where the document's own input stood: `\usepackage` looked past its line for a `[date]`
    assert!(last.starts_with("incomplete: TeX's fatal stop at fatal_package.tex:"), "{stdout}");
    assert!(!stdout.contains("delete `\\usepackage{fontspec}`"), "{stdout}");
}

/// An early finding the run could not check is still a finding: the full list at the
/// end of `satex lint` keeps it, provisional, rather than dropping what stderr showed first.
/// Bug pinned: a run a budget stopped printed early findings on stderr and none in its final list.
#[test]
fn unchecked_early_findings_stay_in_the_full_list() {
    let body = "% TODO: kept\n";
    let project = project("unchecked", &[("doc.tex", &document(body))]);
    let mut cfg = crate::support::bare();
    cfg.limits.steps = 1;
    let (early, last, analysis) = both(&project, &cfg);
    let open = early::unchecked(&early, &last, &analysis);
    assert_eq!(open.len(), early.len(), "{:?}", messages(&early));
    assert!(open.iter().all(|r| r["provisional"] == true), "{:?}", messages(&early));
    let out = crate::support::satex()
        .args(["lint", "--set", "limits.steps=1", "-f"])
        .arg(project.0.join("doc.tex"))
        .env("SATEX_CACHE", crate::support::test_cache())
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("kept"), "{stdout}");
}

/// The prefixes a run of `doc.tex` hands on, as often as it can (`stream`), with the run's end:
/// per prefix, its findings on the lines it read, precision notes aside.
fn prefixes(project: &Project, mut cfg: Config) -> (Vec<Vec<Record>>, Analysis) {
    let path = project.0.join("doc.tex");
    let source = std::fs::read_to_string(&path).unwrap();
    (cfg.stream.after_ms, cfg.stream.every_ms, cfg.stream.share_percent) = (0, 0, 100);
    let seen = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let then = {
        let seen = seen.clone();
        Box::new(move |prefix: Analysis| {
            assert!(prefix.prefix() && prefix.stopped(), "a prefix is a run that was stopped");
            let found = satex::linter::lint_prefix(&prefix);
            seen.borrow_mut().push(found.into_iter().filter(satex::linter::decided).collect());
        })
    };
    let end = satex::analysis::machine::streaming(then, || Machine::analyze_build(&source, Some(&path), &cfg));
    (seen.take(), end)
}

/// The prefixes of a run of `source` at `path`, at the pace `cfg.stream` sets: what each says
/// that the run's end does not, as `code file:line message`.
fn said_too_early(source: &str, path: &std::path::Path, cfg: &Config) -> Vec<String> {
    let seen = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let then = {
        let seen = seen.clone();
        Box::new(move |prefix: Analysis| {
            let found = satex::linter::lint_prefix(&prefix);
            seen.borrow_mut().extend(messages(&found.into_iter().filter(satex::linter::decided).collect::<Vec<_>>()));
        })
    };
    let end = satex::analysis::machine::streaming(then, || Machine::analyze_build(source, Some(path), cfg));
    let last = messages(&satex::linter::lint_document(&end));
    let mut early: Vec<String> = seen.take().into_iter().filter(|said| !last.contains(said)).collect();
    early.sort();
    early.dedup();
    // a run cut short says less than its prefixes may: no verdict on them
    if end.stopped() { Vec::new() } else { early }
}

/// Sweep tool: `SATEX_PREFIX_SWEEP=<substring or all>` runs each fixture document whose name holds
/// it in one run (no later build run takes anything back), a prefix every 50 ms. It fails with each
/// finding a prefix made that the run's end does not: a rule unsound on a stopped run.
/// Without the variable it does nothing.
#[test]
fn prefix_sweep() {
    let Ok(filter) = std::env::var("SATEX_PREFIX_SWEEP") else { return };
    let base = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/documents");
    let mut roots: Vec<_> = std::fs::read_dir(&base).unwrap().flatten().map(|e| e.path()).collect();
    roots.sort();
    let mut failed = Vec::new();
    for root in roots.iter().filter(|r| filter == "all" || r.to_string_lossy().contains(&filter)) {
        let path = root.join("main.tex");
        let Ok(source) = std::fs::read_to_string(&path) else { continue };
        if !crate::support::ships_what_it_loads(root, &source) {
            continue;
        }
        let mut cfg = crate::support::discover(root);
        cfg.limits.build_runs = 1;
        (cfg.stream.after_ms, cfg.stream.every_ms, cfg.stream.share_percent) = (0, 50, 50);
        let early = said_too_early(&source, &path, &cfg);
        eprintln!("{}: {}", root.display(), if early.is_empty() { "ok".into() } else { early.join("\n  ") });
        failed.extend(early.into_iter().map(|e| format!("{}: {e}", root.display())));
    }
    assert!(failed.is_empty(), "prefixes said what their runs do not:\n{}", failed.join("\n"));
}

/// `\bibliography` stands at the end and the citations in an `\input` chapter before it,
/// so while the run goes on no database is named *yet*: the run cannot say that none is.
/// The same holds for a `\label` not read yet, which may name another counter than the word before its `\ref`.
/// Bugs pinned: the playground listed `missing-bibliography` for its thesis while the run read on, and
/// `prefer-cleveref` for "Section~\ref{..}" whose label turned out to be a figure's.
#[test]
fn a_prefix_does_not_miss_the_bibliography_the_root_names_later() {
    if !crate::support::installed() {
        return;
    }
    let root = document(
        "\\input{chapter}\n\\begin{figure}\\caption{A}\\label{later}\\end{figure}\n\\bibliographystyle{plain}\n\\bibliography{refs}\n",
    );
    // enough paragraphs behind the citation for the run to hand on prefixes that end before the root's last line
    let chapter =
        format!("A word~\\cite{{knuth}} in Section~\\ref{{later}}.\n{}", "More words of the chapter.\n\n".repeat(400));
    let files = [("doc.tex", root.as_str()), ("chapter.tex", &chapter), ("refs.bib", "@book{knuth, title = {T}}\n")];
    let project = project("bib-later", &files);
    let (found, end) = prefixes(&project, crate::support::discover(&project.0));
    assert!(found.len() > 1 && !end.stopped(), "prefixes before the end: {}", found.len());
    let missed = |records: &[Record]| {
        records.iter().any(|r| r["name"] == "missing-bibliography" || r["name"] == "prefer-cleveref")
    };
    assert!(!found.iter().any(|set| missed(set)));
    assert!(!missed(&satex::linter::lint_document(&end)));
}

/// What a run says of the lines read so far is shown as it goes, so it must be what the
/// run's end says: a rule that concludes from what is absent has to know that all was read. Holds
/// for every document the site shows, whatever it names later than it uses it.
/// Bugs pinned: `missing-bibliography` and `prefer-cleveref` (a label's kind) said before the lines
/// that decide them.
#[test]
fn no_example_is_told_too_early() {
    if !crate::support::installed() {
        return;
    }
    let examples = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("doc/site/examples");
    let texts: Vec<(String, String)> = std::fs::read_dir(&examples)
        .unwrap()
        .flatten()
        .filter_map(|e| Some((e.file_name().into_string().ok()?, std::fs::read_to_string(e.path()).ok()?)))
        .collect();
    let files: Vec<(&str, &str)> = texts.iter().map(|(n, t)| (n.as_str(), t.as_str())).collect();
    let project = project("examples", &files);
    let mut failed = Vec::new();
    for (name, source) in files.iter().filter(|(_, t)| t.contains("\\documentclass")) {
        let mut cfg = crate::support::discover(&project.0);
        cfg.limits.build_runs = 1;
        (cfg.stream.after_ms, cfg.stream.every_ms, cfg.stream.share_percent) = (0, 50, 100);
        let early = said_too_early(source, &project.0.join(name), &cfg);
        failed.extend(early.into_iter().map(|e| format!("{name}: {e}")));
    }
    assert!(failed.is_empty(), "said of a part what the whole run does not:\n{}", failed.join("\n"));
}

/// Some rules speak of the run's end: math still open, a category code not put back,
/// expl3 syntax left on, a PDF graphics state never closed. A run stopped between an opener and
/// its closer has not seen the end, so it says none of them: the lines it did not read may close
/// each. A prefix is such a run.
/// Bug pinned: a prefix inside a `tikzpicture` said `\pdfliteral` never closes its `q`, one inside
/// `\[ … \]` said math was still on at the document's end, and one after `\catcode` said the code
/// still held at the end of the run. A run that `limits.seconds` stopped there said the same.
#[test]
fn a_prefix_does_not_say_open_what_a_later_line_closes() {
    if !crate::support::installed() {
        return;
    }
    let text = "\\documentclass{article}\n\\usepackage{tikz}\n\\begin{document}\n\\catcode`\\!=13\n\\def!{bang}\nText ! here.\n\\catcode`\\!=12\n\\ExplSyntaxOn\n\\tl_new:N \\l_my_tl\n\\ExplSyntaxOff\n\\[\n  a = b\n\\]\n\\begin{tikzpicture}\n\\draw (0,0) -- (1,1);\n\\node at (0,0) {x};\n\\end{tikzpicture}\n\\end{document}\n";
    let project = project("prefix-open", &[("doc.tex", text)]);
    let mut cfg =
        Config { load: Load { classes: true, packages: true, ..Default::default() }, ..crate::support::config() };
    cfg.limits.build_runs = 1;
    (cfg.stream.after_ms, cfg.stream.every_ms, cfg.stream.share_percent) = (0, 0, 100);
    let early = said_too_early(text, &project.0.join("doc.tex"), &cfg);
    assert!(early.is_empty(), "prefixes said what the run does not:\n{}", early.join("\n"));
}

/// A real paper, with packages, floats, a bibliography and cross references, is where a
/// rule would say too early what only the rest of the document decides. Each of its prefixes says
/// only what its run says.
/// Bug pinned: none yet. It is the soundness check of streamed findings on a whole document.
#[test]
fn the_sample_paper_s_prefixes_say_only_what_its_run_says() {
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("samples/paper.tex");
    let source = std::fs::read_to_string(&path).unwrap();
    let mut cfg = crate::support::discover(path.parent().unwrap());
    cfg.limits.build_runs = 1;
    (cfg.stream.after_ms, cfg.stream.every_ms, cfg.stream.share_percent) = (0, 0, 100);
    let early = said_too_early(&source, &path, &cfg);
    assert!(early.is_empty(), "prefixes said what the run does not:\n{}", early.join("\n"));
}

/// What the whole document decides, each on a line long before the one that decides it: a name used
/// only at the end, a label referenced only at the end, a reference to a label set at the end.
const DECIDED_LATE: &str = "\\newcommand\\late{late}\n\\section{One}\\label{one}\nSee \\ref{two}.\n\nMiddle \\undefinedone.\n\n\\section{Two}\\label{two}\n\\late{} \\ref{one} \\undefinedtwo\n";

/// A run reads the document front to back, so what it found on the lines it read is
/// known long before its end. A prefix is the run stopped there: it says a finding only if the end
/// says it too, and not what only the rest of the document decides (a name never used, a label
/// never referenced). So an editor can show a prefix's findings at once.
/// Bug pinned: a 700-page document showed nothing of its run until the run's end, minutes later.
#[test]
fn a_prefix_says_what_the_run_says_of_the_lines_it_read() {
    let project = project("prefix", &[("doc.tex", &document(DECIDED_LATE))]);
    let mut cfg = config();
    // one run: what a later run of the build takes back is another test's
    cfg.limits.build_runs = 1;
    let (prefixes, end) = prefixes(&project, cfg);
    let last = messages(&satex::linter::lint_document(&end));
    assert!(prefixes.len() > 3, "the run hands on a prefix per command: {}", prefixes.len());
    let of = |prefix: &[Record], name: &str| prefix.iter().any(|r| r["message"].to_string().contains(name));
    let first = prefixes.iter().position(|p| of(p, "undefinedone")).expect("a prefix with the first error");
    assert!(!of(&prefixes[first], "undefinedtwo"), "before its line was read: {:?}", messages(&prefixes[first]));
    assert!(of(prefixes.last().unwrap(), "undefinedone"), "a finding stays");
    for prefix in &prefixes {
        for said in messages(prefix) {
            assert!(last.contains(&said), "a prefix said what the end does not: {said}\nthe end: {last:#?}");
        }
    }
}

/// Prefixes are work beside the run. The run reads, records and ends as it does without
/// them, so switching `stream.enabled` never changes a result.
/// Bug pinned: none yet. It guards the copy, conclusion and reads of a prefix (`overlay::aside`)
/// against leaking into the run they come from.
#[test]
fn prefixes_leave_the_run_as_it_is() {
    let project = project("prefix-same", &[("doc.tex", &document(DECIDED_LATE))]);
    let (prefixes, with) = prefixes(&project, crate::support::alone(config()));
    let mut cfg = crate::support::alone(config());
    cfg.stream.enabled = false;
    let (none, without) = self::prefixes(&project, cfg);
    assert!(!prefixes.is_empty() && none.is_empty(), "off hands on nothing: {}", none.len());
    assert!(!with.prefix() && !with.stopped(), "the end is no prefix");
    assert_eq!(messages(&satex::linter::lint(&with)), messages(&satex::linter::lint(&without)));
    assert_eq!(with.steps, without.steps);
}

/// Nothing a document holds may drive the reader's terminal, wherever it is printed.
/// The hole: stdout findings were cleaned, the early ones on stderr were not, and U+009B alone
/// starts a terminal command as `ESC [` does.
#[test]
fn control_characters_stay_out_of_everything_printed() {
    let name = "n\u{1b}[2J\u{9b}2Jo";
    let project = project("control", &[("doc.tex", &document(&format!("\\input{{{name}}}\n% FIXME {name}\n")))]);
    let run = crate::support::satex().args(["lint", "-f", "doc.tex"]).current_dir(&project.0).output().unwrap();
    for (stream, bytes) in [("stdout", &run.stdout), ("stderr", &run.stderr)] {
        let text = String::from_utf8_lossy(bytes);
        assert!(!text.contains(|c: char| c.is_control() && c != '\n'), "{stream}: {text:?}");
    }
    assert!(String::from_utf8_lossy(&run.stderr).contains("early findings"), "{run:?}");
}

/// An early finding the run confirms reads the same before and after, so nothing changes under
/// the reader's eyes. Bug pinned: the sketch cut `\input{chapters/missing}` to `missing.tex`. It then
/// said another name than the run (`chapters/missing.tex`), and a `missing.tex` beside the document,
/// which TeX never opens for that name, silenced the early finding.
#[test]
fn an_input_in_a_folder_is_missing_early_under_its_written_name() {
    if !crate::support::installed() {
        return;
    }
    let project =
        project("folder", &[("doc.tex", &document("\\input{chapters/missing}\n")), ("missing.tex", "Another file.\n")]);
    let (early, _, analysis) = both(&project, &config());
    let last = satex::linter::lint_document(&analysis);
    let of = |records: &[Record]| {
        messages(records).into_iter().filter(|m| m.contains("unresolved-file")).collect::<Vec<_>>()
    };
    assert!(of(&early).iter().any(|m| m.contains("`chapters/missing.tex`")), "{:?}", messages(&early));
    assert_eq!(of(&early), of(&last));
}

/// A dot in a graphic's name is no extension: graphics tries `fig.v2` and then `fig.v2.png`.
#[test]
fn a_dotted_graphic_name_is_tried_with_each_extension() {
    let png = "\u{89}PNG\r\n";
    let body = "\\includegraphics{fig.v2}\\includegraphics{gone.v2}\\includegraphics{gone.png}\n";
    let Some((early, _)) = of_codes("dotted", body, &[("fig.v2.png", png)], &["missing-graphic"]) else { return };
    assert!(early.iter().all(|m| !m.contains("fig.v2")), "{early:#?}");
    assert!(early.iter().any(|m| m.contains("gone.v2")) && early.iter().any(|m| m.contains("gone.png")), "{early:#?}");
}

/// A hidden direction override is certain from the text alone, so it shows before the run, which makes it
/// too.
#[test]
fn hidden_characters_are_found_early() {
    if !crate::support::installed() {
        return;
    }
    let project = project("hidden", &[("doc.tex", &document("x % \u{202E} end\n"))]);
    let (early, last, analysis) = both(&project, &config());
    let said = messages(&early);
    assert!(said.iter().any(|m| m.contains("U+202E")), "{said:?}");
    assert_eq!(said, messages(&last));
    assert!(early::retracted(&early, &last, &analysis).is_empty());
}

/// A thesis is read for minutes, and what is certain must show while pass 1 reads it, not at the end: of a
/// class, 40 packages and 8 chapters at least 90 % of the run's findings, the first before the run takes a step, and
/// those of the run's prefixes before its end. Bug pinned: `satex lint` showed one finding after two passes.
#[test]
fn pass_one_shows_a_big_project_s_findings() {
    if !crate::support::installed() {
        return;
    }
    let packages: Vec<String> = ('a'..='z').chain('A'..='N').map(|c| format!("local{c}")).collect();
    let class = format!("\\LoadClass{{report}}\n\\RequirePackage{{{}}}\n", packages.join(","));
    let includes: String = (1..=8).map(|i| format!("\\include{{c{i}}}\n")).collect();
    let main = format!("\\documentclass{{mine}}\n\\begin{{document}}\n{includes}\\end{{document}}\n");
    let mut files = vec![("doc.tex".to_string(), main), ("mine.cls".to_string(), class)];
    files.extend(packages.iter().map(|p| (format!("{p}.sty"), format!("\\def\\of{p}{{{p}}}\n"))));
    for i in 1..=8 {
        let text =
            "Words of a paragraph, and more... of them.\n\nPlain words that say nothing wrong at all.\n\n".repeat(8);
        files.push((format!("c{i}.tex"), format!("\\chapter{{C{i}}}\n% TODO: chapter {i}\n{text}")));
    }
    let files: Vec<(&str, &str)> = files.iter().map(|(n, t)| (n.as_str(), t.as_str())).collect();
    let project = project("big", &files);
    let mut cfg = config();
    (cfg.load.packages, cfg.load.inputs, cfg.limits.build_runs) = (true, true, 1);
    (cfg.stream.after_ms, cfg.stream.every_ms, cfg.stream.share_percent) = (0, 0, 100);
    let path = project.0.join("doc.tex");
    let source = std::fs::read_to_string(&path).unwrap();
    let document = |r: &Record| r["origin"] == "document";
    let sure = move |r: &Record| {
        document(r)
            && satex::linter::decided(r)
            && r["code"].as_str().and_then(|c| c.parse().ok()).is_some_and(satex::linter::certain)
    };
    let seen = std::rc::Rc::new(std::cell::RefCell::new((Vec::new(), None)));
    let then = {
        let seen = seen.clone();
        Box::new(move |prefix: Analysis| {
            let found: Vec<Record> = satex::linter::lint_prefix(&prefix).into_iter().filter(sure).collect();
            let mut seen = seen.borrow_mut();
            if !found.is_empty() {
                seen.1.get_or_insert(prefix.steps);
            }
            early::add(&mut seen.0, found);
        })
    };
    let (_, first) = early::lint(&source, &path, &cfg);
    let end = satex::analysis::machine::streaming(then, || Machine::analyze_build(&source, Some(&path), &cfg));
    let (mut shown, at) = seen.take();
    assert!(!first.is_empty(), "a finding before the run's first step");
    early::add(&mut shown, first);
    let last: Vec<Record> =
        satex::linter::lint_document(&end).into_iter().filter(|r| document(r) && satex::linter::decided(r)).collect();
    let gone = early::taken_back(&shown, &last, &end);
    assert!(gone.is_empty(), "shown and withdrawn: {:?}", messages(&gone.into_iter().cloned().collect::<Vec<_>>()));
    let said = messages(&shown);
    let there = messages(&last).iter().filter(|m| said.contains(m)).count();
    assert!(there * 10 >= last.len() * 9, "{there} of {}: {:?}", last.len(), messages(&last));
    // the preamble is most of this run's steps: the chapters' own come after it
    let at = at.expect("a finding of the run before its end");
    assert!(at < end.steps, "the first at step {at} of {}", end.steps);
}

/// Between two passes the reader has a whole pass, so it can split what stands from what may change.
/// Bug: nothing of pass 1 was handed on once it had ended.
#[test]
fn a_pass_that_another_follows_is_handed_on() {
    if !crate::support::installed() {
        return;
    }
    let body = "\\section{Two}\\label{two}\nSee \\ref{two}... and more.\n";
    let project = project("passed", &[("doc.tex", &document(body))]);
    let path = project.0.join("doc.tex");
    let source = std::fs::read_to_string(&path).unwrap();
    let seen = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let then = {
        let seen = seen.clone();
        Box::new(move |pass: &Analysis| seen.borrow_mut().push(messages(&satex::linter::lint_prefix(pass))))
    };
    satex::analysis::machine::passing(then, || Machine::analyze_build(&source, Some(&path), &crate::support::config()));
    let seen = seen.take();
    assert!(!seen.is_empty() && seen[0].iter().any(|m| m.contains("ellipsis-dots")), "{seen:?}");
}
