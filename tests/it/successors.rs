//! Package rules. `package-successor` names a package a successor continues, and the fix loads the
//! successor in its place, unless the move would break. The rules on how loads relate are
//! `package-load-order`, `redundant-package-load` and `unknown-package-name`.

use crate::support::installed;
use satex::analysis::machine::Machine;
use satex::project::config::{Config, Load};

/// Each finding of `codes` as code, message and its edits' replacements, on
/// a document with `preamble` and `body`; `files` are written beside it.
fn lint(
    name: &str,
    codes: &[&str],
    preamble: &str,
    body: &str,
    files: &[(&str, &str)],
) -> Vec<(String, String, Vec<String>)> {
    let directory = crate::support::tmp_root().join("satex-successors").join(format!("{name}-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    for (file, text) in files {
        std::fs::write(directory.join(file), text).unwrap();
    }
    let document = format!("\\documentclass{{article}}\n{preamble}\\begin{{document}}\n{body}\n\\end{{document}}\n");
    let main = directory.join("main.tex");
    std::fs::write(&main, &document).unwrap();
    let cfg = Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() };
    let analysis = Machine::analyze(&document, Some(&main), &cfg);
    let out = satex::linter::lint(&analysis)
        .into_iter()
        // what `satex lint` shows without `--all`: a library's `\csname` is not the document's to change
        .filter(|r| codes.iter().any(|c| r["code"] == *c) && r["origin"] != "library")
        .map(|r| {
            let edits = r.get("edits").and_then(|e| e.as_array()).into_iter().flatten();
            let replacements = edits.map(|e| e["replacement"].as_str().unwrap_or_default().to_string()).collect();
            let text = |key: &str| r[key].as_str().unwrap_or_default().to_string();
            (text("code"), text("message"), replacements)
        })
        .collect();
    let _ = std::fs::remove_dir_all(&directory);
    out
}

/// The `package-successor` findings as message and replacements.
fn found(name: &str, preamble: &str, files: &[(&str, &str)]) -> Vec<(String, Vec<String>)> {
    lint(name, &["package-successor"], preamble, "x", files).into_iter().map(|(_, m, r)| (m, r)).collect()
}

/// wrapfig in a list of packages: named, and only its name is replaced.
#[test]
fn wrapfig_is_continued_by_wrapfig2() {
    if !crate::support::installed_file_has("wrapfig2.sty", "") {
        return;
    }
    let found = found("wrapfig", "\\usepackage{graphicx, wrapfig}\n", &[]);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].0.starts_with("`wrapfig` is continued by `wrapfig2`: "), "{found:?}");
    assert_eq!(found[0].1, ["wrapfig2"]);
    // wrapfig gives `\\par` another meaning beside a figure. Pins: that counted as a command the document loses
    let body = "One.\\par\\begin{wrapfigure}{r}{3cm}x\\end{wrapfigure}\nTwo.\\par";
    let found = lint("wrapfig-par", &["package-successor"], "\\usepackage{wrapfig}\n", body, &[]);
    assert_eq!(found.iter().map(|f| f.2.clone()).collect::<Vec<_>>(), [["wrapfig2"]]);
}

/// A package that loads wrapfig itself keeps it, and wrapfig2 refuses to load beside it: no finding.
/// A document without wrapfig gets none either.
#[test]
fn no_successor_where_the_move_breaks() {
    if !installed() {
        return;
    }
    let loader = ("mywrap.sty", "\\ProvidesPackage{mywrap}\n\\RequirePackage{wrapfig}\n\\newcommand\\mywrap{}\n");
    let found = self::found("loaded", "\\usepackage{wrapfig}\n\\usepackage{mywrap}\n", &[loader]);
    assert!(found.is_empty(), "{found:?}");
    assert!(self::found("none", "\\usepackage{graphicx}\n", &[]).is_empty());
}

/// Each pair beyond wrapfig: named, and only its name is replaced. Packages TeX Live no longer
/// ships are stubbed beside the document.
#[test]
fn old_packages_are_continued_by_their_successors() {
    if !installed() {
        return;
    }
    let stub = |name: &str, body: &str| (format!("{name}.sty"), format!("\\ProvidesPackage{{{name}}}\n{body}\n"));
    // the real here and fancyheadings load their successor themselves. Pins: that load silenced the rule
    for (old, new, body) in [
        ("here", "float", "\\RequirePackage{float}"),
        ("fancyheadings", "fancyhdr", "\\RequirePackage{fancyhdr}"),
        ("caption2", "caption", ""),
        ("scrpage2", "scrlayer-scrpage", ""),
    ] {
        let (file, body) = stub(old, body);
        let found = found(&format!("pair-{old}"), &format!("\\usepackage{{{old}}}\n"), &[(&file, &body)]);
        assert_eq!(found.len(), 1, "{old}: {found:?}");
        assert!(found[0].0.starts_with(&format!("`{old}` is continued by `{new}`: ")), "{found:?}");
        assert_eq!(found[0].1, [new], "{old}");
    }
}

/// What l2tabu (v2.4) names as obsolete with a successor is reported, and the fix is offered only where the
/// document still compiles with it (each pair tried with pdflatex). A command the successor lacks or reads another
/// way blocks the fix: `\unit{1}{\metre}` and `\mathfrak` stop with "Undefined control sequence" after the switch.
/// Pins: `times` and `subfigure` had no entry.
#[test]
fn packages_l2tabu_calls_obsolete_name_their_successor() {
    if !installed() {
        return;
    }
    let figure = "\\begin{figure}\\subfigure[One]{A}\\caption{x}\\end{figure}";
    let rows = [
        ("times", "mathptmx", "x", "helvet", Some("mathptmx")),
        ("palatino", "mathpazo", "x", "helvet", Some("mathpazo")),
        ("utopia", "fourier", "x", "T1", Some("fourier")),
        ("subfigure", "subfig", figure, "\\subfloat", Some("[config=altsf]{subfig}")),
        ("subfigure", "subfig", "\\renewcommand\\subcapsize{\\tiny}\\subcapsize x", "\\captionsetup", None),
        ("subfigure", "subfig", "\\renewcommand\\subcapsize{\\tiny}", "\\captionsetup", None),
        ("euler", "eulervm", "$x$", "\\mathfrak", Some("eulervm")),
        ("euler", "eulervm", "$\\mathfrak{x}$", "eufrak", None),
        ("SIunits", "siunitx", "\\unit{1}{\\metre}", "\\SI{1}{\\metre}", None),
        ("sistyle", "siunitx", "\\SI{1}{m/s}", "\\sisetup", Some("siunitx")),
        ("anysize", "geometry", "x", "\\marginsize", Some("geometry")),
    ];
    // a successor this TeX Live lacks has no row, and none at all is no TeX Live to check on
    let there = rows.into_iter().filter(|r| crate::support::installed_file_has(&format!("{}.sty", r.1), ""));
    for (old, new, body, says, fix) in crate::support::some(there, "successor package installed") {
        let name = format!("obsolete-{old}-{}", fix.is_some());
        let found = lint(&name, &["package-successor"], &format!("\\usepackage{{{old}}}\n"), body, &[]);
        assert_eq!(found.len(), 1, "{old}: {found:?}");
        assert!(found[0].1.starts_with(&format!("`{old}` is continued by `{new}`: ")), "{found:?}");
        assert!(found[0].1.contains(says), "{old}: {found:?}");
        assert_eq!(found[0].2, fix.into_iter().collect::<Vec<_>>(), "{old} with {body}");
    }
}

/// A package file `name.sty` with `body`.
fn sty(name: &str, body: &str) -> (String, String) {
    (format!("{name}.sty"), format!("\\ProvidesPackage{{{name}}}\n{body}\n"))
}

/// The `package-load-order` findings with `pkga` and `pkgb` as given, loaded
/// in that order, and a body that uses `\greet`.
fn load_order(name: &str, a: &str, b: &str, body: &str) -> Vec<(String, String, Vec<String>)> {
    let (a, b) = (sty("pkga", a), sty("pkgb", b));
    let files = [(a.0.as_str(), a.1.as_str()), (b.0.as_str(), b.1.as_str())];
    lint(name, &["package-load-order"], "\\usepackage{pkga}\n\\usepackage{pkgb}\n", body, &files)
}

/// pkgb's `\def` silently replaces the `\greet` pkga made, and the document uses it. pkga's `\def`
/// does not check, so loading pkgb first keeps pkga's version: the fix moves pkgb's line above pkga's.
#[test]
fn a_later_package_overriding_a_used_command_is_reported() {
    if !installed() {
        return;
    }
    let found = load_order("order", "\\def\\greet{A}", "\\def\\greet{B}", "\\greet");
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(
        found[0].1,
        "`pkgb` redefines `\\greet`, which `pkga` made: loading `pkgb` before `pkga` keeps `pkga`'s version"
    );
    assert_eq!(found[0].2, ["\\usepackage{pkgb}\n", ""], "{found:?}");
}

/// pkga's `\newcommand` would refuse a `\greet` pkgb made first: the finding
/// stays, without the promise and the move.
#[test]
fn a_checked_definition_gets_no_move() {
    if !installed() {
        return;
    }
    let found = load_order("checked", "\\newcommand\\greet{A}", "\\def\\greet{B}", "\\greet");
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].1, "`pkgb` redefines `\\greet`, which `pkga` made");
    assert!(found[0].2.is_empty(), "{found:?}");
}

/// The other order is promised only where a run of it keeps pkga's version. Bug pinned: breqn and physics, subfig and
/// subfigure, hyperref and natbib were told to swap, and the later package's version held all the same.
#[test]
fn an_order_that_keeps_nothing_is_not_promised() {
    if !installed() {
        return;
    }
    let promised = |name, a, b| {
        let found = load_order(name, a, b, "\\greet");
        assert_eq!(found.len(), 1, "{name}: {found:?}");
        found[0].1.contains("keeps") || !found[0].2.is_empty()
    };
    let (a, b) = ("\\def\\greet{A}", "\\def\\greet{B}");
    assert!(promised("swap", a, b));
    assert!(!promised("gives-way", "\\@ifundefined{greet}{\\def\\greet{A}}{}", b));
    let later = "\\def\\ran{}\\def\\greet{B}";
    let fails = "\\def\\greet{A}\\ifdefined\\ran\\PackageError{pkga}{too late}{}\\fi";
    assert!(!promised("fails", fails, later));
    let warns = "\\def\\greet{A}\\ifdefined\\ran\\PackageWarning{pkga}{too late}\\fi";
    assert!(!promised("warns", warns, later));
}

/// No finding where pkgb adapts pkga on purpose (it asks `\@ifpackageloaded{pkga}`), nor for a
/// name the document never uses.
#[test]
fn intended_patches_and_unused_names_stay_quiet() {
    if !installed() {
        return;
    }
    let adapts = "\\@ifpackageloaded{pkga}{\\def\\greet{B}}{}";
    assert!(load_order("adapts", "\\def\\greet{A}", adapts, "\\greet").is_empty());
    assert!(load_order("unused", "\\def\\greet{A}", "\\def\\greet{B}", "x").is_empty());
}

/// Only code adapts to a package. Fault pinned: a comment that named the other package silenced the rule.
#[test]
fn a_comment_that_names_a_package_adapts_nothing() {
    if !installed() {
        return;
    }
    let found = load_order("comment", "\\def\\greet{A}", "% unlike pkga\n\\def\\greet{B}", "\\greet");
    assert_eq!(found.len(), 1, "{found:?}");
}

/// A definition made only where the later package is absent is not made in the other order, so that order keeps
/// nothing. Bug pinned: amsmath after hyperref was to be loaded first to keep hyperref's `equation`, which hyperref
/// patches only without amsmath.
#[test]
fn a_definition_that_asks_for_the_later_package_is_no_load_order() {
    if !installed() {
        return;
    }
    let asks = "\\@ifpackageloaded{pkgb}{}{\\def\\greet{A}}";
    assert!(load_order("asks", asks, "\\def\\greet{B}", "\\greet").is_empty());
    let hyperref = "\\usepackage{hyperref}\n\\usepackage{amsmath}\n";
    let display = "\\begin{equation}x\\end{equation} \\[y\\]";
    let found = lint("hyperref-amsmath", &["package-load-order"], hyperref, display, &[]);
    assert!(found.is_empty(), "{found:?}");
}

/// Another order must have something to keep. A pkgb that saves pkga's `\greet` and runs it loses nothing, and
/// a pair an error calls incompatible works in no order. Pins the truth review of 2026-12-24 (beamer's `\appendix`
/// kept by appendixnumberbeamer, biblatex refusing natbib).
#[test]
fn a_wrapped_or_refused_command_is_no_load_order() {
    if !installed() {
        return;
    }
    // the pair without wrap or refusal is reported
    assert!(!load_order("plain", "\\def\\greet{A}", "\\def\\greet{B}", "\\greet").is_empty());
    let wraps = "\\let\\pkgbgreet\\greet\n\\def\\greet{\\pkgbgreet!}";
    assert!(load_order("wraps", "\\def\\greet{A}", wraps, "\\greet").is_empty());
    let refused = "\\def\\greet{B}\\PackageError{pkga}{Incompatible package 'pkgb'}{}";
    assert!(load_order("refused", "\\def\\greet{A}", refused, "\\greet").is_empty());
}

/// A package whose command the document ran was used, whoever defines the command later. Pins `unused-package`
/// at appendixnumberbeamer, whose `\appendix` replaces itself when it runs.
#[test]
fn a_command_used_and_then_replaced_was_used() {
    if !installed() {
        return;
    }
    let (name, text) = sty("pkga", "\\def\\greet{A}");
    let run = |id, body| lint(id, &["unused-package"], "\\usepackage{pkga}\n", body, &[(&name, &text)]).len();
    assert_eq!(run("used-then-lost", "\\greet \\def\\greet{mine}\\greet"), 0);
    assert_eq!(run("lost-unused", "\\def\\greet{mine}\\greet"), 1);
    // without the package it stops with "Command \greet undefined"
    assert_eq!(run("lost-asked", "\\renewcommand\\greet{mine}\\greet"), 0);
}

/// pkgb redefines `\greet` but restores pkga's version, changing it again only inside a group. The
/// document's `\greet` reads pkga's meaning, so the order changes nothing (babel and amsmath's `\[`,
/// c3-4). The real pair too.
#[test]
fn a_redefinition_the_use_does_not_read_is_no_load_order() {
    if !installed() {
        return;
    }
    let restores = "\\let\\saved\\greet\n\\def\\greet{B}\n\\let\\greet\\saved\n\\begingroup\\def\\greet{C}\\endgroup";
    assert!(load_order("restores", "\\def\\greet{A}", restores, "\\greet").is_empty());
    let babel = "\\usepackage{amsmath}\n\\usepackage[english]{babel}\n";
    let found = lint("babel", &["package-load-order"], babel, "Text \\[x\\]", &[]);
    assert!(found.is_empty(), "{found:?}");
}

/// A later package can only replace what is there. babel's `\let\[` holds inside one group and is gone when
/// amsmath makes its `\[`, which replaces the kernel's. A `\gdef` in a group stays, and is replaced. Pins: the first
/// definition of the name anywhere counted as the one that was lost.
#[test]
fn a_definition_gone_with_its_group_is_not_replaced() {
    if !installed() {
        return;
    }
    let order = |name, a| load_order(name, a, "\\def\\greet{B}", "\\greet").len();
    assert_eq!(order("local", "\\begingroup\\def\\greet{A}\\endgroup"), 0);
    assert_eq!(order("lasting", "\\begingroup\\gdef\\greet{A}\\endgroup"), 1);
    let babel = "\\usepackage[ngerman]{babel}\n\\usepackage{amsmath}\n";
    let found = lint("babel-first", &["package-load-order"], babel, "Text \\[x\\]", &[]);
    assert!(found.is_empty(), "{found:?}");
}

/// cleveref checks that it comes after hyperref and raises an error at `\begin{document}`
/// otherwise. The error carries the move as a safe fix, so `--fix` repairs it (c3-4, it stayed after `--fix`).
#[test]
fn a_package_order_check_gets_the_move_fix() {
    if !installed() {
        return;
    }
    let preamble = "\\usepackage{cleveref}\n\\usepackage{hyperref}\n";
    let found = lint("cleveref", &["raised-error"], preamble, "x", &[]);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].1.contains("cleveref must be loaded after hyperref"), "{found:?}");
    assert_eq!(found[0].2, ["\\usepackage{cleveref}\n", ""], "{found:?}");
}

/// graphicx loads graphics, so the document's own `\\usepackage{graphics}` after it does nothing:
/// reported once, as redundant, not also as a duplicate. The document's own load twice and a load
/// with a new option are not redundant.
#[test]
fn a_load_a_package_made_already_is_redundant() {
    if !installed() {
        return;
    }
    let codes = ["redundant-package-load", "duplicate-package"];
    let kinds = |found: &[(String, String, Vec<String>)]| found.iter().map(|f| f.0.clone()).collect::<Vec<_>>();
    let found = lint("redundant", &codes, "\\usepackage{graphicx}\n\\usepackage{graphics}\n", "x", &[]);
    assert_eq!(kinds(&found), ["redundant-package-load"], "{found:?}");
    assert!(found[0].1.starts_with("`graphicx` loads `graphics` already, by the request at main.tex:2:"), "{found:?}");
    assert_eq!(found[0].2, [""], "{found:?}");
    let twice = lint("twice", &codes, "\\usepackage{graphicx}\n\\usepackage{graphicx}\n", "x", &[]);
    assert_eq!(kinds(&twice), ["duplicate-package"], "{twice:?}");
    let draft = lint("draft", &codes, "\\usepackage{graphicx}\n\\usepackage[draft]{graphics}\n", "x", &[]);
    assert!(draft.is_empty(), "{draft:?}");
}

/// A package that stores a request in a macro and calls it later (amsart.cls `\def`s `\@tempa` to
/// `\RequirePackage{amsmath}`, then runs `\@tempa`) loads at that call in its own file. The load
/// stood at the kernel's `\@@input` inside `\RequirePackage`, as the call's text names no file.
#[test]
fn a_load_a_package_stored_in_a_macro_stands_at_the_call() {
    if !installed() {
        return;
    }
    // A line after each request: the look for `[date]` stays in the file.
    let pkgb = "\\ProvidesPackage{pkgb}\n\\def\\loadit{\\RequirePackage{pkgc}}\n\\loadit\n\\relax\n";
    let files =
        [("pkgb.sty", pkgb), ("pkgc.sty", "\\ProvidesPackage{pkgc}\n"), ("pre.tex", "\\usepackage{pkgc}\n\\relax\n")];
    // Loaded from an input file, the second request is no `redundant-package-load`.
    let found = lint("stored", &["duplicate-package"], "\\usepackage{pkgb}\n\\input{pre}\n", "x", &files);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].1, "pkgc is already loaded by pkgb at pkgb.sty:3:1", "{found:?}");
}

/// `graphix` is one letter from the installed `graphicx`: reported as a typo with the name replaced,
/// not again as an unresolved file. A name far from every package stays `unresolved-file`.
#[test]
fn a_misspelled_package_names_the_installed_one() {
    if !installed() {
        return;
    }
    let codes = ["unknown-package-name", "unresolved-file"];
    let found = lint("typo", &codes, "\\usepackage{amsmath,graphix}\n", "x", &[]);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].0, "unknown-package-name");
    assert_eq!(found[0].1, "`graphix` is not installed, but `graphicx` is");
    assert_eq!(found[0].2, ["graphicx"]);
    let far = lint("far", &codes, "\\usepackage{qzqzqzqzqzq}\n", "x", &[]);
    assert_eq!(far.iter().map(|f| f.0.as_str()).collect::<Vec<_>>(), ["unresolved-file"], "{far:?}");
}

/// LaTeX stops at a package it cannot find, whatever hint a rule has for it. Bug pinned: a name near
/// an installed one (`Graphicx` on a case-sensitive disk) was only a warning, so `satex lint` passed a document
/// pdflatex ends at with "File `Graphicx.sty' not found".
#[test]
fn a_missing_package_with_a_hint_is_still_an_error() {
    if !installed() {
        return;
    }
    let document = "\\documentclass{article}\n\\usepackage{graphix}\n\\begin{document}\nx\n\\end{document}\n";
    let cfg = Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() };
    let found = satex::linter::lint(&Machine::analyze(document, None, &cfg));
    let named: Vec<_> = found.iter().filter(|r| r["code"] == "unknown-package-name").collect();
    assert_eq!(named.len(), 1, "{found:?}");
    assert_eq!(named[0]["severity"], "error", "{named:?}");
}

/// The LaTeX team's advice (LaTeX News 42): enumitem for enumerate, amsthm for theorem, fancyvrb
/// for verbatim. enumitem reads `[(a)]` only with `shortlabels`, which the fix adds.
#[test]
fn the_latex_teams_advice_is_followed() {
    if !installed() {
        return;
    }
    for (old, new) in [("enumerate", "[shortlabels]{enumitem}"), ("theorem", "amsthm"), ("verbatim", "fancyvrb")] {
        let found = found(&format!("news-{old}"), &format!("\\usepackage{{{old}}}\n"), &[]);
        assert_eq!(found.len(), 1, "{old}: {found:?}");
        assert!(found[0].0.contains("the LaTeX team recommends"), "{found:?}");
        assert_eq!(found[0].1, [new], "{old}");
    }
}

/// xcolor has all of color and more, so a document loads it instead. One that loads both is left alone.
#[test]
fn xcolor_takes_the_place_of_color() {
    if !installed() {
        return;
    }
    let old = found("color", "\\usepackage{color}\n", &[]);
    assert_eq!(old.iter().map(|f| f.1.clone()).collect::<Vec<_>>(), [["xcolor"]], "{old:?}");
    assert!(found("xcolor", "\\usepackage{xcolor}\n", &[]).is_empty());
}

/// L2tabu names a4wide, `\bf` and `\over` as obsolete. geometry sets other margins, so
/// the load gets no edit. article makes `\bf` with `\DeclareOldFontCommand` (article.cls),
/// and a `\bf` of the document is another command. Fault pinned: old packages without a drop-in successor and old font
/// commands had no finding.
#[test]
fn what_l2tabu_calls_obsolete_is_reported() {
    if !installed() {
        return;
    }
    let wide = found("a4wide", "\\usepackage{a4wide}\n", &[]);
    assert!(wide.len() == 1 && wide[0].1.is_empty(), "{wide:?}");
    let rows = [
        ("{\\bf Keep} it.", "old-font-command", 1),
        ("$x_{\\rm a}$", "old-font-command", 1),
        ("{\\bfseries Keep} \\textbf{it} $\\mathrm{a}$.", "old-font-command", 0),
        ("\\renewcommand\\bf{\\bfseries}{\\bf Keep} it.", "old-font-command", 0),
        ("${1 \\over 2}$", "primitive-tex-command", 1),
        ("$\\frac{1}{2}$", "primitive-tex-command", 0),
    ];
    for (i, (body, code, expected)) in rows.into_iter().enumerate() {
        let found = lint(&format!("old-{i}"), &[code], "", body, &[]);
        assert_eq!(found.len(), expected, "{body}: {found:?}");
    }
}

/// A command the successor lacks keeps the finding but drops the fix, which would leave it
/// undefined. So does a package list, which has no place for the successor's option.
#[test]
fn a_successor_that_lacks_a_used_command_gets_no_fix() {
    if !installed() {
        return;
    }
    let used = |name: &str, preamble: &str, body: &str| {
        let found = lint(name, &["package-successor"], preamble, body, &[("t.txt", "x\n")]);
        assert_eq!(found.len(), 1, "{name}: {found:?}");
        assert!(found[0].2.is_empty(), "{name}: {found:?}");
    };
    used("lost-input", "\\usepackage{verbatim}\n", "\\verbatiminput{t.txt}");
    used("lost-comment", "\\usepackage{verbatim}\n", "x\\begin{comment}\ny\n\\end{comment}\n");
    used("lost-font", "\\usepackage{theorem}\n\\theorembodyfont{\\rmfamily}\n\\newtheorem{thm}{T}\n", "x");
    used(
        "lost-style",
        "\\usepackage{theorem}\n\\theoremstyle{break}\n\\newtheorem{thm}{T}\n",
        "\\begin{thm}x\\end{thm}",
    );
    used("lost-option", "\\usepackage{enumerate,xcolor}\n", "x");
}

/// The kernel's `\begin{document}` hook loads `epstopdf-base` for graphicx under pdfTeX.
/// The document never named it, so it is no request of the document, and `preamble-cost` counts only
/// the `\usepackage` lines. Pins a match of the file name against the bodies of the macros a call hands
/// on to, which stood the load at `\begin{document}` (samples/paper.tex: "5 packages requested directly").
#[test]
fn a_load_the_kernel_hook_makes_is_not_the_documents() {
    if !installed() {
        return;
    }
    let cfg = Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() };
    let document = "\\documentclass{article}\n\\usepackage{graphicx}\n\\begin{document}\nx\n\\end{document}\n";
    let analysis = Machine::analyze(document, None, &cfg);
    let main = analysis.main_file;
    let own: Vec<_> = analysis.facts.loads.iter().filter(|l| l.span.file == main).map(|l| l.name.as_str()).collect();
    assert!(!own.contains(&"epstopdf-base"), "{own:?}");
    assert!(own.contains(&"graphicx"), "{own:?}");
}

/// A package or class file loads with `…WithOptions` too, and its successor is written in there.
#[test]
fn a_load_with_options_is_renamed_too() {
    if !crate::support::installed_file_has("wrapfig2.sty", "") {
        return;
    }
    let found = found("with-options", "\\RequirePackageWithOptions{wrapfig}\n", &[]);
    assert_eq!(found.iter().map(|f| f.1.clone()).collect::<Vec<_>>(), [["wrapfig2"]], "{found:?}");
}
