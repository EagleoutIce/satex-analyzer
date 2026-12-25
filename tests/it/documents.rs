//! Real documents, cut down: each must reach its `\end{document}`, read every
//! file it inputs, and stay inside a step budget. Failures are the to-do list.

use std::path::PathBuf;

use crate::support::{defined, installed, undefined};
use satex::analysis::facts::Severity;
use satex::analysis::machine::{Analysis, Machine};
use satex::engine::builtins::OccKind;

/// Steps a fixture may take. A fixture over it has its own budget below; those dated
/// 2026-11-04 or 2026-11-15 are 1.25 times the measured steps.
const STEP_BUDGET: u64 = 20_000_000;
/// Target 20M. Measured 43.2M on 2026-11-04 and 1.89M on 2026-11-24 (TL2025, TL2026),
/// reaching the end with no library error (4.01M on TL2026 while a cut kept l3fp's lists).
const CUT_LIBRARY_STEPS: u64 = 3_000_000;
const NOTEBOOK_A4_STEPS: u64 = 53_952_069;
/// Target 20M. Measured 44.2M on 2026-11-04.
const FLOAT_AFTER_TITLE_STEPS: u64 = 55_299_093;
/// Target 20M. Measured 32.5M on 2026-11-04.
const NOTECOLUMN_MA_STEPS: u64 = 40_597_274;
/// Target 20M. Measured 22.7M on 2026-11-15 with no diagnostics; budget 1.25 times that.
const NOTECOLUMN_SLNC_STEPS: u64 = 28_375_000;

/// Target 20M. Measured 32.7M on 2026-11-04 (seven forest trees, about 4.7M each).
const FOREST_OPTIONS_STEPS: u64 = 40_919_660;
/// Target 20M. Measured 22.9M on 2026-11-04 (six forest trees).
const FOREST_NAMES_STEPS: u64 = 28_658_778;
/// xint 2.0 (calx) builds its trig and log tables on load: 57M steps, ten times
/// xint 1.4, as pdflatex takes about nine times as long too.
const XINT_CALX_STEPS: u64 = 80_000_000;

/// Paths a breakable box of unknown height may hold: 12 on the fixture
/// (tcolorbox's split test arms, each in pgf's node code), plus room.
const SPLIT_BOX_PATHS: usize = 16;

/// Soul fixture forks: the `\\clearpage` article variant takes a few hundred
/// (soul's word loop); room for scrbook's page code.
const SOUL_CLEARPAGE_FORKS: u64 = 2_000;

/// Pointer fixture forks: 14 measured on 2026-12-12, with room. An unknown
/// file name storms to the line budget.
const CUT_POINTER_FORKS: u64 = 50;

/// Diagnostics that mean the run was cut short.
const CUT_CODES: [&str; 3] = ["limit-reached", "budget-exhausted", "analysis-ended-early"];

fn dir(id: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/documents").join(id)
}

/// Analyzes `<id>/<main>`, then checks the shared expectations. `also` names
/// files besides the `\input`s that must have been read.
fn check(id: &str, main: &str, also: &[&str]) -> Option<Analysis> {
    check_allowing(id, main, also, &[])
}

/// `check`, where the diagnostics coded `allowed` are expected, not failures.
fn check_allowing(id: &str, main: &str, also: &[&str], allowed: &[&str]) -> Option<Analysis> {
    check_within(id, main, also, allowed, STEP_BUDGET)
}

/// `check_allowing` with a per-fixture step budget.
fn check_within(id: &str, main: &str, also: &[&str], allowed: &[&str], budget: u64) -> Option<Analysis> {
    check_with(id, main, also, allowed, budget, |_| {})
}

/// `check_within` with the discovered config changed by `edit` first.
fn check_with(
    id: &str,
    main: &str,
    also: &[&str],
    allowed: &[&str],
    budget: u64,
    edit: impl Fn(&mut satex::project::config::Config),
) -> Option<Analysis> {
    let (analysis, source, root) = analyzed(id, main, edit)?;
    let mut failures = Vec::new();
    // Every path must reach the end: one that stops early leaves the marker maybe-defined.
    if !defined(&analysis, "SatexReachedEnd") {
        failures.push(format!(
            "\\SatexReachedEnd is {}: the end was not reached on every path",
            crate::support::presence(&analysis, "SatexReachedEnd")
        ));
    }
    for name in afters(&source) {
        if !defined(&analysis, &name) {
            failures.push(format!("\\{name} is undefined: the text after a construct was lost"));
        }
    }
    for key in labels(&source) {
        if !analysis.facts.occurrences.iter().any(|o| o.kind == OccKind::Label && o.key == key) {
            failures.push(format!("label {key} was not observed"));
        }
    }
    for name in inputs(&source).iter().map(String::as_str).chain(also.iter().copied()) {
        if !read(&analysis, name) {
            failures.push(format!("{name} is not among the analysis's files"));
        }
    }
    for d in &analysis.facts.diagnostics {
        if CUT_CODES.contains(&d.code) {
            failures.push(format!("diagnostic {}: {}", d.code, d.message));
        }
    }
    if analysis.untyped > 0 {
        failures.push(format!("{} untyped unknown texts made; every unknown is typed", analysis.untyped));
    }
    let steps = analysis.steps - analysis.load_steps;
    eprintln!("{id}/{main}: {steps} analysis steps, {} loading", analysis.load_steps);
    if steps >= budget {
        failures.push(format!("{steps} analysis steps ({} loading), budget {budget}", analysis.load_steps));
    }
    let own = |s: &satex::engine::tex::Span| {
        analysis.files.get(s.file as usize).is_some_and(|f| std::path::Path::new(&f.path).starts_with(&root))
    };
    let bad: Vec<_> = analysis
        .facts
        .diagnostics
        .iter()
        .filter(|d| !matches!(d.severity, Severity::Info | Severity::Imprecision | Severity::Assumption))
        .filter(|d| !allowed.contains(&d.code))
        .filter(|d| own(&d.span) || d.origin.as_ref().is_some_and(own))
        .collect();
    for d in bad.iter().take(10) {
        let f = analysis.files.get(d.span.file as usize).map_or("?", |f| f.short.as_str());
        failures.push(format!(
            "{} {} at {f}:{}:{}: {}",
            d.severity.as_str(),
            d.code,
            d.span.line,
            d.span.col,
            d.message
        ));
    }
    assert!(failures.is_empty(), "{id}:\n{}", failures.join("\n"));
    Some(analysis)
}

/// The analysis of `<id>/<main>` with its source and folder, unchecked.
/// `None` where TeX or a package it loads is missing.
fn analyzed(
    id: &str,
    main: &str,
    edit: impl Fn(&mut satex::project::config::Config),
) -> Option<(Analysis, String, PathBuf)> {
    if !installed() {
        return None;
    }
    let root = dir(id);
    let path = root.join(main);
    let source = std::fs::read_to_string(&path).expect("fixture source");
    if !crate::support::ships_what_it_loads(&root, &source) {
        return None;
    }
    let mut cfg = crate::support::discover(&root);
    cfg.cache.dir = Some(crate::support::scratch_dir(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/scratch").join(format!("documents-{id}")),
    ));
    edit(&mut cfg);
    crate::support::seed_kernel(&cfg);
    // A cut fails the fixture: an open one must not hold up the suite.
    cfg.limits.seconds = satex::project::config::Limits::default().seconds;
    let analysis = Machine::analyze(&source, Some(&path), &cfg);
    Some((analysis, source, root))
}

/// How often `code` was diagnosed.
fn count(analysis: &Analysis, code: &str) -> usize {
    analysis.facts.diagnostics.iter().filter(|d| d.code == code).count()
}

/// The files named by `\input{..}`, `\include{..}` and `\subfile{..}` in `source`.
fn inputs(source: &str) -> Vec<String> {
    let lines = || source.lines().filter(|l| !l.trim_start().starts_with('%'));
    ["\\input{", "\\include{", "\\subfile{"]
        .iter()
        .flat_map(|cmd| lines().flat_map(move |l| l.split(cmd).skip(1).filter_map(|r| r.split('}').next())))
        .map(str::to_string)
        .collect()
}

/// The `\After..` macros `source` defines with `\gdef`: each marks the
/// text right after a construct.
fn afters(source: &str) -> Vec<String> {
    source
        .split("\\gdef\\")
        .skip(1)
        .filter_map(|r| r.split('{').next())
        .filter(|n| n.starts_with("After"))
        .map(str::to_string)
        .collect()
}

/// The keys of the `\label`s in `source`.
fn labels(source: &str) -> Vec<String> {
    source.split("\\label{").skip(1).filter_map(|r| r.split('}').next()).map(str::to_string).collect()
}

fn read(analysis: &Analysis, name: &str) -> bool {
    let name = if name.contains('.') { name.to_string() } else { format!("{name}.tex") };
    analysis.files.iter().any(|f| f.path.ends_with(&name))
}

/// One `#[test]` per fixture: `name(id, main, files also read…)`.
macro_rules! fixtures {
    ($($(#[$doc:meta])* $name:ident($id:literal, $main:literal $(, $also:literal)*);)*) => {$(
        $(#[$doc])*
        #[test]
        fn $name() {
            check($id, $main, &[$($also),*]);
        }
    )*};
}

/// Like [`fixtures!`], and the run keeps to three paths at most.
macro_rules! peak_fixtures {
    ($($(#[$doc:meta])* $name:ident($id:literal, $main:literal);)*) => {$(
        $(#[$doc])*
        #[test]
        fn $name() {
            let Some(a) = check($id, $main, &[]) else { return };
            assert!(a.peak_paths <= 3, "{} paths", a.peak_paths);
        }
    )*};
}

fixtures! {
    /// Floats of unknown height before a forced break: `\@xnext` reads the
    /// first `\@elt` of a list that is one of several, past the fork budget.
    three_floats_before_a_pagebreak_end_cleanly("float_three_pagebreak", "main.tex");
    /// pgfmath parsing a random count: each digit place is read on its own path,
    /// and those paths never join during the read (explore.rs `digits_apart`).
    pgfmath_parses_a_random_count_below_twenty("pgfmath_count_small", "main.tex");
    pgfmath_parses_a_random_count_of_five_digits("pgfmath_count_wide", "main.tex");
    pgfmath_parses_a_signed_random_count_and_adds("pgfmath_count_signed", "main.tex");
    /// `\the` of an unbounded box width prints typed digits, a point, fraction
    /// digits and `pt`: pgfmath reads it without the octal arm (exec.rs `printed_dimen`).
    pgfmath_parses_a_printed_box_width("pgfmath_printed_box_width", "main.tex");
    /// A number, an operator, then a printed width: pgfmath walks the width digit
    /// by digit with `+` on its stack. Bug: the one-digit arm kept the whole
    /// number's token, so a join restored its interval and a multi-digit token stood as one character.
    pgfmath_adds_to_a_printed_width("pgfmath_adds_to_a_printed_width", "main.tex");
    /// A `-` before typed digits: the number's `-` arm reads its magnitude.
    pgfmath_negates_a_box_width("pgfmath_negated_box_width", "main.tex");
    /// A box width read back and doubled: the sign and the first digit of
    /// the result stay typed through pgfmath's second parse.
    pgfmath_reparses_a_box_width_times_two("pgfmath_reparse_box_width_times_two", "main.tex");
    tikz_figure_with_math_nodes_t3("tikz_t3", "main.tex");
    tikz_figure_with_fit_node_in_resizebox_b("tikz_fit_b", "main.tex");
    tikz_picture_in_resizebox_v2("tikz_resizebox_v2", "main.tex");
    includegraphics_of_pdf_banner("includegraphics", "main.tex", "title-banner-image.pdf");
    tikz_notebook_environment_from_input_file("notebook", "main.tex");
    expl3_hex_string_to_utf16_conversion_h4("expl3_hex_h4", "main.tex");
    expl3_hex_string_with_empty_target_encoding_h6("expl3_hex_h6", "main.tex");
    /// A math label `$A_1$` sizes a node exactly; the frame around the
    /// bounding box then parses known numbers.
    tikz_frame_around_math_label("tikz_math_label", "main.tex");
    tikz_custom_shape_and_saveboxes_ma("tikz_shapes_ma", "mwe.tex");
    tikz_styles_forest_and_dataflow_savebox("forest_savebox", "mwe.tex");
    tcolorbox_with_tikz_overlay_fse("tcolorbox_fse", "mwe.tex");
    /// A breakable box at the top of the page: tcolorbox reads the page room
    /// (tcbbreakable.code.tex, `\tcb@comp@h@page`), and pgf draws the frame.
    tcolorbox_breakable_without_overlay("tcolorbox_breakable_plain", "mwe.tex");
    /// A `\ref` to a label not yet written, inside tikz nodes: `??` is exact text.
    tikz_node_with_a_ref("tikz_node_with_ref", "mwe.tex");
    /// `\Cref` of a macro that is one of two labels: each `\csname r@..`
    /// is one of their names, never `\relax`, so cleveref's stack pops.
    cleveref_ref_to_one_of_two_labels("cleveref_one_of_labels", "main.tex");
    /// Three notecolumn notes read back from the `.slnc` file the first
    /// build run wrote: the read loop takes each line exactly, so no note
    /// text runs as code inside it.
    notecolumn_notes_read_back("notecolumn_read_back", "main.tex");
    /// A shipout runs `\pdfstringdef` on `\thepage`, and a page number nothing bounds
    /// above is still digits. Bug: hyperref's string pipeline (`\HyPsd@RemoveBraces`,
    /// `\HyPsd@DoConvert`) reported runaway arguments pdflatex never has; a note column's second run hits this.
    hyperref_page_number_nothing_bounds("hyperref_unknown_page", "mwe.tex");
    /// An arrow tip toward a point with an unknown coordinate.
    tikz_arrow_to_an_unknown_point("tikz_arrow_to_unknown_point", "mwe.tex");
    /// An undefined name in a node's formula: the node's size must stay known.
    tikz_node_with_an_undefined_name_in_math("tikz_node_undefined_in_math", "mwe.tex");
    /// PNG images scaled to keep their aspect ratio inside beamer columns.
    beamer_raster_images_scaled_to_their_aspect("beamer_raster_images", "mwe.tex");
    /// A deferred `\protected@write` is expanded at `\shipout` (tex.web
    /// § 1370): a counter the shipout hook steps is written as it is then.
    deferred_write_expands_at_shipout("deferred_write_at_shipout", "mwe.tex");
}

fixtures! {
    /// The edges library: `forked edges`, `folder` and a directory tree.
    forest_edges_library("forest_libraries", "mwe.tex");
    forest_linguistics_library("forest_linguistics", "mwe.tex");
    /// A math node with a superscript (`V$'$`) beside a sibling and above children: its box
    /// leaves the packing unknown, pgfmath errs in library code (open root R1).
    forest_math_node_with_superscript("forest_math_content", "mwe.tex");
}

/// forest as documents use it: `for tree`, `s sep`, `l sep`, `edge`, `grow'`, `tier`,
/// `delay`, `before typesetting nodes`, a `\forestset` style. Seven trees.
#[test]
fn forest_options_and_stages() {
    check_within("forest_options", "mwe.tex", &[], &[], FOREST_OPTIONS_STEPS);
}

/// `name`, relative nodes (`!u`, `!r1`), `tikz` per node, `\Forest`, `.wrap pgfmath arg`.
#[test]
fn forest_names_and_relative_nodes() {
    check_within("forest_names", "mwe.tex", &[], &[], FOREST_NAMES_STEPS);
}

/// memoize ships its extern with `\pdf@primitive\shipout` (memoize.sty
/// `\mmz@shipout@extern`). Pins: a frozen `\pdfprimitive` re-froze `\shipout`
/// until limits.memory stopped the run, and a `.memo` line starting with `\begin`
/// made `tikzpicture` look like a citation.
#[test]
fn memoize_ships_an_extern_and_cites_nothing() {
    let Some(analysis) = check("memoize_extern", "main.tex", &[]) else { return };
    let cites: Vec<_> = analysis.facts.occurrences.iter().filter(|o| o.kind == OccKind::Cite).map(|o| &o.key).collect();
    assert!(cites.is_empty(), "cited: {cites:?}");
}

/// The md5 sums naming the memos of the `memoize_pictures` fixture's two pictures, in order.
const MEMO_PICTURES: [&str; 2] = ["12A6F4D53C2B126731CA304386EB3517", "A1C333FB3D8D176A2B438AD2380CD847"];

/// The width the context memo of the picture named `md5` records for its extern.
fn memo_width(md5: &str) -> String {
    let memos = std::fs::read_dir(dir("memoize_pictures").join("main.memo.dir")).expect("the memo directory");
    let memo = memos.flatten().map(|e| e.path()).find(|p| {
        let name = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
        name.starts_with(&format!("{md5}-")) && name.ends_with(".memo")
    });
    let text = std::fs::read_to_string(memo.expect("a context memo")).expect("its text");
    text.split("\\hbox {").nth(1).and_then(|rest| rest.split('}').next()).expect("the extern's width").to_string()
}

/// Analyzes the `memoize_pictures` fixture in scratch copy `name`, with `edits` applied
/// and the memos whose names contain a `drop` entry deleted. Returns the analysis, each
/// picture's width (`\FirstWidth`, `\SecondWidth`), and the code memos written
/// (memoize writes one only for a compiled picture, memoize.sty `\mmz@write@cmemo`).
fn memoize_pictures(name: &str, edits: &[(&str, &str)], drop: &[&str]) -> Option<(Analysis, [String; 2], Vec<String>)> {
    if !installed() {
        return None;
    }
    let root = crate::support::tmp_root().join(name);
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("main.memo.dir")).unwrap();
    for entry in std::fs::read_dir(dir("memoize_pictures").join("main.memo.dir")).unwrap().flatten() {
        if !drop.iter().any(|d| entry.file_name().to_string_lossy().contains(d)) {
            std::fs::copy(entry.path(), root.join("main.memo.dir").join(entry.file_name())).unwrap();
        }
    }
    let mut source = std::fs::read_to_string(dir("memoize_pictures").join("main.tex")).unwrap();
    if !crate::support::ships_what_it_loads(&root, &source) {
        return None;
    }
    for (from, to) in edits {
        assert!(source.contains(from), "the fixture holds `{from}`");
        source = source.replace(from, to);
    }
    let path = root.join("main.tex");
    std::fs::write(&path, &source).unwrap();
    let mut cfg = crate::support::config();
    // One cache for all cases (same packages; the document cache keys on the source),
    // wiped once per process since the cases run in parallel.
    static CACHE: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    cfg.cache.dir = Some(
        CACHE
            .get_or_init(|| {
                crate::support::scratch_dir(
                    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/scratch/documents-memoize_pictures"),
                )
            })
            .clone(),
    );
    crate::support::seed_kernel(&cfg);
    let analysis = Machine::analyze(&source, Some(&path), &cfg);
    assert!(defined(&analysis, "SatexReachedEnd"), "the end was not reached");
    let widths = ["FirstWidth", "SecondWidth"].map(|w| crate::support::body(&analysis, w));
    let mut written: Vec<String> = (analysis.written.iter().map(|(n, _)| n.rsplit('/').next().unwrap_or(n)))
        .filter(|n| n.ends_with(".memo") && !n.contains('-'))
        .map(str::to_string)
        .collect();
    written.sort();
    written.dedup();
    let _ = std::fs::remove_dir_all(&root);
    Some((analysis, widths, written))
}

/// memoize names a picture's memo by the md5 sum of its code (memoize.sty `\Memoize`,
/// `\mmz@cmemo@path`). Given the memos and externs of the last pdflatex build, satex, like
/// pdflatex, includes each extern at its recorded width and runs no picture's code.
/// Pins: an unchanged picture costs only its memo.
#[test]
fn a_memoized_picture_is_read_from_its_memo() {
    let Some((_, widths, written)) = memoize_pictures("memoize-present", &[], &[]) else { return };
    assert_eq!(widths, MEMO_PICTURES.map(memo_width));
    assert!(written.is_empty(), "compiled although memoized: {written:?}");
}

/// A stale memo: the edited first picture's md5 names no memo, so memoize and satex
/// both compile it, and the old memo is never read. Pins the md5 check: a memo is
/// trusted only for the code satex sees.
#[test]
fn an_edited_picture_is_compiled_not_read_from_the_old_memo() {
    let edit = [("rectangle (2,1)", "rectangle (3,1)")];
    let Some((_, widths, written)) = memoize_pictures("memoize-stale", &edit, &[]) else { return };
    assert_ne!(widths[0], memo_width(MEMO_PICTURES[0]), "the old memo's width was used");
    assert_eq!(written.len(), 1, "one picture compiled: {written:?}");
    assert!(!written[0].starts_with(MEMO_PICTURES[0]), "the old memo was written again");
}

/// Memos missing (externs deleted too): memoize compiles both pictures and writes their
/// memos under the same md5 sums. Pins the no-memo path.
#[test]
fn pictures_without_memos_are_compiled_and_memoized() {
    let Some((_, _, written)) = memoize_pictures("memoize-missing", &[], &MEMO_PICTURES) else { return };
    let expected: Vec<String> = MEMO_PICTURES.iter().map(|m| format!("{m}.memo")).collect();
    assert_eq!(written, expected);
}

/// An edit to one picture leaves the other memoized: only the edited one compiles.
/// Pins that the memo key is per picture.
#[test]
fn an_edit_to_one_picture_leaves_the_others_memoized() {
    let edit = [("circle (1)", "circle (2)")];
    let Some((_, widths, written)) = memoize_pictures("memoize-one-edit", &edit, &[]) else { return };
    assert_eq!(widths[0], memo_width(MEMO_PICTURES[0]));
    assert_eq!(written.len(), 1, "only the edited picture compiled: {written:?}");
    assert!(!MEMO_PICTURES.iter().any(|m| written[0].starts_with(m)), "an old memo was written: {written:?}");
}

/// Math nodes typeset only their contents, as pdftotext reads `x2 1 2 yi`.
/// Unknown packing typesets stray `pt` text (open root R1).
#[test]
fn forest_math_nodes_typeset_only_their_contents() {
    let Some(analysis) = check("forest_math_nodes", "mwe.tex", &[]) else { return };
    let rows = satex::queries::query::run(
        &analysis,
        satex::queries::query::Query::Typeset,
        &satex::queries::query::Filter::Always,
    );
    let texts: Vec<&str> = rows.iter().filter_map(|r| r.get("detail").and_then(|d| d.as_str())).collect();
    assert!(texts.iter().all(|t| !t.contains("pt")), "{texts:?}");
}

/// A footnote in the box: its mark, a script with no nucleus (tex.web
/// § 1176), and its insert, no breakpoint (§ 866), keep the box's size
/// known, so pgfmath misreads nothing.
#[test]
fn tcolorbox_with_a_footnote_in_a_list_item_ends() {
    let found = check_allowing("tcolorbox_footnote_in_list", "mwe.tex", &[], &[]);
    let Some(analysis) = found else { return };
    assert_eq!(count(&analysis, "fault-contained"), 0);
}

/// A breakable box of unknown height closes every group it opens, so a
/// node's saved anchors stay local (fse: later figures summarized on them).
#[test]
fn tcolorbox_of_unknown_height_keeps_its_anchors_local() {
    let Some(analysis) = check("tcolorbox_unknown_height_anchors", "mwe.tex", &[]) else { return };
    assert!(undefined(&analysis, "southwest"), "\\southwest leaked out of the box's groups");
}

/// Unknown text in a pgfkeys key name: pgfkeys strips the path's last `/`
/// with `#1/\relax`, so a key holds `\relax` only with control sequences in its
/// text. Bug pinned: the split loop runs out of paths, the strip reads on past
/// `\relax\fi` (`unforked-argument-end`), and `\ifcsname pgfk@…` meets that
/// `\relax` (missing-endcsname at pgfkeys.code.tex:214). Gap of the
/// unknown-height tcolorbox reds (key `skin@`, a widened state).
/// Fixed by joins that keep the end a whole text shares (`keep_ends`): the path stays one that ends in `/`.
#[test]
fn a_pgfkeys_key_of_unknown_text_keeps_its_name_whole() {
    // The fixture's stub is its source of unknown text: the suite clears stubs.
    let stubs = crate::support::settings(&dir("pgfkeys_key_of_unknown_text")).stubs;
    check_with("pgfkeys_key_of_unknown_text", "main.tex", &[], &[], STEP_BUDGET, |cfg| cfg.stubs = stubs.clone());
}

/// Mutations of the box above: known height, a nested box, and anchors
/// read by pictures before and after it. None leaves \southwest defined.
fn box_anchors_stay_local(main: &str) {
    let Some(analysis) = check("tcolorbox_anchor_variants", main, &[]) else { return };
    assert!(undefined(&analysis, "southwest"), "\\southwest leaked out of the groups ({main})");
}

#[test]
fn tcolorbox_of_known_height_keeps_its_anchors_local() {
    box_anchors_stay_local("known.tex");
}

#[test]
fn nested_tcolorbox_of_unknown_height_keeps_its_anchors_local() {
    box_anchors_stay_local("nested.tex");
}

#[test]
fn pictures_around_a_tcolorbox_keep_their_anchors_local() {
    box_anchors_stay_local("before_after.tex");
}

/// Several paths, split before a macro by how many groups they opened, meet
/// one undecided `\ifdim` inside it. Loop detection counts such siblings as
/// passes (the second root of the unknown-height tcolorbox: node anchor code
/// they met was summarized there, and its anchors leaked). Pins that the
/// siblings converge without losing the code after the conditional or the
/// macro's group: their stacks widen below the macro's own group, and a
/// sibling's call is not counted as a deeper round (which cut `\clamp`).
#[test]
fn sibling_paths_meeting_one_conditional_keep_the_code_after_it() {
    let Some(analysis) = check("sibling_paths_meet_one_head", "main.tex", &[]) else { return };
    assert!(undefined(&analysis, "southwest"), "\\southwest leaked out of its group");
    assert_eq!(count(&analysis, "recursion-widened"), 0, "a sibling's call was cut as a deeper round");
}

fixtures! {
    tikz_bent_path_on_background_layer("tikz_bend_pingus", "mwe.tex");
    tikz_bend_to_a_point_of_unknown_width_closes_the_picture("tikz_bend_unknown_width", "main.tex");
    notecolumn_slnc_at_cleardoublepage_koma("notecolumn_slnc_koma", "mwe.tex", "mwe.slnc");
    input_path_extended_with_etoolbox_appto("input_path_appto", "main.tex");
    resizebox_tikz_scopes_keep_font_known("fontenc_after_preamble", "main.tex");
    notecolumn_read_loop_at_frontmatter_clearpage("notecolumn_read_loop", "mwe.tex", "mwe.slnc");
    notecolumn_clear_with_unknown_page_height("notecolumn_unknown_height", "mwe.tex");
}

// Gobblers must stop at their real end: text after them is never lost.

fixtures! {
    gobble_listings_stop_at_their_delimiter("gobble_listings", "main.tex", "code.c");
    gobble_comment_environments_stop_at_their_end("gobble_comment", "main.tex");
    gobble_environ_body_stops_at_its_end("gobble_environ", "main.tex");
    gobble_verbatim_stops_at_its_delimiter("gobble_verbatim", "main.tex");
    gobble_with_unknown_catcodes_and_comments_never_reads_past_the_end("gobble_unknown", "main.tex");
    gobble_verbatim_of_unknown_environment_name_stops_at_its_end("gobble_unknown_name", "main.tex");
    gobble_lstinline_with_unknown_delimiter_stops_at_its_end("gobble_unknown_delim", "main.tex");
}

/// A missing `\lstinputlisting` file asks the terminal for a name, which
/// ends a nonstop run (tex.web § 484): the text before it is read, and
/// the end is said.
#[test]
fn gobble_lstinputlisting_of_missing_file_halts_the_run() {
    if !installed() {
        return;
    }
    let root = dir("gobble_listings_missing");
    let path = root.join("main.tex");
    let source = std::fs::read_to_string(&path).expect("fixture source");
    let cfg = crate::support::discover(&root);
    let analysis = Machine::analyze(&source, Some(&path), &cfg);
    assert!(defined(&analysis, "BeforeMissing"));
    assert!(analysis.facts.diagnostics.iter().any(|d| d.code == "terminal-read-fatal"));
}

fixtures! {
    pdfcomment_markup_in_math_with_unknown_positions("pdfcomment_math", "main.tex");
    pdfcomment_markup_in_math_with_aux_positions("pdfcomment_math_aux", "main.tex");
    pgfmath_seed_from_unknown_random_seed("pgfmath_random_seed", "mwe.tex");
    pgfmath_operator_on_unknown_integer_and_rounded_strut_node("pgfmath_unknown_operand", "mwe.tex");
}

/// xinttrig's `\xintdeffloatfunc @Arg` nests expansion about 80 levels
/// deep, far inside TeX's limits: no nesting may be given up.
#[test]
fn xintexpr_loads_without_giving_up_nesting() {
    check_within("xintexpr_deep_nesting", "main.tex", &[], &[], XINT_CALX_STEPS);
    if !installed() {
        return;
    }
    let root = dir("xintexpr_deep_nesting");
    let path = root.join("main.tex");
    let source = std::fs::read_to_string(&path).expect("fixture source");
    let cfg = crate::support::discover(&root);
    let analysis = Machine::analyze(&source, Some(&path), &cfg);
    let widened: Vec<_> = analysis.facts.diagnostics.iter().filter(|d| d.code == "nesting-widened").collect();
    assert!(widened.is_empty(), "{}", widened.iter().map(|d| d.message.as_str()).collect::<Vec<_>>().join("\n"));
}

fixtures! {
    /// A node with `text width`, `align=center` and rounded corners: its text
    /// box has a known size, so the corners are computed, not forked over.
    tikz_centered_text_width_node_with_rounded_corners("tikz_centered_text_width_node", "main.tex");
    /// A bent path to a signal node holding centered `~~~~`: a known size.
    tikz_bend_to_signal_node_with_tildes("tikz_bend_to_signal_node", "main.tex");
    /// A picture in a graph node's math: `\raise` of its box in a formula
    /// keeps the formula's size. It lost it, and the arrow to a node of
    /// unknown width forked the pgfmath operator stack 10k times.
    tikz_graph_node_with_a_picture_in_math("tikz_graph_nested_math_picture", "main.tex");
}

// Termination: every loop point is summarized at most once per entry cap,
// live paths stay within `limits.paths`, and nothing ends early.

#[test]
fn loop_with_unknown_bound_is_summarized() {
    let Some(a) = check("loop_count_random", "main.tex", &[]) else { return };
    assert_eq!(count(&a, "unbalanced-path"), 0);
}

peak_fixtures! {
    mutual_recursion_with_unknown_bound_is_summarized_once("loop_mutual_random", "main.tex");
}

#[test]
fn csname_of_unknown_text_keeps_its_endcsname() {
    let Some(a) = check("csname_unknown_mt", "main.tex", &[]) else { return };
    assert_eq!(count(&a, "filename-missing-endcsname"), 0);
}

#[test]
fn map_over_unknown_token_list_is_summarized_once() {
    let Some(a) = check("expl_map_unknown_text", "main.tex", &[]) else { return };
    let strays: Vec<_> = a
        .facts
        .diagnostics
        .iter()
        .filter(|d| d.message.contains("\\fi") || d.message.contains("\\endcsname"))
        .filter(|d| !matches!(d.severity, Severity::Info | Severity::Imprecision | Severity::Assumption))
        .map(|d| d.message.clone())
        .collect();
    assert!(strays.is_empty(), "{strays:?}");
}

/// The map defines its body under the name its unknown depth spells, then
/// calls that name: the same number, so the same name, and the body runs.
#[test]
fn map_of_unknown_depth_calls_the_body_it_defined() {
    let Some(a) = check("expl_map_unknown_depth", "main.tex", &[]) else { return };
    assert!(defined(&a, "fooa") && defined(&a, "foob"), "the map's body did not run on each item");
}

peak_fixtures! {
    pgfmath_of_unknown_integer_stays_a_number("pgfmath_unknown_seed", "main.tex");
}

peak_fixtures! {
    /// A float and a `\pagebreak` in one line: all three forced breaks reach the page.
    float_and_pagebreak_in_one_line_place_the_float("float_pagebreak", "known.tex");
    /// Floats of unknown height around a forced break join where they are placed.
    floats_of_unknown_height_around_a_pagebreak_keep_few_paths("float_pagebreak", "unknown.tex");
}

/// The fixture's raised errors: LaTeX's own (`Float(s) lost`) are no diagnostics.
fn raised(a: &Analysis) -> Vec<&str> {
    a.facts.raised.iter().map(|r| r.text.as_str()).collect()
}

/// Seven floats in one paragraph: all fourteen forced breaks reach the page.
#[test]
fn floats_in_one_paragraph_all_reach_the_page() {
    let Some(a) = check("float_queue", "known.tex", &[]) else { return };
    assert!(raised(&a).is_empty(), "{:?}", raised(&a));
}

/// Floats of unknown height, a patched `\@xfloat`, wide floats and a
/// `\clearpage`: every `\@currbox` is a box and no float is lost.
#[test]
fn floats_of_unknown_height_keep_their_boxes() {
    let Some(a) = check("float_queue", "main.tex", &[]) else { return };
    assert!(raised(&a).is_empty(), "{:?}", raised(&a));
}

/// tabularx sets its table once per trial width and stops when the box is as wide as asked. A
/// `\multicolumn` row left that width unknown, so the trials became a loop no test decided, and
/// xcolor's row colours then forked in every row of every pass (99M steps for 21 rows, false
/// errors from the cut). With the spanned cell's width followed (tex.web §§ 801-803) the trials
/// are counted as TeX counts them.
#[test]
fn tabularx_with_a_spanned_row_decides_its_trials() {
    let Some(a) = check("tabularx_spanned_row", "main.tex", &[]) else { return };
    assert_eq!(a.forks, 0, "the trial widths are known");
}

#[test]
fn repeated_undecided_ifx_stays_within_the_path_limit() {
    let Some(a) = check("crowd_ifx_unknown", "main.tex", &[]) else { return };
    assert!(a.peak_paths <= usize::from(a.settings.limits.paths), "{} paths", a.peak_paths);
    assert_eq!(count(&a, "undecided-loop"), 0);
}

/// soul's `\ul` on a hyphenated word leaves `\pagetotal` any, so `\cleardoublepage`
/// in `\AtEndDocument` runs the output routine on an unknown page, and `page_arm`
/// assumes arms there. A loop the arm repeats (`\@killglue` in `\put`) exits
/// instead of cutting, and a later cut widens only its own rounds. Before, the page
/// counters, expl3's map depth and the font size went any, and the run timed out.
#[test]
fn soul_hyphenated_word_then_clearpage_ends() {
    let Some(a) = check("soul_hyphenated_then_clearpage", "main.tex", &[]) else { return };
    assert!(a.forks <= SOUL_CLEARPAGE_FORKS, "{} forks", a.forks);
    let kernel: Vec<String> = a
        .facts
        .diagnostics
        .iter()
        .filter(|d| d.code == "recursion-widened")
        .filter(|d| a.files.get(d.span.file as usize).is_some_and(|f| f.short.ends_with("latex.ltx")))
        .map(|d| d.message.clone())
        .collect();
    assert!(kernel.is_empty(), "{kernel:?}");
}

#[test]
fn rule_of_unknown_height_before_clearpage() {
    let Some(a) = check("vrule_unknown_height", "main.tex", &[]) else { return };
    assert!(count(&a, "recursion-widened") <= 1, "{}", count(&a, "recursion-widened"));
}

/// `\catcode<unknown>=11` from a summarized loop is assumed to miss
/// `\ { }` (`unknown-char-catcode`), so the `\include` reads its file.
/// Both `\u` and `\z` loop forever in TeX, so each is reported as
/// `endless-loop` before it is summarized.
#[test]
fn include_after_unknown_char_catcode_loop_is_read() {
    check_allowing("catcode_loop_include", "main.tex", &["ch1"], &["endless-loop"]);
}

/// A recursion cut inside a group that set `\escapechar` before it began:
/// only what the recursion wrote is widened, so `\escapechar` stays -1. The
/// recursion is on a path the run cannot decide: on TeX's own path it ends the run.
#[test]
fn cut_widens_only_what_the_recursion_wrote() {
    if !installed() {
        return;
    }
    let path = dir("cut_keeps_earlier_writes").join("mwe.tex");
    let source = std::fs::read_to_string(&path).expect("fixture source");
    let a = Machine::analyze(&source, Some(&path), &crate::support::discover(&dir("cut_keeps_earlier_writes")));
    assert!(defined(&a, "SatexReachedEnd") && undefined(&a, "EscapeWidened"));
}

/// `\def\z{\z}\z` loops forever in TeX (tex.web § 390), so it is
/// reported as an `endless-loop`, summarized, and the `\include` still
/// reads its file.
#[test]
fn include_after_endless_macro_is_read() {
    check_allowing("include_after_loop", "main.tex", &["ch1"], &["endless-loop"]);
}

/// Unknown catcodes from a summarized loop miss `{` and `}`
/// (`unknown-char-catcode`), so no `}` closes a group never opened.
#[test]
fn unknown_char_catcode_keeps_braces() {
    check_allowing("catcode_loop_braces", "main.tex", &[], &["endless-loop"]);
}

/// A loop summarized inside `\begingroup\let\protect\string ... \endgroup`:
/// the group closes, `\protect` is back, and the `\include` reads its file.
#[test]
fn group_around_summarized_loop_closes_before_include() {
    let Some(a) = check("group_cut_include", "main.tex", &["ch1"]) else { return };
    assert!(undefined(&a, "ProtectLeaked"));
}

/// A recursion cut while its levels stand in groups opened and
/// closed through macros: the cut closes exactly the groups its dropped
/// levels opened, by identity, so the code after it runs at its own depth.
/// pdfTeX holds 255 group levels, so the recursion stays below them and the bound is lowered.
#[test]
fn cut_recursion_closes_macro_groups() {
    let edit = |cfg: &mut satex::project::config::Config| cfg.limits.expansion_depth = 64;
    let Some((a, ..)) = analyzed("loop_macro_groups", "mwe.tex", edit) else { return };
    assert!(a.facts.diagnostics.iter().any(|d| d.code == "limit-reached"), "the recursion is cut");
    assert!(defined(&a, "SatexReachedEnd") && undefined(&a, "Leaked"));
}

/// A branch met once shallow and then deeper in one call is no loop pass:
/// no group its caller opened is unwound, so no group closer goes astray.
#[test]
fn loop_entry_met_deeper_keeps_caller_groups() {
    let Some(a) = check("loop_entry_deeper_groups", "mwe.tex", &[]) else { return };
    assert_eq!((count(&a, "endless-loop"), count(&a, "mismatched-group")), (0, 0));
}

/// A chapter of long `\loop`s overruns the line budget twice, inside
/// `\include{ch1}`. The cut drops the loop it stands in, even though its lists
/// hold the loop body: no loop runs past its cut and no conditional stays open,
/// and the later chapters are read. Bug: the cut kept `\iterate`'s list (library
/// code holding the document's text) as the document's command, mid-command, so
/// the loop ran on, `\include`'s `\fi` came extra and later file names were garbage.
#[test]
fn cut_inside_include_reads_the_later_chapters() {
    if !installed() {
        return;
    }
    let root = dir("cut_inside_include");
    let path = root.join("main.tex");
    let source = std::fs::read_to_string(&path).expect("fixture source");
    let a = Machine::analyze(&source, Some(&path), &crate::support::discover(&root));
    for name in ["SatexReachedEnd", "ReadSecond", "ReadThird"] {
        assert!(defined(&a, name), "\\{name} is {}", crate::support::presence(&a, name));
    }
    assert!(read(&a, "ch2") && read(&a, "ch3"));
    // Only the cuts' own warnings: no `extra-fi`, no garbage file names.
    let bad: Vec<_> = a
        .facts
        .diagnostics
        .iter()
        .filter(|d| d.severity == Severity::Warning)
        .filter(|d| d.code != "stalled-line-skipped")
        .map(|d| format!("{} {}", d.code, d.message))
        .collect();
    assert!(bad.is_empty(), "{bad:#?}");
    // The second build run reads the `.aux` the cut left unknown, so `\include{ch2}`
    // walks a file name of unknown text. An arm where expl3 errs is satex's split,
    // not a certain error.
    let build = Machine::analyze_build(&source, Some(&path), &crate::support::discover(&root));
    let errors: Vec<_> = satex::linter::lint(&build)
        .into_iter()
        .filter(|f| f.get("severity").and_then(|s| s.as_str()) == Some("error"))
        .map(|f| format!("{:?} {:?}", f.get("code"), f.get("message")))
        .collect();
    assert!(errors.is_empty(), "{errors:#?}");
}

/// A 300-long `\fp_set:Nn` line runs past the line budget inside a figure, cut
/// while l3fp's parser holds the document's `1.5` and `0.5` as data. The cut
/// drops the whole call; only a list that called the document's text (`\include`)
/// reads on. Bug: a library list was kept for merely holding document tokens, so
/// satex read on inside `\__fp_parse:n` with its outer calls gone, and the parser
/// ran over the leftovers for thousands of forks and false library errors (a
/// tikz-sankey diagram past the budget took 164k forks).
#[test]
fn cut_inside_library_call_drops_the_call() {
    if !installed() {
        return;
    }
    let root = dir("cut_inside_library_call");
    let path = root.join("main.tex");
    let source = std::fs::read_to_string(&path).expect("fixture source");
    let a = Machine::analyze(&source, Some(&path), &crate::support::discover(&root));
    assert!(defined(&a, "SatexReachedEnd"), "{}", crate::support::presence(&a, "SatexReachedEnd"));
    assert_eq!(count(&a, "caused-library-error"), 0, "{:#?}", codes(&a));
    let steps = a.steps - a.load_steps;
    assert!(steps < CUT_LIBRARY_STEPS, "{steps} analysis steps, budget {CUT_LIBRARY_STEPS}");
}

/// A `\clist_map_inline:nn` over 400 of the document's items runs past the line
/// budget. Wherever the cut lands, l3clist's list below it holds the unmapped items
/// beside its own tokens. The cut drops the whole map, so its line costs one budget.
/// Bug: a library list holding document tokens was kept as if it called the
/// document's text, so the map read on over the rest of the items until the budget
/// cut it again (on TL2026 the l3fp parser of [`cut_inside_library_call_drops_the_call`]
/// went the same way: 4.0M steps and 36 paths, where TL2025 cut elsewhere and took 1.9M).
#[test]
fn cut_inside_a_map_over_document_items_drops_the_map() {
    if !installed() {
        return;
    }
    let root = dir("cut_inside_library_map");
    let path = root.join("main.tex");
    let source = std::fs::read_to_string(&path).expect("fixture source");
    let cfg = crate::support::discover(&root);
    let a = Machine::analyze(&source, Some(&path), &cfg);
    assert!(defined(&a, "SatexReachedEnd"), "{}", crate::support::presence(&a, "SatexReachedEnd"));
    // The document without the map: what the other lines cost.
    let rest: String = source.lines().filter(|l| !l.contains("clist_map")).map(|l| format!("{l}\n")).collect();
    let b = Machine::analyze(&rest, Some(&path), &cfg);
    let line = (a.steps - a.load_steps).saturating_sub(b.steps - b.load_steps);
    // One budget, and what the cut leaves to read: less than half another.
    let budget = cfg.limits.line_steps;
    assert!(
        line < budget + budget / 2,
        "the map's line took {line} steps, its budget {budget}: it read on after the cut"
    );
}

/// [`cut_inside_library_call_drops_the_call`], then `\fp_use:N` of the fp variable
/// the cut widened. Its hull is class text without l3fp's delimiters, so
/// `\__fp_to_decimal:w` runs away to the end of the file on every arm: no path is
/// left, `\end{document}` was eaten, and `missing-end` is false. The widened fp
/// keeps its kind's shape (`variable-kind-shape`): the ends l3fp's constants share
/// around typed text.
#[test]
fn cut_widened_fp_read_back_reaches_the_end() {
    if !installed() {
        return;
    }
    let root = dir("cut_widened_fp_read");
    let path = root.join("main.tex");
    let source = std::fs::read_to_string(&path).expect("fixture source");
    let a = Machine::analyze(&source, Some(&path), &crate::support::discover(&root));
    assert!(defined(&a, "SatexReachedEnd"), "{}", crate::support::presence(&a, "SatexReachedEnd"));
    assert_eq!(count(&a, "missing-end"), 0, "{:#?}", codes(&a));
    let meaning = a.interner.lookup("l_tmpa_fp").map(|sym| a.env.meaning(sym));
    let text = meaning.as_ref().and_then(|m| m.as_macro()).map(|m| m.replacement_text.rc()).unwrap_or_default();
    let fp = satex::engine::tex::detokenize(&text, &a.interner);
    assert!(fp.starts_with("\\s__fp \\__fp_chk:w "), "the fp lost its shape: {fp}");
}

/// Intuition: a cut widens what its region wrote, but a macro whose text is exactly
/// one known name (microtype's `\MT@font`) stays one of those names, as a widened
/// text keeps a length all its texts share. So `\string` of it under `\escapechar=-1`
/// spells the name, and file tests read known names (for two names, their shared
/// start). Bug (a thesis, a pgf picture in a `\savebox` argument cut mid-way): the
/// pointer became "these names, any number", `\string` printed unknown text, and
/// `\IfFileExists{mt-…}` forked at every step of l3file (110k forks, cut at the line budget).
#[test]
fn a_cut_keeps_a_pointer_to_one_name() {
    if !installed() {
        return;
    }
    let root = dir("cut_keeps_one_name_pointer");
    let path = root.join("main.tex");
    let source = std::fs::read_to_string(&path).expect("fixture source");
    let a = Machine::analyze(&source, Some(&path), &crate::support::discover(&root));
    assert!(defined(&a, "SatexReachedEnd"), "{}", crate::support::presence(&a, "SatexReachedEnd"));
    assert!(defined(&a, "Spelled"), "\\string spelled no name: {}", crate::support::presence(&a, "Spelled"));
    assert!(a.forks <= CUT_POINTER_FORKS, "{} forks, budget {CUT_POINTER_FORKS}", a.forks);
    // The pointer the arms set differently spells as the two names' shared start, not as unknown text.
    let either = crate::support::definition(&a, "either").expect("\\either is defined");
    let texts = crate::support::site_bodies(&a, either);
    assert!(!texts.is_empty() && texts.iter().all(|t| t.starts_with("font")), "{texts:?}");
}

/// The diagnostic codes of `a` with their counts, for failure messages.
fn codes(a: &Analysis) -> Vec<String> {
    let mut seen: Vec<(&str, usize)> = Vec::new();
    for d in &a.facts.diagnostics {
        match seen.iter_mut().find(|s| s.0 == d.code) {
            Some(s) => s.1 += 1,
            None => seen.push((d.code, 1)),
        }
    }
    seen.iter().map(|(c, n)| format!("{c} x{n}")).collect()
}

fixtures! {
    local_package_after_rounded_node_in_box_is_read("input_after_rounded_node", "mwe.tex", "zzlocal.sty");
    /// A rounded node around a broken paragraph: no limit, no fork explosion.
    rounded_node_around_a_broken_paragraph_ends("rounded_node_broken_paragraph", "mwe.tex");
    /// pgfmath on a node of unknown width: summarized, never exploding.
    rounded_node_of_unknown_width_ends("rounded_node_unknown_width", "mwe.tex");
    /// A `\read` loop over a data file: each line has its own step budget, so cheap
    /// lines that add up past one budget are never cut.
    read_loop_has_a_budget_per_data_line("read_loop_line_budget", "mwe.tex");
}

/// A project file that exists is either read or said not to be, and the
/// lint says so too: a run that left a chapter unread was silent there.
#[test]
fn include_is_read_or_said_unread() {
    if !installed() {
        return;
    }
    let root = dir("include_never_opened");
    let path = root.join("main.tex");
    let source = std::fs::read_to_string(&path).expect("fixture source");
    let cfg = crate::support::discover(&root);
    let analysis = Machine::analyze(&source, Some(&path), &cfg);
    let unread = count(&analysis, "file-not-read");
    assert!(read(&analysis, "ch2") != (unread > 0), "read {} unread {unread}", read(&analysis, "ch2"));
    let said = |a: &Analysis| satex::linter::lint(a).iter().filter(|r| r["code"] == "unread-document").count();
    assert_eq!(said(&analysis), unread, "the lint names each unread file");
    // TeX skips it, and so did a run that reached the end and cut no loop: no part is missing.
    let skipped = source.replace("\\csname z\\endcsname", "").replace("\\include{ch2}", "\\iffalse\\include{ch2}\\fi");
    let analysis = Machine::analyze(&skipped, Some(&path), &cfg);
    assert_eq!((count(&analysis, "file-not-read"), said(&analysis)), (0, 0));
    // A run cut short says what it never came to.
    let mut short = cfg.clone();
    short.limits.steps = 1000;
    let analysis = Machine::analyze(&source, Some(&path), &short);
    let unread = count(&analysis, "file-not-read");
    assert!(unread > 0);
}

fixtures! {
    /// A two-line `align=center` node with rounded corners: its \halign box
    /// must have a known size (tex.web §§ 785-812).
    tikz_halign_node_with_rounded_corners("tikz_halign_node_rounded", "main.tex");
}

/// Fork bound for the twenty-node loop once learned summaries replace the digit arms
/// (Root L, W2). Main measured 3869 forks on 2026-11-17: red until then (owner: Root L (W2)).
const TIKZ_LOOP_FORKS: u64 = 543;

/// Twenty nodes of unknown height in a `\foreach`: calls met again with unknown
/// operands are summarized, at most once each. Bug pinned: pgfmath's calls were
/// never learned, so every pass forked its digit arms again. Budgets are forks,
/// not seconds: wall clock flips with machine load.
#[test]
fn tikz_loop_of_unknown_height_nodes_converges() {
    let Some(a) = check("call_summary_tikz_loop", "main.tex", &[]) else { return };
    assert!(a.forks <= TIKZ_LOOP_FORKS, "{} forks", a.forks);
    assert!(count(&a, "call-summarized") <= 20, "{}", count(&a, "call-summarized"));
}

/// Nodes of a set text width with inline math, in a picture saved in a box: the
/// paragraphs keep their height (tex.web §§ 866, 1196), so no anchor is unknown.
#[test]
fn inline_math_nodes_in_a_saved_box_stay_known() {
    let Some(a) = check("inline_math_nodes_in_a_saved_box", "main.tex", &[]) else { return };
    assert_eq!(a.peak_paths, 1, "paths parted");
}

/// An enumitem inline list in a text-width node: `\unhbox` puts the boxed items
/// back (tex.web § 1110), so the paragraph keeps its height and no path parts on the fit node.
#[test]
fn inline_list_in_a_framed_node_stays_known() {
    let Some(a) = check("inline_list_in_a_framed_node", "main.tex", &[]) else { return };
    assert!(a.peak_paths <= 2, "{} paths", a.peak_paths);
}

/// Two text-width nodes with siunitx quantities and words whose ligatures the
/// hyphenating pass breaks by their letters (tex.web § 898): the paragraphs keep their height.
#[test]
fn ligature_words_in_framed_nodes_stay_known() {
    let Some(a) = check("ligature_words_in_framed_nodes", "main.tex", &[]) else { return };
    assert!(a.peak_paths <= 2, "{} paths", a.peak_paths);
}

/// The same with sub- and superscripts, nested and in pairs: the formulas are rigid,
/// so their paragraphs keep their height (tex.web §§ 756-759).
#[test]
fn inline_math_scripts_in_a_saved_box_stay_known() {
    let Some(a) = check("inline_math_scripts_in_a_saved_box", "main.tex", &[]) else { return };
    assert_eq!(a.peak_paths, 1, "paths parted");
}

/// A picture centred in a parbox, saved in a box: `\item` takes the indent box back
/// with `\lastbox` (tex.web § 1080), so the box's size is exact, as pdflatex prints
/// it, and the scaled node parses known numbers.
#[test]
fn centered_picture_in_a_saved_parbox_has_its_exact_size() {
    let Some(a) = check("centered_picture_in_a_saved_parbox", "main.tex", &[]) else { return };
    assert_eq!(crate::support::body(&a, "SketchSize"), "72.45232pt/43.58429pt/38.58427pt");
    assert_eq!(a.peak_paths, 1, "paths parted");
}

peak_fixtures! {
    /// `\pgfmathparse` of an unknown integer three times: a typed result.
    pgfmath_of_unknown_integer_three_times("call_summary_pgfmath_thrice", "main.tex");
}

fixtures! {
    /// Notebook-like cells of `obeylines` text with inline code in nodes.
    notebook_cells_with_inline_code_end("call_summary_cells", "main.tex");
}

peak_fixtures! {
    /// An inline listing with a two-character literate passed through a macro argument:
    /// its break mark and literate load math fonts at a new size, so its lost space
    /// stays exact and no conditional on it parts paths.
    inline_listing_with_two_char_literate_converges("inline_listing_two_char_literate", "main.tex");
}

fixtures! {
    /// A quotation in a small-font node with a fitted frame: its size stays known (tex.web §§ 1034-1036, 1375).
    tikz_fit_around_quotation_node("tikz_fit_enquote_small_node", "main.tex");
    /// A rounded node of finite-stretch lines that may break more than one way:
    /// pgfmath runs on an uncertain height and must not explode.
    tikz_rounded_node_of_uncertain_lines("tikz_rounded_node_uncertain_lines", "main.tex");
    /// `\date{\today}` with hyperref and siunitx raises no error: satex's rendering of the date is no part of the run.
    date_today_with_siunitx_units("date_today_siunitx", "main.tex");
}

/// Steps one rounding document may take over its control.
const ROUND_STEPS: u64 = 1_000_000;

/// Rounding never stalls: pgfmath's `round`, `floor` and `int`, and `\pgfprocessround`
/// on a rounded-corner path, over a dimension of any sign or in an interval. Each
/// stays within `ROUND_STEPS` over its control and 3 paths, and a bounded operand
/// gives a bounded result (`\the` of an interval dimension keeps it through text,
/// tex.web §§ 103, 448). One test per document, so the failing one is named.
fn rounding_ends_bounded(main: &str) {
    let Some(control) = check("round_unknown_dimension", "control.tex", &[]) else { return };
    let Some(a) = check("round_unknown_dimension", main, &[]) else { return };
    assert!(a.peak_paths <= 3, "{main}: {} paths", a.peak_paths);
    assert!(a.steps <= control.steps + ROUND_STEPS, "{main}: {} steps over {}", a.steps, control.steps);
    assert!(a.limits.is_empty(), "{main}: limits hit");
    for name in ["NegativeRound", "NegativeFloor", "NegativeInt", "HugeRound"] {
        assert!(undefined(&a, name), "{main}: \\{name} is defined: the result is not bounded");
    }
}

/// `round`, `floor`, `int` over a dimension of unknown value (math form).
#[test]
fn rounding_math_of_an_unknown_dimension_ends_bounded() {
    rounding_ends_bounded("math_unknown.tex");
}

/// The same over a dimension in an interval (math form).
#[test]
fn rounding_math_of_an_interval_dimension_ends_bounded() {
    rounding_ends_bounded("math_interval.tex");
}

/// `\pgfprocessround` over an unknown dimension. Bug pinned: 7 paths survive
/// `round_unknown`'s corner scan (Root L, W2).
#[test]
fn rounding_a_path_at_an_unknown_dimension_ends_bounded() {
    rounding_ends_bounded("round_unknown.tex");
}

/// `\pgfprocessround` over a dimension in an interval. Bug pinned: forks
/// past the budget in the rounding's division (Root L, W2).
#[test]
fn rounding_a_path_at_an_interval_dimension_ends_bounded() {
    rounding_ends_bounded("round_interval.tex");
}

/// `\pgfprocessround` over corners at unknown points raises nothing. Bug: a
/// pass covered by the summary of pgfmath's `atan2` loop widened the paths
/// past it toward the summary, so the dispatching `\next` after
/// `\let\next=\pgfprocess@specialround` also meant
/// `\pgfprocess@@findrightcoordinates`, the head's: it read 9 arguments
/// past the path's end (missing-number, illegal-unit).
#[test]
fn rounding_corners_at_unknown_points_raises_nothing() {
    check("round_unknown_dimension", "round_unknown.tex", &[]);
}

/// `\pgfmathatantwo` over widths of unknown size, in the preamble, typesets nothing and
/// divides by nothing that may be zero: pdflatex runs it clean. Bug pinned (2026-12-22): on
/// some path pgfmath's operand parse over the printed number (`\pgfmath@parse@number@`
/// reading digits of unknown count before `pt`) leaves one unknown digit to the main loop,
/// which typesets it ("Missing \begin{document}"), and the guards before `1/x` (`\ifdim
/// x>1pt`) and atan2's division lose their narrowing. No call cut is involved: the same
/// errors stay with `limits.widen_after` raised past every cut.
#[test]
fn pgfmath_atan2_of_unknown_widths_raises_nothing() {
    let Some(a) = check("pgfmath_unknown_dims", "atan2.tex", &[]) else { return };
    assert!(raised(&a).is_empty(), "{:?}", raised(&a));
}

/// A `fit` node with rounded corners around a node of unknown size raises nothing, and
/// rounding its one closed path forks at most as often again as the fit without corners:
/// the corners read the coordinates the fit computed. Bug pinned (2026-12-22): 3.7k forks
/// against 671, false pgfmath divisions by zero in atan2 and `\pgfmathreciprocal`, the
/// group of `\pgfmathparse` open on some paths only; in a thesis with such a frame before
/// eight appendices this ran into `limits.line_steps`.
#[test]
fn rounded_fit_around_an_unknown_size_node_raises_nothing() {
    let Some(control) = check("pgfmath_unknown_dims", "fit_plain.tex", &[]) else { return };
    let Some(a) = check("pgfmath_unknown_dims", "fit_rounded.tex", &[]) else { return };
    assert!(raised(&a).is_empty(), "{:?}", raised(&a));
    assert!(a.forks <= 2 * control.forks, "{} forks, the fit alone {}", a.forks, control.forks);
}

/// Forks an arrow to a node of unknown width may take: on 2026-11-10 it took 2.7k
/// (`\draw`) and 10.2k (`\graph`). Letting a running arm join once no arm of its split
/// waits elsewhere gave 1.4k and 1.6k.
const ARROW_FORKS: u64 = 2_000;

/// An arrow to a node of unknown width ends at the node's border:
/// `\pgfpointnormalised` runs `atan2` on the unknown coordinates, whose
/// digits split into arms. Bug: an arm waited at a `\fi` for as many arms
/// as the split made, though the others had ended or joined on the way, so
/// paths piled up till the statement's end: a false `\else` outside a
/// conditional (pgfcorepathusage 168), and the graph form ran out of steps.
/// One test per form: the two have different roots.
fn arrow_joins_its_digit_arms(main: &str) {
    let Some(a) = check("arrow_to_unknown_width_node", main, &[]) else { return };
    assert_eq!(count(&a, "caused-library-error"), 0, "{main}: a false error");
    assert!(a.forks <= ARROW_FORKS, "{main}: {} forks", a.forks);
}

/// `\draw` form: the arithmetic runs under Root T's false `\else` (owner Root D, W1).
#[test]
fn draw_arrow_to_a_node_of_unknown_width_joins_its_digit_arms() {
    arrow_joins_its_digit_arms("draw.tex");
}

/// `\graph` form: the parser reads digit rests that keep forking (owner Root D, W1).
#[test]
fn graph_arrow_to_a_node_of_unknown_width_joins_its_digit_arms() {
    arrow_joins_its_digit_arms("graph.tex");
}

/// Forks one `\pgfmathdivide@` of two intervals may take: its digit arms split on the
/// quotient's digits, 227 today (Root L, W2). A single division should take a handful.
const DIVIDE_FORKS: u64 = 20;

/// Forks one `\pgfmathreciprocal@` of an interval may take (6: its zero and size tests).
const RECIPROCAL_FORKS: u64 = 10;

/// One `\pgfmathdivide@` of two random dimensions in a box. Bug pinned: the long
/// division walks the dividend's unknown digits and forks per arm (227); the result
/// should be one typed number. RED (owner: Root L (W2)).
#[test]
fn one_pgfmath_divide_of_two_intervals_stays_on_few_forks() {
    let Some(a) = check("pgfmath_divide_of_intervals", "div1.tex", &[]) else { return };
    assert!(a.forks <= DIVIDE_FORKS, "{} forks", a.forks);
}

/// Four divides in a box, the operands swapped each time: the later ones meet the
/// earlier ones' results, and must not multiply the arms. RED (owner: Root L (W2)).
#[test]
fn four_pgfmath_divides_of_two_intervals_stay_on_few_forks() {
    let Some(a) = check("pgfmath_divide_of_intervals", "div2h.tex", &[]) else { return };
    assert!(a.forks <= 4 * DIVIDE_FORKS, "{} forks", a.forks);
}

/// Forks the four divides may take once lessons widen scratch outputs: 803 when
/// only vague names widened, 439 since names written before read count as
/// outputs (2026-11-17). The few-forks bound above stays red (owner: tail calls).
const DIVIDES_LEARNED_FORKS: u64 = 500;

/// The four divides again. Each forked run writes `\toks0` and `\pgfmath@temp`
/// before reading them, so their precise texts are scratch, not state the
/// next call depends on. Bug pinned: the lesson refused those differing
/// precise texts, so calls 3 and 4 walked their digits again.
#[test]
fn pgfmath_divides_learn_past_their_scratch_names() {
    let Some(a) = check("pgfmath_divide_of_intervals", "div2h.tex", &[]) else { return };
    assert!(a.forks <= DIVIDES_LEARNED_FORKS, "{} forks", a.forks);
}

/// One `\pgfmathreciprocal@` of a random dimension. Bug pinned: the reciprocal's
/// digit scan parted a path per length of the printed fraction (40 forks).
#[test]
fn one_pgfmath_reciprocal_of_an_interval_stays_on_few_forks() {
    let Some(a) = check("pgfmath_divide_of_intervals", "rec1.tex", &[]) else { return };
    assert!(a.forks <= RECIPROCAL_FORKS, "{} forks", a.forks);
}

/// A breakable `blanker` tcolorbox around one rule of unknown height: the smallest
/// form of the hang (the underlay is not needed). Bug pinned: the run ends out of
/// steps instead of closing the box's groups.
#[test]
fn a_breakable_blanker_box_around_a_rule_of_unknown_height_ends() {
    check("tcolorbox_unknown_height_hang", "main.tex", &[]);
}

/// The same box, for termination alone. Its drawing forks at tcolorbox's tests,
/// and each sibling path meets pgf's node conditionals once. Bug pinned: each
/// arrival counted as a loop pass, so node code was summarized mid-picture (229
/// paths, `limits.line_steps` at `\end{sbx}`, then an endless `\clearpage`). A
/// pass is now counted along the path that made it.
#[test]
fn a_breakable_blanker_box_of_unknown_height_is_no_loop_of_its_sibling_paths() {
    let Some((a, ..)) = analyzed("tcolorbox_unknown_height_hang", "main.tex", |_| {}) else { return };
    let cuts: Vec<_> = a.facts.diagnostics.iter().filter(|d| CUT_CODES.contains(&d.code)).map(|d| &d.message).collect();
    assert!(cuts.is_empty(), "{cuts:?}");
    assert!(a.steps - a.load_steps < STEP_BUDGET, "{} steps", a.steps - a.load_steps);
    assert!(a.peak_paths <= SPLIT_BOX_PATHS, "{} paths", a.peak_paths);
}

/// `\clearnotecolumns` loops over `\clearpage` while a note may be left:
/// the paths must not grow with the number of notes in the `.slnc` file.
#[test]
fn notecolumn_clear_loop_paths_do_not_grow_with_notes() {
    let few = check("notecolumn_clear_paths", "few.tex", &[]);
    let many = check("notecolumn_clear_paths", "many.tex", &[]);
    let (Some(few), Some(many)) = (few, many) else { return };
    assert!(
        many.peak_paths <= few.peak_paths + 2,
        "peak paths {} with 60 notes, {} with 6",
        many.peak_paths,
        few.peak_paths
    );
}

/// ba: a float with a minipage caption in one `\include`d part, hyperref
/// loaded: the output routine the part's `\clearpage` runs places the float,
/// and the next part is still read (pdflatex reads both).
#[test]
fn include_after_a_float_with_hyperref_reads_the_next_part() {
    let Some(a) = check("include_after_float_with_hyperref", "main.tex", &[]) else { return };
    assert!(crate::support::defined(&a, "ReadB"), "the second part was not read");
}

/// fse: a short breakable tcolorbox; pdflatex sets it on one page with no
/// error, and so must the analysis, with no page break forced in a loop.
#[test]
fn a_short_breakable_tcolorbox_ends_cleanly() {
    check("breakable_tcolorbox_short_text", "main.tex", &[]);
}

/// fse: a node whose minimum height is not known. A summary of the parse
/// of that height must not stand for later parses of known lengths.
#[test]
fn a_node_of_unknown_minimum_height_parses_its_other_lengths() {
    check("tikz_node_unknown_minimum_height", "main.tex", &[]);
}

/// A count in an interval, printed and added to: the printed number never
/// starts with `0` unless it is 0, so pgfmath takes no octal path.
#[test]
fn adding_to_a_bounded_count_raises_nothing() {
    check("pgfmath_bounded_count_plus_one", "main.tex", &[]);
}

/// Two hex numbers of 24-bit random numbers, read digit by digit: past
/// `limits.digit_lengths` the longer digit counts are one path, so the
/// paths stay few and no separator is lost (no caused library error).
#[test]
fn hex_of_two_wide_random_numbers_raises_nothing() {
    let Some(a) = check("expl3_two_wide_rand_hex", "main.tex", &[]) else { return };
    let caused: Vec<_> = satex::linter::lint(&a).into_iter().filter(|r| r["code"] == "caused-library-error").collect();
    assert!(caused.is_empty(), "{caused:?}");
}

/// `<id>/doc/<main>` with `<id>/lib` searched for packages: library code
/// outside the project.
fn analyze_with_library(id: &str, main: &str) -> Option<Analysis> {
    if !installed() {
        return None;
    }
    let root = dir(id).join("doc");
    let path = root.join(main);
    let mut cfg = crate::support::discover(&root);
    cfg.search_paths = vec![dir(id).join("lib")];
    cfg.cache.dir = Some(crate::support::scratch_dir(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/scratch").join(format!("documents-{id}")),
    ));
    crate::support::seed_kernel(&cfg);
    Some(Machine::analyze(&std::fs::read_to_string(&path).expect("fixture source"), Some(&path), &cfg))
}

/// A library `\edef` left open on one arm of a random choice reads to the
/// end of an `\input` file, as TeX does on that run: the scan's end is
/// reported, and the text after the `\input` is read on every path.
#[test]
fn library_body_past_the_end_of_an_input_is_reported() {
    let Some(a) = analyze_with_library("library_body_past_input_end", "mwe.tex") else { return };
    assert!(defined(&a, "SatexReachedEnd") && defined(&a, "AfterInput"));
    assert!(count(&a, "file-ended") > 0);
}

/// The document's own call of a library macro that misses its delimiter
/// runs away on one arm: the document's error, kept and reported.
#[test]
fn document_call_past_the_end_of_the_file_stays_an_error() {
    let Some(a) = analyze_with_library("library_body_past_input_end", "delim.tex") else { return };
    assert_eq!(count(&a, "runaway-argument"), 1);
}

/// pgfmath parses a result of unknown width again: no false error.
#[test]
fn reparsing_a_pgfmath_result_of_unknown_width_raises_nothing() {
    check("pgfmath_reparse_unknown_width", "main.tex", &[]);
}

/// A float after the thesis title page: the output routine stays bounded.
#[test]
fn a_float_after_the_title_page_stays_bounded() {
    if koma_takes_unexpandable_options() {
        check_within("thesis_notebook_a4", "float_after_title.tex", &[], &[], FLOAT_AFTER_TITLE_STEPS);
    }
}

/// Whether KOMA-Script takes a class option holding `\ ` (the thesis's `field=Computer\ Science`):
/// TeX Live 2022's scrbase puts it in a `\csname`, so pdflatex itself errs on the fixture.
fn koma_takes_unexpandable_options() -> bool {
    crate::support::engine_accepts(r"\documentclass[x=a\ b]{article}\usepackage{scrhack}\begin{document}\end{document}")
}

/// Past `limits.output_forks` an undecided choice in the output routine takes
/// its first arm: one path through floats of unknown height, the end reached,
/// and the assumption named. A run that split there ran the routine per arm of
/// every float, and a thesis never ended. Off, it does not say so.
#[test]
fn a_choice_while_a_page_is_made_takes_one_arm_past_its_budget() {
    if !installed() {
        return;
    }
    let root = dir("page_one_arm");
    let path = root.join("main.tex");
    let source = std::fs::read_to_string(&path).expect("fixture source");
    let run = |one: bool| {
        let mut cfg = crate::support::discover(&root);
        cfg.limits.output_forks = 0;
        cfg.analysis.assume_page_one_arm = one;
        Machine::analyze(&source, Some(&path), &cfg)
    };
    let (on, off) = (run(true), run(false));
    let named = |a: &Analysis| a.facts.diagnostics.iter().any(|d| d.code == "page-one-arm");
    assert!(defined(&on, "SatexReachedEnd"));
    assert!(named(&on));
    assert!(!named(&off));
    assert!(on.peak_paths <= off.peak_paths, "{} > {}", on.peak_paths, off.peak_paths);
}

/// Intuition: where a mark lands on the page is layout, so a saved position is assumed
/// (`position-assumed`): marks compare as one point and soulpos finds each underline on one line.
/// Bug: positions were any number. Run 1 parted a path per pair of marks soulpos compared, and
/// run 2 one per underline that read the `.upb`: 1.3k forks against 22, at a thesis 287 paths
/// at once and the time limit.
#[test]
fn underlines_at_saved_positions_cost_no_more_in_the_second_run() {
    if !installed() {
        return;
    }
    let root = dir("pdfcomment_underline_rerun");
    let path = root.join("main.tex");
    let source = std::fs::read_to_string(&path).expect("fixture source");
    let run = |runs: u16| {
        let mut cfg = crate::support::discover(&root);
        cfg.limits.build_runs = runs;
        Machine::analyze(&source, Some(&path), &cfg)
    };
    let (one, two) = (run(1), run(2));
    assert_eq!(two.build_runs, 2, "the underlines' files send the build round again");
    assert!(defined(&two, "SatexReachedEnd"));
    assert!(two.facts.diagnostics.iter().any(|d| d.code == "position-assumed"));
    let gaps: Vec<_> = two.facts.diagnostics.iter().filter(|d| d.severity == Severity::Unsupported).collect();
    assert!(gaps.is_empty(), "{gaps:?}");
    // Run 2 draws each underline from the `.upb`, as pdfcomment's annotation.
    assert!(defined(&two, "pc@annot@quadpoints"));
    assert!(two.forks <= one.forks, "run 2 forked {} times, run 1 {}", two.forks, one.forks);
    assert!(two.peak_paths <= one.peak_paths, "{} > {} paths", two.peak_paths, one.peak_paths);
}

/// A nesting cut gives up what the runaway expansion assigned, not what the
/// document's text read inside the command around it (`\\include` around a
/// chapter). Widening that made every name of a chapter unknown on the next
/// `\\clearpage`, and a thesis never ended.
#[test]
fn a_nesting_cut_keeps_what_the_text_read_before_it_assigned() {
    if !installed() {
        return;
    }
    let root = dir("nesting_cut_in_input");
    let path = root.join("main.tex");
    let source = std::fs::read_to_string(&path).expect("fixture source");
    let cfg = crate::support::discover(&root);
    let analysis = Machine::analyze(&source, Some(&path), &cfg);
    assert!(analysis.facts.diagnostics.iter().any(|d| d.code == "nesting-widened"));
    assert!(defined(&analysis, "SameAsBefore"), "{}", crate::support::presence(&analysis, "SameAsBefore"));
}

#[test]
fn thesis_class_with_notebook_figure_a4() {
    if koma_takes_unexpandable_options() {
        check_within("thesis_notebook_a4", "main.tex", &[], &[], NOTEBOOK_A4_STEPS);
    }
}

/// A notecolumn thesis reads its `.slnc` file back line by line: the loop
/// over the written notes ends, and the run stays within its budget.
#[test]
fn notecolumn_loop_over_slnc_file() {
    check_within("thesis_slnc", "mwe.tex", &["mwe.slnc"], &[], NOTECOLUMN_SLNC_STEPS);
}

#[test]
fn notecolumn_slnc_on_master_thesis_title_page() {
    check_within("notecolumn_slnc_ma", "mwe.tex", &["mwe.slnc"], &[], NOTECOLUMN_MA_STEPS);
}

/// expl3's map depth counter in an interval: each value names the map
/// function TeX would define and call, so the one item stays known.
#[test]
fn a_map_at_an_unknown_depth_keeps_its_items() {
    let Some(a) = check("expl3_map_unknown_depth", "main.tex", &[]) else { return };
    assert!(crate::support::defined(&a, "X"), "the map body ran on every path: {}", crate::support::presence(&a, "X"));
}

/// Intuition: `\clearnotecolumns` clears pages while a note of an earlier page is left
/// unprocessed; the next page's output takes it, so the loop ships one more page and ends.
/// pdflatex ships 4 pages here. Bug (a thesis, build run 2): a note of page 8 stayed unprocessed
/// while `slncpage` was 14, the loop's `\clearpage` shipped nothing, and it ran to the line
/// budget. Here the loop is left open: a false `unbalanced-conditional` (the `\@whilesw`
/// of scrlayer-notecolumn.sty:1134 unfinished at the end of main.tex), count unknown.
#[test]
fn notecolumn_clear_loop_ships_the_stale_note_page() {
    let Some(a) = check("notecolumn_stale_note", "main.tex", &[]) else { return };
    // TeX Live 2022's scrlayer-notecolumn ships 2: the installed engine says which.
    let source = std::fs::read_to_string(dir("notecolumn_stale_note").join("main.tex")).unwrap();
    let source = source.replacen("\\gdef\\SatexReachedEnd", "\\typeout{SHIPPED \\Shipped}\\gdef\\SatexReachedEnd", 1);
    assert_eq!(crate::support::body(&a, "Shipped"), crate::support::engine_typeout(&source, "SHIPPED", "4"));
}

/// `\pop` drops the top of a token-list stack. Its first two runs pop
/// one-element stacks of unknown text and leave the same empty rest; a
/// third call on a deeper stack must not take that rest, so `\a` is `K`
/// and `\ok` is defined. Bug: the call summary kept the write the runs
/// agreed on and the stack lost `{K}` (calls.rs `updates`). Red: see tests/known-red.txt.
#[test]
fn call_summary_pops_a_deeper_stack() {
    let Some(a) = check("call_summary_pop", "main.tex", &[]) else { return };
    assert!(defined(&a, "ok"), "the second pop gives K");
}

/// Intuition: one call site parses three expressions over an unknown count. A call key
/// ignores character tokens, so pgfmath's strip call, which keeps the expression text in
/// `\pgfmath@bgroup@stripped`, has one key for `\cnt+1` and `max(\cnt,10)`. Bug (a beamer
/// title page, 171 paths): the summary gave the fourth parse the joined texts of the first
/// runs, a false missing-number at pgfmathparser:775 and `\WRONG` defined. A write that
/// holds tokens of its run's arguments describes no call with other arguments.
#[test]
fn call_summary_keeps_no_text_of_other_arguments() {
    let Some(a) = check("call_summary_own_argument", "main.tex", &[]) else { return };
    assert!(defined(&a, "ok") && crate::support::undefined(&a, "WRONG"), "max(\\cnt,10) is 10");
}

/// `\peek` reads the top of a stack it leaves alone. Two runs saw unknown
/// text there, the third call sees `K`, so `\ok` is defined. Bug: only
/// count registers were compared with what the runs read, so the summary
/// gave the joined unknown text (calls.rs `reads_otherwise`). Red: see tests/known-red.txt.
#[test]
fn call_summary_peeks_at_a_known_top() {
    let Some(a) = check("call_summary_peek", "main.tex", &[]) else { return };
    assert!(defined(&a, "ok"), "the peek gives K");
}

/// The number after `marker` in `source`.
fn number_after(source: &str, marker: &str) -> i64 {
    let rest = &source[source.find(marker).unwrap_or_else(|| panic!("{marker} in the fixture")) + marker.len()..];
    rest[..rest.find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len())].parse().expect("a number")
}

/// Intuition: the fixture parses a random count in `[-shift, span - shift)` and adds a constant,
/// so `\pgfmathresult` is a number between those bounds plus the constant on every path, and
/// `\ifdim` against either bound decides on every path. A path past a bound holds a value TeX
/// never prints; a path on which the in-range arm is gone would be unsound.
/// Bug pinned: the result was any number text (`\unknown name:text of:ds+`, loop summaries of
/// the parser's dispatch `\pgfmath@parse@next` widened to unknown), so both bounds stayed open.
#[test]
fn pgfmath_signed_random_count_plus_a_constant_stays_in_range() {
    if !installed() {
        return;
    }
    let root = dir("pgfmath_count_signed");
    let path = root.join("main.tex");
    let fixture = std::fs::read_to_string(&path).expect("fixture source");
    let span = number_after(&fixture, "\\pdfuniformdeviate ");
    let shift = number_after(&fixture, &format!("\\pdfuniformdeviate {span}-"));
    let add = number_after(&fixture, "\\pgfmathresult+");
    let (lo, hi) = (add - shift, add + span - 1 - shift);
    let checks = format!(
        "\\ifdim\\pgfmathresult pt<{lo}pt \\gdef\\Low{{}}\\else\\ifdim\\pgfmathresult pt>{hi}pt \\gdef\\High{{}}\\else\\gdef\\InRange{{}}\\fi\\fi\n\\gdef\\SatexReachedEnd{{}}"
    );
    let source = fixture.replace("\\gdef\\SatexReachedEnd{}", &checks);
    let mut cfg = crate::support::discover(&root);
    cfg.cache.dir = Some(crate::support::scratch_dir(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/scratch/documents-pgfmath_count_signed"),
    ));
    crate::support::seed_kernel(&cfg);
    let a = Machine::analyze(&source, Some(&path), &cfg);
    assert!(defined(&a, "SatexReachedEnd"), "the end is reached on every path");
    assert!(!undefined(&a, "InRange"), "the true value's arm is live");
    let outside: Vec<_> = ["Low", "High"].into_iter().filter(|n| !undefined(&a, n)).collect();
    assert!(outside.is_empty(), "\\pgfmathresult may lie outside {lo}..{hi}: {outside:?}");
}

/// Intuition: pgfmath seeds `rand` from `\time` and `\year` when it loads, so under an unknown
/// clock the seed and every number `rand` draws are unknown, yet the document compiles at any
/// time: some path reaches its end.
/// Bug: `\pgfmathrand@@#1#2#3#4\pgfmath@` read the printed number of any length whole as `#1`
/// (or `#2` after a `-`), its next parameter took `\pgfmath@`, and every path ran away to the
/// end of the file: "every path was dropped", then a certain `missing-end`.
#[test]
fn pgfmath_rand_under_an_unknown_clock_reaches_the_end() {
    if !installed() {
        return;
    }
    let mut cfg = crate::support::config();
    cfg.clock = satex::project::config::Clock::Unknown;
    let source = "\\documentclass{article}\\usepackage{pgfmath}\\pgfmathparse{rand}\\gdef\\SatexReachedEnd{}\\begin{document}x\\end{document}";
    let a = Machine::analyze(source, None, &cfg);
    assert!(crate::support::maybe_defined(&a, "SatexReachedEnd"), "the true run's path reaches the end");
    let dropped: Vec<_> =
        a.facts.diagnostics.iter().filter(|d| d.code == "unread-document").map(|d| &d.message).collect();
    assert!(dropped.is_empty(), "{dropped:?}");
}

/// Pages that move in the third run become intervals, and biblatex's back reference
/// lists of possibly equal pages fork. A build that cannot settle says so: it ends where
/// a run wrote `.aux` lines it does not know. A cut that widens only its own recursion
/// keeps pages known, so the build settles within `limits.build_runs`. Bug pinned: the
/// fifth run read the unknown tail, a thesis spent its whole budget there, and a build
/// hit its run limit without a word.
#[test]
fn a_build_ends_where_its_files_get_less_known() {
    if !installed() {
        return;
    }
    let root = dir("biblatex_backref_moving_pages");
    let path = root.join("main.tex");
    let source = std::fs::read_to_string(&path).expect("fixture source");
    let cfg = crate::support::discover(&root);
    let build = Machine::analyze_build(&source, Some(&path), &cfg);
    // it settles within `limits.build_runs`, or ends early where a run wrote what it did not know
    let unsettled = build.facts.diagnostics.iter().any(|d| d.code == "build-unsettled");
    let capped = build.limits.iter().any(|l| l.key == "build_runs");
    assert!(unsettled || !capped, "{} runs, never settled", build.build_runs);
}

/// The same document needs no fork per page: TeX's back reference lists are
/// two pages. Red until a list of interval pages stays one list (owner: the
/// main session, round 2 root B in ~/satex-learnings.md).
#[test]
fn back_references_of_moving_pages_raise_no_error() {
    check("biblatex_backref_moving_pages", "main.tex", &[]);
}

/// A note column computes each note's room from the page's height minus the note's
/// saved position. The assumed position is the page's middle, so notes fit and the
/// build settles. Bug pinned: positions read as 0 put every note at the page's foot,
/// the column carried a note to the next page, and each build run added a page.
#[test]
fn note_column_pages_settle() {
    if !installed() {
        return;
    }
    let root = dir("notecolumn_pages_settle");
    let path = root.join("main.tex");
    let source = std::fs::read_to_string(&path).expect("fixture source");
    let cfg = crate::support::discover(&root);
    let build = Machine::analyze_build(&source, Some(&path), &cfg);
    assert!(build.build_runs <= 2, "{} runs", build.build_runs);
    assert!(defined(&build, "SatexReachedEnd"));
    assert_eq!(build.forks, 0);
}

/// A KOMA note is written to a file and read back in the output routine, yet its `\label` and
/// `\cite` are the document's: found, counted once, and placed at the note. Pins "no `\label`"
/// for a label in a note, and an entry only a note cites reported as never cited.
#[test]
fn labels_and_cites_in_notes_stand_at_the_note() {
    if !crate::support::installed_file_has("scrlayer-notecolumn.sty", "") {
        return;
    }
    let source = r"\documentclass{scrbook}
\usepackage{scrlayer-scrpage,scrlayer-notecolumn}\pagestyle{scrheadings}
\begin{document}
A\label{fig:a}\makenote*{X\label{fig:a}}
\makenote*{Y\label{fig:b}\cite{one}}
\makenote*{Z\label{lonely}}
see~\ref{fig:b}, \ref{fig:a}, \ref{none}
\begin{thebibliography}{9}\bibitem{one}O\end{thebibliography}
\end{document}
";
    let dir = crate::support::tmp_root().join(format!("satex-notes-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("main.tex");
    std::fs::write(&path, source).unwrap();
    let cfg = satex::project::config::Config {
        load: satex::project::config::Load { classes: true, ..Default::default() },
        ..crate::support::config()
    };
    let lints = satex::linter::lint(&Machine::analyze(source, Some(&path), &cfg));
    let found = |code: &str| -> Vec<(u64, String)> {
        let of = lints.iter().filter(|l| l["code"] == code);
        of.map(|l| (l["line"].as_u64().unwrap(), l["message"].as_str().unwrap().to_string())).collect()
    };
    let names = |code: &str, key: &str, line: u64| {
        let found = found(code);
        assert!(found.len() == 1 && found[0].0 == line && found[0].1.contains(key), "{code}: {found:?}");
    };
    names("undefined-reference", "none", 7);
    names("duplicate-label", "fig:a", 4);
    names("unused-label", "lonely", 6);
    assert_eq!(found("unused-bibitem"), []);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The lint records of `source` with `code`, as `line: message`, run on `cfg`.
fn said(source: &str, cfg: &satex::project::config::Config, code: &str) -> Vec<String> {
    let lints = satex::linter::lint(&Machine::analyze(source, None, cfg));
    let of = lints.into_iter().filter(|l| l["code"] == code);
    of.map(|l| format!("{}: {}", l["line"], l["message"].as_str().unwrap_or_default())).collect()
}

/// Intuition: a run a limit stopped has not checked what comes after, so "no findings" would read
/// as a clean document. Every early stop is a finding where it stopped. Bug pinned: `--max-steps 5`
/// on a document with three errors printed "no findings".
#[test]
fn a_run_a_limit_stopped_says_so_in_a_finding() {
    if !installed() {
        return;
    }
    let mut cfg = crate::support::config();
    cfg.limits.steps = 5;
    let source = "\\documentclass{article}\n\\begin{document}\n\\nope \\begin{itemize}\n\\end{document}\n";
    let found = said(source, &cfg, "unread-document");
    assert!(found.len() == 1 && found[0].contains("limits.steps"), "{found:?}");
}

/// Intuition: `load.inputs: false` leaves the document's own `\input` files unread, never what a
/// class reads from the installation: article's size file is no input of the document. Bug pinned:
/// two false "\normalsize is not defined" errors on a valid document.
#[test]
fn unread_inputs_leave_a_class_its_own_files() {
    if !installed() {
        return;
    }
    let mut cfg = crate::support::config();
    cfg.load.inputs = false;
    let source = "\\documentclass{article}\n\\begin{document}\nHello \\textbf{world}.\n\\end{document}\n";
    assert_eq!(said(source, &cfg, "raised-error"), Vec::<String>::new());
}

/// Intuition: "defined only in a group" tells the author to move the use; it holds where the
/// document defines the name locally, not where library code gives it a meaning for a moment
/// inside its own group (hyperref and cleveref with `\textcolor` at the document's end). Bug
/// pinned: `\textcolor` without xcolor was said to be defined in a group at `\end{document}`.
#[test]
fn a_name_only_library_code_defines_for_a_moment_is_never_defined() {
    if !installed() {
        return;
    }
    let source = "\\documentclass{article}\n\\usepackage{hyperref}\n\\usepackage[nameinlink]{cleveref}\n\
                  \\newcommand{\\todo}[1]{\\textcolor{red}{#1}}\n\\begin{document}\n\\todo{fix}\n\\end{document}\n";
    let found = said(source, &crate::support::config(), "undefined-control-sequence");
    assert!(found.len() == 1 && found[0].contains("never defined"), "{found:?}");
}

/// Intuition: two rows of one `align` are one call of the document, yet two labels; the same key
/// on both is "multiply defined" for LaTeX. Bug pinned: labels of one call were never compared.
#[test]
fn a_label_repeated_inside_one_align_is_reported() {
    if !installed() {
        return;
    }
    let source = "\\documentclass{article}\n\\usepackage{amsmath}\n\\begin{document}\n\\begin{align}\n\
                  a &= 1 \\label{q} \\\\\nb &= 2 \\label{q}\n\\end{align}\nSee \\eqref{q}.\n\\end{document}\n";
    let found = said(source, &crate::support::config(), "duplicate-label");
    assert!(found.len() == 1 && found[0].starts_with("6:"), "{found:?}");
}

/// Intuition: at most one arm of an `\ifcase` runs, so a label in several arms is written once per run (pdfLaTeX: no
/// "multiply defined"). One behind the `\fi` runs besides each.
/// Fault pinned: all arms past the first counted as one, whose labels met.
#[test]
fn a_label_in_each_arm_of_an_ifcase_is_one_label() {
    if !installed() {
        return;
    }
    let case = "\\ifcase\\pdfuniformdeviate 4 zero\\or\\label{a}one\\or\\label{a}two\\else\\label{a}three\\fi";
    let count = |body: &str| {
        let source = format!("\\documentclass{{article}}\n\\begin{{document}}\n{body}\n\\end{{document}}\n");
        said(&source, &crate::support::config(), "duplicate-label").len()
    };
    assert_eq!(count(case), 0);
    assert!(count(&format!("{case}\n\\label{{a}}")) > 0);
}

/// Intuition: `\intertext` in `align*` is valid amsmath; a "Missing number" there is satex's own.
/// Bug pinned: two false errors at the `\intertext` line.
#[test]
fn intertext_in_align_raises_nothing() {
    if !installed() {
        return;
    }
    let source = "\\documentclass{article}\n\\usepackage{amsmath}\n\\begin{document}\n\\begin{align*}\n\
                  a &= 1 \\\\\n\\intertext{ok}\nb &= 2\n\\end{align*}\n\\end{document}\n";
    assert_eq!(said(source, &crate::support::config(), "raised-error"), Vec::<String>::new());
}
