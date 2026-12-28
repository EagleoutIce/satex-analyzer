//! Real documents, cut down: each must reach its `\end{document}`, read every file it inputs and stay inside a step
//! budget.

use satex::analysis::facts::Code;
use std::path::PathBuf;

use crate::support::{defined, installed, undefined};
use satex::analysis::facts::Severity;
use satex::analysis::machine::{Analysis, Machine};
use satex::engine::builtins::OccKind;

/// Steps a fixture may take, unless it has a budget of its own below.
const STEP_BUDGET: u64 = 20_000_000;
const CUT_LIBRARY_STEPS: u64 = 3_000_000;
const NOTEBOOK_A4_STEPS: u64 = 53_952_069;
const FLOAT_AFTER_TITLE_STEPS: u64 = 55_299_093;
const NOTECOLUMN_MA_STEPS: u64 = 40_597_274;
const NOTECOLUMN_SLNC_STEPS: u64 = 28_375_000;

const FOREST_OPTIONS_STEPS: u64 = 40_919_660;
const FOREST_NAMES_STEPS: u64 = 28_658_778;
/// xint 1.4 needs a tenth of this, and pdflatex too takes about nine times as long with 2.0.
const XINT_CALX_STEPS: u64 = 80_000_000;

const SPLIT_BOX_PATHS: usize = 16;

const SOUL_CLEARPAGE_FORKS: u64 = 2_000;

const CUT_POINTER_FORKS: u64 = 450;

const CUT_CODES: [&str; 3] = ["limit-reached", "budget-exhausted", "analysis-ended-early"];

fn dir(id: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/documents").join(id)
}

fn check(id: &str, main: &str, also: &[&str]) -> Option<Analysis> {
    check_allowing(id, main, also, &[])
}

fn check_allowing(id: &str, main: &str, also: &[&str], allowed: &[&str]) -> Option<Analysis> {
    check_within(id, main, also, allowed, STEP_BUDGET)
}

fn check_within(id: &str, main: &str, also: &[&str], allowed: &[&str], budget: u64) -> Option<Analysis> {
    check_with(id, main, also, allowed, budget, |_| {})
}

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
        if CUT_CODES.contains(&d.code.as_str()) {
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
        .filter(|d| !allowed.contains(&d.code.as_str()))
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

fn count(analysis: &Analysis, code: &str) -> usize {
    analysis.facts.diagnostics.iter().filter(|d| code == d.code).count()
}

fn inputs(source: &str) -> Vec<String> {
    let lines = || source.lines().filter(|l| !l.trim_start().starts_with('%'));
    ["\\input{", "\\include{", "\\subfile{"]
        .iter()
        .flat_map(|cmd| lines().flat_map(move |l| l.split(cmd).skip(1).filter_map(|r| r.split('}').next())))
        .map(str::to_string)
        .collect()
}

fn afters(source: &str) -> Vec<String> {
    source
        .split("\\gdef\\")
        .skip(1)
        .filter_map(|r| r.split('{').next())
        .filter(|n| n.starts_with("After"))
        .map(str::to_string)
        .collect()
}

fn labels(source: &str) -> Vec<String> {
    source.split("\\label{").skip(1).filter_map(|r| r.split('}').next()).map(str::to_string).collect()
}

fn read(analysis: &Analysis, name: &str) -> bool {
    let name = if name.contains('.') { name.to_string() } else { format!("{name}.tex") };
    analysis.files.iter().any(|f| f.path.ends_with(&name))
}

macro_rules! fixtures {
    ($($(#[$doc:meta])* $name:ident($id:literal, $main:literal $(, $also:literal)*);)*) => {$(
        $(#[$doc])*
        #[test]
        fn $name() {
            check($id, $main, &[$($also),*]);
        }
    )*};
}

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
    three_floats_before_a_pagebreak_end_cleanly("float_three_pagebreak", "main.tex");
    pgfmath_parses_a_random_count_below_twenty("pgfmath_count_small", "main.tex");
    pgfmath_parses_a_random_count_of_five_digits("pgfmath_count_wide", "main.tex");
    pgfmath_parses_a_signed_random_count_and_adds("pgfmath_count_signed", "main.tex");
    pgfmath_parses_a_printed_box_width("pgfmath_printed_box_width", "main.tex");
    pgfmath_adds_to_a_printed_width("pgfmath_adds_to_a_printed_width", "main.tex");
    pgfmath_negates_a_box_width("pgfmath_negated_box_width", "main.tex");
    pgfmath_reparses_a_box_width_times_two("pgfmath_reparse_box_width_times_two", "main.tex");
    tikz_figure_with_math_nodes_t3("tikz_t3", "main.tex");
    tikz_figure_with_fit_node_in_resizebox_b("tikz_fit_b", "main.tex");
    tikz_picture_in_resizebox_v2("tikz_resizebox_v2", "main.tex");
    includegraphics_of_pdf_banner("includegraphics", "main.tex", "title-banner-image.pdf");
    tikz_notebook_environment_from_input_file("notebook", "main.tex");
    expl3_hex_string_to_utf16_conversion_h4("expl3_hex_h4", "main.tex");
    expl3_hex_string_with_empty_target_encoding_h6("expl3_hex_h6", "main.tex");
    tikz_frame_around_math_label("tikz_math_label", "main.tex");
    tikz_custom_shape_and_saveboxes_ma("tikz_shapes_ma", "mwe.tex");
    tikz_styles_forest_and_dataflow_savebox("forest_savebox", "mwe.tex");
    tcolorbox_with_tikz_overlay_fse("tcolorbox_fse", "mwe.tex");
    tcolorbox_breakable_without_overlay("tcolorbox_breakable_plain", "mwe.tex");
    tikz_node_with_a_ref("tikz_node_with_ref", "mwe.tex");
    cleveref_ref_to_one_of_two_labels("cleveref_one_of_labels", "main.tex");
    notecolumn_notes_read_back("notecolumn_read_back", "main.tex");
    hyperref_page_number_nothing_bounds("hyperref_unknown_page", "mwe.tex");
    tikz_arrow_to_an_unknown_point("tikz_arrow_to_unknown_point", "mwe.tex");
    tikz_node_with_an_undefined_name_in_math("tikz_node_undefined_in_math", "mwe.tex");
    beamer_raster_images_scaled_to_their_aspect("beamer_raster_images", "mwe.tex");
    deferred_write_expands_at_shipout("deferred_write_at_shipout", "mwe.tex");
}

fixtures! {
    forest_edges_library("forest_libraries", "mwe.tex");
    forest_linguistics_library("forest_linguistics", "mwe.tex");
    forest_math_node_with_superscript("forest_math_content", "mwe.tex");
}

#[test]
fn forest_options_and_stages() {
    check_within("forest_options", "mwe.tex", &[], &[], FOREST_OPTIONS_STEPS);
}

#[test]
fn forest_names_and_relative_nodes() {
    check_within("forest_names", "mwe.tex", &[], &[], FOREST_NAMES_STEPS);
}

#[test]
fn memoize_ships_an_extern_and_cites_nothing() {
    let Some(analysis) = check("memoize_extern", "main.tex", &[]) else { return };
    let cites: Vec<_> = analysis.facts.occurrences.iter().filter(|o| o.kind == OccKind::Cite).map(|o| &o.key).collect();
    assert!(cites.is_empty(), "cited: {cites:?}");
}

const MEMO_PICTURES: [&str; 2] = ["12A6F4D53C2B126731CA304386EB3517", "A1C333FB3D8D176A2B438AD2380CD847"];

fn memo_width(md5: &str) -> String {
    let memos = std::fs::read_dir(dir("memoize_pictures").join("main.memo.dir")).expect("the memo directory");
    let memo = memos.flatten().map(|e| e.path()).find(|p| {
        let name = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
        name.starts_with(&format!("{md5}-")) && name.ends_with(".memo")
    });
    let text = std::fs::read_to_string(memo.expect("a context memo")).expect("its text");
    text.split("\\hbox {").nth(1).and_then(|rest| rest.split('}').next()).expect("the extern's width").to_string()
}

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
    // One cache for all cases (the document cache keys on the source), wiped once per process as the cases run in
    // parallel.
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

#[test]
fn a_memoized_picture_is_read_from_its_memo() {
    let Some((_, widths, written)) = memoize_pictures("memoize-present", &[], &[]) else { return };
    assert_eq!(widths, MEMO_PICTURES.map(memo_width));
    assert!(written.is_empty(), "compiled although memoized: {written:?}");
}

#[test]
fn an_edited_picture_is_compiled_not_read_from_the_old_memo() {
    let edit = [("rectangle (2,1)", "rectangle (3,1)")];
    let Some((_, widths, written)) = memoize_pictures("memoize-stale", &edit, &[]) else { return };
    assert_ne!(widths[0], memo_width(MEMO_PICTURES[0]), "the old memo's width was used");
    assert_eq!(written.len(), 1, "one picture compiled: {written:?}");
    assert!(!written[0].starts_with(MEMO_PICTURES[0]), "the old memo was written again");
}

#[test]
fn pictures_without_memos_are_compiled_and_memoized() {
    let Some((_, _, written)) = memoize_pictures("memoize-missing", &[], &MEMO_PICTURES) else { return };
    let expected: Vec<String> = MEMO_PICTURES.iter().map(|m| format!("{m}.memo")).collect();
    assert_eq!(written, expected);
}

#[test]
fn an_edit_to_one_picture_leaves_the_others_memoized() {
    let edit = [("circle (1)", "circle (2)")];
    let Some((_, widths, written)) = memoize_pictures("memoize-one-edit", &edit, &[]) else { return };
    assert_eq!(widths[0], memo_width(MEMO_PICTURES[0]));
    assert_eq!(written.len(), 1, "only the edited picture compiled: {written:?}");
    assert!(!MEMO_PICTURES.iter().any(|m| written[0].starts_with(m)), "an old memo was written: {written:?}");
}

/// As pdftotext reads it: unknown packing would typeset stray `pt` text.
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

#[test]
fn tcolorbox_with_a_footnote_in_a_list_item_ends() {
    let found = check_allowing("tcolorbox_footnote_in_list", "mwe.tex", &[], &[]);
    let Some(analysis) = found else { return };
    assert_eq!(count(&analysis, "fault-contained"), 0);
}

#[test]
fn tcolorbox_of_unknown_height_keeps_its_anchors_local() {
    let Some(analysis) = check("tcolorbox_unknown_height_anchors", "mwe.tex", &[]) else { return };
    assert!(undefined(&analysis, "southwest"), "\\southwest leaked out of the box's groups");
}

#[test]
fn a_pgfkeys_key_of_unknown_text_keeps_its_name_whole() {
    let stubs = crate::support::settings(&dir("pgfkeys_key_of_unknown_text")).stubs;
    check_with("pgfkeys_key_of_unknown_text", "main.tex", &[], &[], STEP_BUDGET, |cfg| cfg.stubs = stubs.clone());
}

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

fixtures! {
    gobble_listings_stop_at_their_delimiter("gobble_listings", "main.tex", "code.c");
    gobble_comment_environments_stop_at_their_end("gobble_comment", "main.tex");
    gobble_environ_body_stops_at_its_end("gobble_environ", "main.tex");
    gobble_verbatim_stops_at_its_delimiter("gobble_verbatim", "main.tex");
    gobble_with_unknown_catcodes_and_comments_never_reads_past_the_end("gobble_unknown", "main.tex");
    gobble_verbatim_of_unknown_environment_name_stops_at_its_end("gobble_unknown_name", "main.tex");
    gobble_lstinline_with_unknown_delimiter_stops_at_its_end("gobble_unknown_delim", "main.tex");
}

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
    assert!(analysis.facts.diagnostics.iter().any(|d| d.code == Code::TerminalReadFatal));
}

fixtures! {
    pdfcomment_markup_in_math_with_unknown_positions("pdfcomment_math", "main.tex");
    pdfcomment_markup_in_math_with_aux_positions("pdfcomment_math_aux", "main.tex");
    pgfmath_seed_from_unknown_random_seed("pgfmath_random_seed", "mwe.tex");
    pgfmath_operator_on_unknown_integer_and_rounded_strut_node("pgfmath_unknown_operand", "mwe.tex");
}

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
    let widened: Vec<_> = analysis.facts.diagnostics.iter().filter(|d| d.code == Code::NestingWidened).collect();
    assert!(widened.is_empty(), "{}", widened.iter().map(|d| d.message.as_str()).collect::<Vec<_>>().join("\n"));
}

fixtures! {
    tikz_centered_text_width_node_with_rounded_corners("tikz_centered_text_width_node", "main.tex");
    tikz_bend_to_signal_node_with_tildes("tikz_bend_to_signal_node", "main.tex");
    tikz_graph_node_with_a_picture_in_math("tikz_graph_nested_math_picture", "main.tex");
}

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

#[test]
fn map_of_unknown_depth_calls_the_body_it_defined() {
    let Some(a) = check("expl_map_unknown_depth", "main.tex", &[]) else { return };
    assert!(defined(&a, "fooa") && defined(&a, "foob"), "the map's body did not run on each item");
}

peak_fixtures! {
    pgfmath_of_unknown_integer_stays_a_number("pgfmath_unknown_seed", "main.tex");
}

peak_fixtures! {
    float_and_pagebreak_in_one_line_place_the_float("float_pagebreak", "known.tex");
    floats_of_unknown_height_around_a_pagebreak_keep_few_paths("float_pagebreak", "unknown.tex");
}

fn raised(a: &Analysis) -> Vec<&str> {
    a.facts.raised.iter().map(|r| r.text.as_str()).collect()
}

#[test]
fn floats_in_one_paragraph_all_reach_the_page() {
    let Some(a) = check("float_queue", "known.tex", &[]) else { return };
    assert!(raised(&a).is_empty(), "{:?}", raised(&a));
}

#[test]
fn floats_of_unknown_height_keep_their_boxes() {
    let Some(a) = check("float_queue", "main.tex", &[]) else { return };
    assert!(raised(&a).is_empty(), "{:?}", raised(&a));
}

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

#[test]
fn soul_hyphenated_word_then_clearpage_ends() {
    let Some(a) = check("soul_hyphenated_then_clearpage", "main.tex", &[]) else { return };
    assert!(a.forks <= SOUL_CLEARPAGE_FORKS, "{} forks", a.forks);
    let kernel: Vec<String> = a
        .facts
        .diagnostics
        .iter()
        .filter(|d| d.code == Code::RecursionWidened)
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

#[test]
fn include_after_unknown_char_catcode_loop_is_read() {
    check_allowing("catcode_loop_include", "main.tex", &["ch1"], &["endless-loop"]);
}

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

/// tex.web § 390: `\def\z{\z}\z` loops forever in TeX.
#[test]
fn include_after_endless_macro_is_read() {
    check_allowing("include_after_loop", "main.tex", &["ch1"], &["endless-loop"]);
}

#[test]
fn unknown_char_catcode_keeps_braces() {
    check_allowing("catcode_loop_braces", "main.tex", &[], &["endless-loop"]);
}

#[test]
fn group_around_summarized_loop_closes_before_include() {
    let Some(a) = check("group_cut_include", "main.tex", &["ch1"]) else { return };
    assert!(undefined(&a, "ProtectLeaked"));
}

#[test]
fn cut_recursion_closes_macro_groups() {
    let edit = |cfg: &mut satex::project::config::Config| cfg.limits.expansion_depth = 64;
    let Some((a, ..)) = analyzed("loop_macro_groups", "mwe.tex", edit) else { return };
    assert!(a.facts.diagnostics.iter().any(|d| d.code == Code::LimitReached), "the recursion is cut");
    assert!(defined(&a, "SatexReachedEnd") && undefined(&a, "Leaked"));
}

#[test]
fn loop_entry_met_deeper_keeps_caller_groups() {
    let Some(a) = check("loop_entry_deeper_groups", "mwe.tex", &[]) else { return };
    assert_eq!((count(&a, "endless-loop"), count(&a, "mismatched-group")), (0, 0));
}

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
    let bad: Vec<_> = a
        .facts
        .diagnostics
        .iter()
        .filter(|d| d.severity == Severity::Warning)
        .filter(|d| d.code != Code::StalledLineSkipped)
        .map(|d| format!("{} {}", d.code, d.message))
        .collect();
    assert!(bad.is_empty(), "{bad:#?}");
    let build = Machine::analyze_build(&source, Some(&path), &crate::support::discover(&root));
    let errors: Vec<_> = satex::linter::lint(&build)
        .into_iter()
        .filter(|f| f.get("severity").and_then(|s| s.as_str()) == Some("error"))
        .map(|f| format!("{:?} {:?}", f.get("code"), f.get("message")))
        .collect();
    assert!(errors.is_empty(), "{errors:#?}");
}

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
    let rest: String = source.lines().filter(|l| !l.contains("clist_map")).map(|l| format!("{l}\n")).collect();
    let b = Machine::analyze(&rest, Some(&path), &cfg);
    let line = (a.steps - a.load_steps).saturating_sub(b.steps - b.load_steps);
    let budget = cfg.limits.line_steps;
    assert!(
        line < budget + budget / 2,
        "the map's line took {line} steps, its budget {budget}: it read on after the cut"
    );
}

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
    let either = crate::support::definition(&a, "either").expect("\\either is defined");
    let texts = crate::support::site_bodies(&a, either);
    assert!(!texts.is_empty() && texts.iter().all(|t| t.starts_with("font")), "{texts:?}");
}

fn codes(a: &Analysis) -> Vec<String> {
    let mut seen: Vec<(&str, usize)> = Vec::new();
    for d in &a.facts.diagnostics {
        match seen.iter_mut().find(|s| s.0 == d.code) {
            Some(s) => s.1 += 1,
            None => seen.push((d.code.as_str(), 1)),
        }
    }
    seen.iter().map(|(c, n)| format!("{c} x{n}")).collect()
}

fixtures! {
    local_package_after_rounded_node_in_box_is_read("input_after_rounded_node", "mwe.tex", "zzlocal.sty");
    rounded_node_around_a_broken_paragraph_ends("rounded_node_broken_paragraph", "mwe.tex");
    rounded_node_of_unknown_width_ends("rounded_node_unknown_width", "mwe.tex");
    read_loop_has_a_budget_per_data_line("read_loop_line_budget", "mwe.tex");
}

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
    let skipped = source.replace("\\csname z\\endcsname", "").replace("\\include{ch2}", "\\iffalse\\include{ch2}\\fi");
    let analysis = Machine::analyze(&skipped, Some(&path), &cfg);
    assert_eq!((count(&analysis, "file-not-read"), said(&analysis)), (0, 0));
    let mut short = cfg.clone();
    short.limits.steps = 1000;
    let analysis = Machine::analyze(&source, Some(&path), &short);
    let unread = count(&analysis, "file-not-read");
    assert!(unread > 0);
}

fixtures! {
    tikz_halign_node_with_rounded_corners("tikz_halign_node_rounded", "main.tex");
}

/// Red until the learned summaries replace the digit arms.
const TIKZ_LOOP_FORKS: u64 = 543;

#[test]
fn tikz_loop_of_unknown_height_nodes_converges() {
    let Some(a) = check("call_summary_tikz_loop", "main.tex", &[]) else { return };
    assert!(a.forks <= TIKZ_LOOP_FORKS, "{} forks", a.forks);
    assert!(count(&a, "call-summarized") <= 20, "{}", count(&a, "call-summarized"));
}

#[test]
fn inline_math_nodes_in_a_saved_box_stay_known() {
    let Some(a) = check("inline_math_nodes_in_a_saved_box", "main.tex", &[]) else { return };
    assert_eq!(a.peak_paths, 1, "paths parted");
}

#[test]
fn inline_list_in_a_framed_node_stays_known() {
    let Some(a) = check("inline_list_in_a_framed_node", "main.tex", &[]) else { return };
    assert!(a.peak_paths <= 2, "{} paths", a.peak_paths);
}

#[test]
fn ligature_words_in_framed_nodes_stay_known() {
    let Some(a) = check("ligature_words_in_framed_nodes", "main.tex", &[]) else { return };
    assert!(a.peak_paths <= 2, "{} paths", a.peak_paths);
}

#[test]
fn inline_math_scripts_in_a_saved_box_stay_known() {
    let Some(a) = check("inline_math_scripts_in_a_saved_box", "main.tex", &[]) else { return };
    assert_eq!(a.peak_paths, 1, "paths parted");
}

#[test]
fn centered_picture_in_a_saved_parbox_has_its_exact_size() {
    let Some(a) = check("centered_picture_in_a_saved_parbox", "main.tex", &[]) else { return };
    assert_eq!(crate::support::body(&a, "SketchSize"), "72.45232pt/43.58429pt/38.58427pt");
    assert_eq!(a.peak_paths, 1, "paths parted");
}

peak_fixtures! {
    pgfmath_of_unknown_integer_three_times("call_summary_pgfmath_thrice", "main.tex");
}

fixtures! {
    notebook_cells_with_inline_code_end("call_summary_cells", "main.tex");
}

peak_fixtures! {
    inline_listing_with_two_char_literate_converges("inline_listing_two_char_literate", "main.tex");
}

fixtures! {
    tikz_fit_around_quotation_node("tikz_fit_enquote_small_node", "main.tex");
    tikz_rounded_node_of_uncertain_lines("tikz_rounded_node_uncertain_lines", "main.tex");
    date_today_with_siunitx_units("date_today_siunitx", "main.tex");
}

const ROUND_STEPS: u64 = 1_000_000;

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

#[test]
fn rounding_math_of_an_unknown_dimension_ends_bounded() {
    rounding_ends_bounded("math_unknown.tex");
}

#[test]
fn rounding_math_of_an_interval_dimension_ends_bounded() {
    rounding_ends_bounded("math_interval.tex");
}

#[test]
fn rounding_a_path_at_an_unknown_dimension_ends_bounded() {
    rounding_ends_bounded("round_unknown.tex");
}

#[test]
fn rounding_a_path_at_an_interval_dimension_ends_bounded() {
    rounding_ends_bounded("round_interval.tex");
}

#[test]
fn rounding_corners_at_unknown_points_raises_nothing() {
    check("round_unknown_dimension", "round_unknown.tex", &[]);
}

#[test]
fn pgfmath_atan2_of_unknown_widths_raises_nothing() {
    let Some(a) = check("pgfmath_unknown_dims", "atan2.tex", &[]) else { return };
    assert!(raised(&a).is_empty(), "{:?}", raised(&a));
}

#[test]
fn rounded_fit_around_an_unknown_size_node_raises_nothing() {
    let Some(control) = check("pgfmath_unknown_dims", "fit_plain.tex", &[]) else { return };
    let Some(a) = check("pgfmath_unknown_dims", "fit_rounded.tex", &[]) else { return };
    assert!(raised(&a).is_empty(), "{:?}", raised(&a));
    assert!(a.forks <= 2 * control.forks, "{} forks, the fit alone {}", a.forks, control.forks);
}

const ARROW_FORKS: u64 = 4_000;

fn arrow_joins_its_digit_arms(main: &str) {
    let Some(a) = check("arrow_to_unknown_width_node", main, &[]) else { return };
    assert_eq!(count(&a, "caused-library-error"), 0, "{main}: a false error");
    assert!(a.forks <= ARROW_FORKS, "{main}: {} forks", a.forks);
}

#[test]
fn draw_arrow_to_a_node_of_unknown_width_joins_its_digit_arms() {
    arrow_joins_its_digit_arms("draw.tex");
}

#[test]
fn graph_arrow_to_a_node_of_unknown_width_joins_its_digit_arms() {
    arrow_joins_its_digit_arms("graph.tex");
}

const DIVIDE_FORKS: u64 = 20;

const RECIPROCAL_FORKS: u64 = 10;

#[test]
fn one_pgfmath_divide_of_two_intervals_stays_on_few_forks() {
    let Some(a) = check("pgfmath_divide_of_intervals", "div1.tex", &[]) else { return };
    assert!(a.forks <= DIVIDE_FORKS, "{} forks", a.forks);
}

/// RED (owner: Root L (W2)).
#[test]
fn four_pgfmath_divides_of_two_intervals_stay_on_few_forks() {
    let Some(a) = check("pgfmath_divide_of_intervals", "div2h.tex", &[]) else { return };
    assert!(a.forks <= 4 * DIVIDE_FORKS, "{} forks", a.forks);
}

const DIVIDES_LEARNED_FORKS: u64 = 500;

#[test]
fn pgfmath_divides_learn_past_their_scratch_names() {
    let Some(a) = check("pgfmath_divide_of_intervals", "div2h.tex", &[]) else { return };
    assert!(a.forks <= DIVIDES_LEARNED_FORKS, "{} forks", a.forks);
}

#[test]
fn one_pgfmath_reciprocal_of_an_interval_stays_on_few_forks() {
    let Some(a) = check("pgfmath_divide_of_intervals", "rec1.tex", &[]) else { return };
    assert!(a.forks <= RECIPROCAL_FORKS, "{} forks", a.forks);
}

#[test]
fn a_breakable_blanker_box_around_a_rule_of_unknown_height_ends() {
    check("tcolorbox_unknown_height_hang", "main.tex", &[]);
}

#[test]
fn a_breakable_blanker_box_of_unknown_height_is_no_loop_of_its_sibling_paths() {
    let Some((a, ..)) = analyzed("tcolorbox_unknown_height_hang", "main.tex", |_| {}) else { return };
    let cuts: Vec<_> =
        a.facts.diagnostics.iter().filter(|d| CUT_CODES.contains(&d.code.as_str())).map(|d| &d.message).collect();
    assert!(cuts.is_empty(), "{cuts:?}");
    assert!(a.steps - a.load_steps < STEP_BUDGET, "{} steps", a.steps - a.load_steps);
    assert!(a.peak_paths <= SPLIT_BOX_PATHS, "{} paths", a.peak_paths);
}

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

#[test]
fn include_after_a_float_with_hyperref_reads_the_next_part() {
    let Some(a) = check("include_after_float_with_hyperref", "main.tex", &[]) else { return };
    assert!(crate::support::defined(&a, "ReadB"), "the second part was not read");
}

#[test]
fn a_short_breakable_tcolorbox_ends_cleanly() {
    check("breakable_tcolorbox_short_text", "main.tex", &[]);
}

#[test]
fn a_node_of_unknown_minimum_height_parses_its_other_lengths() {
    check("tikz_node_unknown_minimum_height", "main.tex", &[]);
}

#[test]
fn adding_to_a_bounded_count_raises_nothing() {
    check("pgfmath_bounded_count_plus_one", "main.tex", &[]);
}

#[test]
fn hex_of_two_wide_random_numbers_raises_nothing() {
    let Some(a) = check("expl3_two_wide_rand_hex", "main.tex", &[]) else { return };
    let caused: Vec<_> = satex::linter::lint(&a).into_iter().filter(|r| r["code"] == "caused-library-error").collect();
    assert!(caused.is_empty(), "{caused:?}");
}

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

#[test]
fn library_body_past_the_end_of_an_input_is_reported() {
    let Some(a) = analyze_with_library("library_body_past_input_end", "mwe.tex") else { return };
    assert!(defined(&a, "SatexReachedEnd") && defined(&a, "AfterInput"));
    assert!(count(&a, "file-ended") > 0);
}

#[test]
fn document_call_past_the_end_of_the_file_stays_an_error() {
    let Some(a) = analyze_with_library("library_body_past_input_end", "delim.tex") else { return };
    assert_eq!(count(&a, "runaway-argument"), 1);
}

#[test]
fn reparsing_a_pgfmath_result_of_unknown_width_raises_nothing() {
    check("pgfmath_reparse_unknown_width", "main.tex", &[]);
}

#[test]
fn a_float_after_the_title_page_stays_bounded() {
    if koma_takes_unexpandable_options() {
        check_within("thesis_notebook_a4", "float_after_title.tex", &[], &[], FLOAT_AFTER_TITLE_STEPS);
    }
}

/// TeX Live 2022's scrbase puts the option in a `\csname`, so pdflatex stops there.
fn koma_takes_unexpandable_options() -> bool {
    crate::support::engine_accepts(r"\documentclass[x=a\ b]{article}\usepackage{scrhack}\begin{document}\end{document}")
}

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
    let named = |a: &Analysis| a.facts.diagnostics.iter().any(|d| d.code == Code::PageOneArm);
    assert!(defined(&on, "SatexReachedEnd"));
    assert!(named(&on));
    assert!(!named(&off));
    assert!(on.peak_paths <= off.peak_paths, "{} > {}", on.peak_paths, off.peak_paths);
}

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
    assert!(two.facts.diagnostics.iter().any(|d| d.code == Code::PositionAssumed));
    let gaps: Vec<_> = two.facts.diagnostics.iter().filter(|d| d.severity == Severity::Unsupported).collect();
    assert!(gaps.is_empty(), "{gaps:?}");
    assert!(defined(&two, "pc@annot@quadpoints"));
    assert!(two.forks <= one.forks, "run 2 forked {} times, run 1 {}", two.forks, one.forks);
    assert!(two.peak_paths <= one.peak_paths, "{} > {} paths", two.peak_paths, one.peak_paths);
}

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
    assert!(analysis.facts.diagnostics.iter().any(|d| d.code == Code::NestingWidened));
    assert!(defined(&analysis, "SameAsBefore"), "{}", crate::support::presence(&analysis, "SameAsBefore"));
}

#[test]
fn thesis_class_with_notebook_figure_a4() {
    if koma_takes_unexpandable_options() {
        check_within("thesis_notebook_a4", "main.tex", &[], &[], NOTEBOOK_A4_STEPS);
    }
}

#[test]
fn notecolumn_loop_over_slnc_file() {
    check_within("thesis_slnc", "mwe.tex", &["mwe.slnc"], &[], NOTECOLUMN_SLNC_STEPS);
}

#[test]
fn notecolumn_slnc_on_master_thesis_title_page() {
    check_within("notecolumn_slnc_ma", "mwe.tex", &["mwe.slnc"], &[], NOTECOLUMN_MA_STEPS);
}

#[test]
fn a_map_at_an_unknown_depth_keeps_its_items() {
    let Some(a) = check("expl3_map_unknown_depth", "main.tex", &[]) else { return };
    assert!(crate::support::defined(&a, "X"), "the map body ran on every path: {}", crate::support::presence(&a, "X"));
}

#[test]
fn notecolumn_clear_loop_ships_the_stale_note_page() {
    let Some(a) = check("notecolumn_stale_note", "main.tex", &[]) else { return };
    // TeX Live 2022's scrlayer-notecolumn ships 2: the installed engine says which.
    let source = std::fs::read_to_string(dir("notecolumn_stale_note").join("main.tex")).unwrap();
    let source = source.replacen("\\gdef\\SatexReachedEnd", "\\typeout{SHIPPED \\Shipped}\\gdef\\SatexReachedEnd", 1);
    assert_eq!(crate::support::body(&a, "Shipped"), crate::support::engine_typeout(&source, "SHIPPED", "4"));
}

#[test]
fn call_summary_pops_a_deeper_stack() {
    let Some(a) = check("call_summary_pop", "main.tex", &[]) else { return };
    assert!(defined(&a, "ok"), "the second pop gives K");
}

#[test]
fn call_summary_keeps_no_text_of_other_arguments() {
    let Some(a) = check("call_summary_own_argument", "main.tex", &[]) else { return };
    assert!(defined(&a, "ok") && crate::support::undefined(&a, "WRONG"), "max(\\cnt,10) is 10");
}

#[test]
fn call_summary_peeks_at_a_known_top() {
    let Some(a) = check("call_summary_peek", "main.tex", &[]) else { return };
    assert!(defined(&a, "ok"), "the peek gives K");
}

fn number_after(source: &str, marker: &str) -> i64 {
    let rest = &source[source.find(marker).unwrap_or_else(|| panic!("{marker} in the fixture")) + marker.len()..];
    rest[..rest.find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len())].parse().expect("a number")
}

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
        a.facts.diagnostics.iter().filter(|d| d.code == Code::UnreadDocument).map(|d| &d.message).collect();
    assert!(dropped.is_empty(), "{dropped:?}");
}

#[test]
fn a_build_ends_where_its_files_get_less_known() {
    if !installed() {
        return;
    }
    let root = dir("biblatex_backref_moving_pages");
    let path = root.join("main.tex");
    let source = std::fs::read_to_string(&path).expect("fixture source");
    let mut cfg = crate::support::discover(&root);
    (cfg.limits.build_runs, cfg.limits.build_widen_after) = (5, 3);
    let build = Machine::analyze_build(&source, Some(&path), &cfg);
    let unsettled = build.facts.diagnostics.iter().any(|d| d.code == Code::BuildUnsettled);
    let capped = build.limits.iter().any(|l| l.key == "build_runs");
    assert!(unsettled || !capped, "{} runs, never settled", build.build_runs);
}

#[test]
fn back_references_of_moving_pages_raise_no_error() {
    check("biblatex_backref_moving_pages", "main.tex", &[]);
}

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

fn said(source: &str, cfg: &satex::project::config::Config, code: &str) -> Vec<String> {
    let lints = satex::linter::lint(&Machine::analyze(source, None, cfg));
    let of = lints.into_iter().filter(|l| l["code"] == code);
    of.map(|l| format!("{}: {}", l["line"], l["message"].as_str().unwrap_or_default())).collect()
}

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

#[test]
fn intertext_in_align_raises_nothing() {
    if !installed() {
        return;
    }
    let source = "\\documentclass{article}\n\\usepackage{amsmath}\n\\begin{document}\n\\begin{align*}\n\
                  a &= 1 \\\\\n\\intertext{ok}\nb &= 2\n\\end{align*}\n\\end{document}\n";
    assert_eq!(said(source, &crate::support::config(), "raised-error"), Vec::<String>::new());
}
