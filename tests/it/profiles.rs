//! `profiles.*` in `satex.yaml`: input-kind defaults (`Profile` in
//! `crates/tex/src/project/config.rs`) and `--profile` overriding them. `configure` in
//! `src/main.rs` calls `Config::apply_profile`, which is tested here directly.

use std::path::Path;

use satex::analysis::machine::Machine;
use satex::project::config::{Config, Load, Profile};

const PACKAGE: &str = "\
\\NeedsTeXFormat{LaTeX2e}
\\ProvidesPackage{demo}[2024/01/01 demo]
\\newcommand\\demoPublicCmd{public}
\\newcommand\\demo@privateCmd{private}
\\endinput
";

const DOCUMENT: &str = "\
\\documentclass{article}
\\begin{document}
hello
\\end{document}
";

const PLAIN: &str = "\
\\catcode`\\@=11
\\def\\greet{hello}
\\greet
\\bye
";

#[test]
fn a_sty_extension_detects_the_package_profile() {
    assert_eq!(Profile::detect(Some(Path::new("demo.sty")), PACKAGE), Profile::Package);
}

#[test]
fn a_cls_extension_detects_the_class_profile() {
    assert_eq!(Profile::detect(Some(Path::new("demo.cls")), "\\ProvidesClass{demo}\n"), Profile::Class);
}

#[test]
fn a_dtx_is_read_by_its_provides_line() {
    assert_eq!(Profile::detect(Some(Path::new("demo.dtx")), "\\ProvidesClass{demo}\n"), Profile::Class);
    assert_eq!(Profile::detect(Some(Path::new("demo.dtx")), "\\ProvidesPackage{demo}\n"), Profile::Package);
}

#[test]
fn a_tex_extension_is_sniffed_from_what_it_starts_with() {
    assert_eq!(Profile::detect(Some(Path::new("demo.tex")), DOCUMENT), Profile::Document);
    assert_eq!(Profile::detect(Some(Path::new("demo.tex")), PACKAGE), Profile::Package);
    assert_eq!(Profile::detect(Some(Path::new("demo.tex")), PLAIN), Profile::Plain);
    assert_eq!(Profile::detect(None, PLAIN), Profile::Plain);
    // the body of a `filecontents` above `\\documentclass` is another file. Pins: such a document was linted as a package
    let carried =
        format!("\\begin{{filecontents*}}[overwrite]{{demo.sty}}\n{PACKAGE}\\end{{filecontents*}}\n{DOCUMENT}");
    assert_eq!(Profile::detect(Some(Path::new("demo.tex")), &carried), Profile::Document);
}

#[test]
fn the_package_profile_turns_off_document_only_lints_and_at_letter() {
    let mut cfg = Config::default();
    cfg.apply_profile(Profile::Package).unwrap();
    assert_eq!(cfg.profile, Some(Profile::Package));
    assert!(cfg.at_letter);
    assert!(!cfg.lints.unused_definition.report_public);
    assert!(cfg.lint_off.iter().any(|c| c == "unused-label"));
    assert!(cfg.lint_off.iter().any(|c| c == "build-engine-mismatch"));
    // A rule that matters for package code is not turned off.
    assert!(!cfg.lint_off.iter().any(|c| c == "expl3-signature-mismatch"));
    assert!(!cfg.lint_off.iter().any(|c| c == "unguarded-recursion"));
}

#[test]
fn the_document_profile_changes_nothing() {
    let mut cfg = Config::default();
    cfg.apply_profile(Profile::Document).unwrap();
    assert_eq!(cfg.profile, Some(Profile::Document));
    assert!(!cfg.at_letter);
    assert!(cfg.lints.unused_definition.report_public);
    assert_eq!(cfg.lint_off, Config::default().lint_off);
}

#[test]
fn explicit_config_still_wins_over_the_profile() {
    // `configure` applies the profile before `--config`/`--set`, so `--set` wins.
    let mut cfg = Config::default();
    cfg.apply_profile(Profile::Package).unwrap();
    cfg.set("at_letter", "false").unwrap();
    assert!(!cfg.at_letter);
}

fn analyze_as(profile: Profile, source: &str, name: &str) -> satex::analysis::machine::Analysis {
    let mut cfg = Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() };
    cfg.apply_profile(profile).unwrap();
    Machine::analyze(source, Some(Path::new(name)), &cfg)
}

#[test]
fn a_package_s_unused_definition_is_reported_only_when_private() {
    let analysis = analyze_as(Profile::Package, PACKAGE, "demo.sty");
    let findings = satex::linter::lint(&analysis);
    let names: Vec<String> = findings
        .iter()
        .filter(|r| r["code"] == "unused-definition" && r["origin"] == "document")
        .map(|r| r["name"].to_string())
        .collect();
    assert!(names.iter().any(|m| m.contains("demo@privateCmd")), "{names:?}");
    assert!(!names.iter().any(|m| m.contains("demoPublicCmd")), "{names:?}");
}

/// The private names of `source`, read as the package `demo.sty`, that `unused-definition` reports.
fn unused_private(source: &str) -> Vec<String> {
    let analysis = analyze_as(Profile::Package, source, "demo.sty");
    let unused = |r: &&satex::queries::query::Record| r["code"] == "unused-definition" && r["origin"] == "document";
    let mut names: Vec<String> =
        satex::linter::lint(&analysis).iter().filter(unused).filter_map(|r| Some(r["name"].as_str()?.into())).collect();
    names.sort();
    names
}

/// No run expands a package's texts, so a private name a public command's text holds counts
/// as used, also one defined after that text (hyperref's `\MakeLinkTarget` names
/// `\__hyp_target_manual:nn` nine lines early), or through another private name. So does one
/// a public name copies (`\let`, `\cs_new_eq:NN`). One nothing names is still reported.
#[test]
fn a_package_s_private_name_its_public_command_names_is_used() {
    let names = unused_private(
        "\\ProvidesPackage{demo}[2024/01/01 demo]
\\newcommand\\demoPublicCmd{\\demo@helper}
\\newcommand\\demo@helper{\\demo@inner}
\\newcommand\\demo@inner{x}
\\newcommand\\demo@orphan{\\demo@orphaned}
\\newcommand\\demo@orphaned{y}
\\newcommand\\demo@copied{z}
\\let\\demoPublicCopy\\demo@copied
\\endinput
",
    );
    assert_eq!(names, ["\\demo@orphan", "\\demo@orphaned"]);
}

/// A name built from a parameter uses every name of its shape: `\csname demo@get@#1\endcsname`
/// and expl3's `\use:c { __demo_get_#1:n }` (hyperref's `\hyperget`). Other shapes are reported.
#[test]
fn a_name_built_from_a_parameter_uses_every_name_of_its_shape() {
    let names = unused_private(
        "\\ProvidesPackage{demo}[2024/01/01 demo]
\\newcommand\\demoGet[1]{\\csname demo@get@#1\\endcsname}
\\newcommand\\demo@get@a{a}
\\newcommand\\demo@put@a{a}
\\ExplSyntaxOn
\\cs_new:Npn \\demoget #1 { \\use:c { __demo_get_#1:n } {} }
\\cs_new:Npn \\__demo_get_anchor:n #1 { a }
\\cs_new:Npn \\__demo_put_anchor:n #1 { a }
\\ExplSyntaxOff
\\endinput
",
    );
    assert_eq!(names, ["\\__demo_put_anchor:n", "\\demo@put@a"]);
}

/// Document-only lints are off for libraries: they program in primitives, require packages
/// their users call, define colors for users, list control symbols (`\do\.`), and repeat code
/// a macro would expand differently. hyperref.sty alone gave 31 `primitive-tex-command`,
/// 8 `unused-package` and 89 `clones`.
#[test]
fn the_library_profiles_turn_off_what_reads_a_library_as_a_document() {
    for profile in [Profile::Package, Profile::Class, Profile::Literate] {
        let mut cfg = Config::default();
        assert!(cfg.lints.clones.enabled);
        cfg.apply_profile(profile).unwrap();
        let document_only =
            ["primitive-tex-command", "unused-package", "redundant-package-load", "unused-color", "unintended-escape"];
        for code in document_only {
            assert!(cfg.lint_off.iter().any(|c| c == code), "{code} under {profile:?}");
        }
        assert!(!cfg.lints.clones.enabled, "{profile:?}");
        // What a library can get wrong stays on.
        for code in ["unused-definition", "dead-definition", "duplicate-package", "group-local-definition"] {
            assert!(!cfg.lint_off.iter().any(|c| c == code), "{code} under {profile:?}");
        }
    }
}

#[test]
fn a_document_s_unused_definition_is_reported_regardless() {
    let source = "\\documentclass{article}\n\\newcommand\\unused{x}\n\\begin{document}\\end{document}\n";
    let analysis = analyze_as(Profile::Document, source, "demo.tex");
    let findings = satex::linter::lint(&analysis);
    assert!(findings.iter().any(|r| r["code"] == "unused-definition" && r["origin"] == "document"), "{findings:?}");
    // What LaTeX writes to the `.aux` (`\@abspage@last`) is not the author's to delete.
    let aux = |r: &satex::queries::query::Record| {
        r["code"] == "unused-definition" && r["file"].as_str().is_some_and(|f| f.ends_with(".aux"))
    };
    assert!(!findings.iter().any(aux), "{findings:?}");
}

/// A project's satex.yaml may not set user-only keys (`plugins.packages` reaches the network).
/// Repeating the effective value is silent, changing it is warned.
#[test]
fn a_project_repeating_a_user_setting_is_not_warned() {
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("user-keys"));
    std::fs::write(dir.join("main.tex"), "\\relax\n").unwrap();
    let warned = |yaml: &str| {
        std::fs::write(dir.join("satex.yaml"), yaml).unwrap();
        let out = crate::support::satex()
            .args(["lint", "-f", "main.tex", "--set", "kernel=plain"])
            .current_dir(&dir)
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stderr).contains("plugins.packages ignored")
    };
    assert!(!warned("plugins:\n  packages: false\n"));
    assert!(warned("plugins:\n  packages: true\n"));
}

/// Intuition: each package command is called once on unknown arguments, so an error certain for
/// every argument is reported at its definition. `\count0=#1` raises nothing: the text may be a
/// number. Pins: package commands were checked only where the package called them.
#[test]
fn a_package_command_failing_on_every_call_is_reported() {
    let source = "\\def\\good#1{#1}\n\\def\\bad#1{\\undefinedthing #1}\n\\def\\num#1{\\count0=#1\\relax}\n";
    let analysis = analyze_as(Profile::Package, source, "calls.sty");
    let findings = satex::linter::lint(&analysis);
    let found: Vec<String> =
        findings.iter().filter(|r| r["code"] == "package-call-error").map(|r| r["message"].to_string()).collect();
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].contains("\\\\bad") && found[0].contains("Undefined control sequence"), "{found:?}");
}

/// Intuition: a document never calls `\\endboxy` alone. latex.ltx's `\\end` runs it after `\\boxy`, in the group that opened,
/// so only an error it raises there as well is its own. Pins: every environment that closes a group or a list
/// was reported with "Extra \\endgroup".
#[test]
fn the_end_of_an_environment_is_called_after_its_beginning() {
    let source = "\\newenvironment{boxy}{\\begingroup\\itshape}{\\par\\endgroup}\n\
                  \\newenvironment{steps}[1]{\\begin{itemize}}{\\end{itemize}}\n\
                  \\newenvironment{broken}{\\begingroup}{\\undefinedthing\\endgroup}\n";
    let analysis = analyze_as(Profile::Package, source, "halves.sty");
    let findings = satex::linter::lint(&analysis);
    let found: Vec<String> =
        findings.iter().filter(|r| r["code"] == "package-call-error").map(|r| r["message"].to_string()).collect();
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].contains("\\\\endbroken") && found[0].contains("Undefined control sequence"), "{found:?}");
}

/// Intuition: the package check runs each command in one probe machine, each call with steps from
/// zero. A call recorded for a kept effect (`\inner`'s second run, long enough to keep) that the probe
/// left open at a prompt must not count its steps against the next call's: the count went down in
/// between. Pins: a panic (step underflow) in `satex lint` on l3doc.dtx.
#[test]
fn a_call_left_open_by_one_probe_ends_in_the_next() {
    let source = "\\def\\inner#1{\\count1=0 \\loop\\advance\\count1 1 \\ifnum\\count1<300 \\repeat\n\
                  \\advance\\count2 1 \\ifnum\\count2>1 \\read16 to\\x\\fi #1}\n\
                  \\def\\outer#1{\\inner{a}\\inner{a}#1}\n\\def\\other#1{\\inner{a}#1}\n\
                  \\def\\bad#1{\\undefinedthing #1}\n";
    let analysis = analyze_as(Profile::Package, source, "open.sty");
    let findings = satex::linter::lint(&analysis);
    assert!(findings.iter().any(|r| r["code"] == "package-call-error"), "{findings:?}");
}

/// Intuition: the package check calls every command a package defines on unknown arguments. One whose argument
/// has no unknown spelling (delimited by `\relax`) is not called, so its certain error goes unseen: it must not
/// pass as a command that raised nothing, and the gap rule names it. A command it called stays out of that list.
/// Bug pinned: such commands were skipped without a word.
#[test]
fn a_package_command_the_check_cannot_call_is_said_unchecked() {
    let source = "\\def\\good#1{#1}\n\\def\\upto#1\\relax{\\undefinedthing #1}\n";
    let analysis = analyze_as(Profile::Package, source, "upto.sty");
    let findings = satex::linter::lint(&analysis);
    let said: Vec<String> = (findings.iter())
        .filter(|r| r["code"] == "unread-document")
        .filter_map(|r| r["message"].as_str().map(str::to_string))
        .filter(|m| m.contains("package-call-error"))
        .collect();
    assert!(said.iter().any(|m| m.contains("\\upto")), "{findings:?}");
    assert!(!said.iter().any(|m| m.contains("\\good")), "{said:?}");
}

/// Intuition: a comment is no code. A main file whose only class line sits in a comment is not a
/// LaTeX document by that comment, and an l3build test is known by its extension. Pins: a note
/// naming the class command in a wrapper made the profile `document` and hid the wrapper bug below.
#[test]
fn comments_choose_no_profile_and_a_lvt_is_a_test() {
    let wrapper = "% inputs a file with its own class line\n\\def\\flag{}\n\\input{sub}\n";
    assert_eq!(Profile::detect(Some(Path::new("main.tex")), wrapper), Profile::Plain);
    let noted = "% \\documentclass{article} is in sub.tex\n\\def\\flag{}\n\\input{sub}\n";
    assert_eq!(Profile::detect(Some(Path::new("main.tex")), noted), Profile::Plain);
    assert_eq!(Profile::detect(Some(Path::new("main.tex")), "50\\% \\documentclass{article}\n"), Profile::Document);
    assert_eq!(Profile::detect(Some(Path::new("t.lvt")), DOCUMENT), Profile::Test);
}

/// Intuition: an l3build test sets sentinels, programs in primitives and is built by l3build, so the
/// rules that read it as a hand-built document are off; what a test can get wrong stays on.
#[test]
fn the_test_profile_turns_off_what_reads_a_test_as_a_document() {
    let mut cfg = Config::default();
    cfg.apply_profile(Profile::Test).unwrap();
    for code in ["preamble-cost", "primitive-tex-command", "dead-definition"] {
        assert!(cfg.lint_off.iter().any(|c| c == code), "{code}");
    }
    assert!(!cfg.lints.clones.enabled);
    for code in ["raised-error", "undefined-control-sequence", "unused-definition"] {
        assert!(!cfg.lint_off.iter().any(|c| c == code), "{code}");
    }
}

/// Intuition: what a file is decides how its lines are linted, not which file the run started from.
/// A document's `% TODO` is reported, the same note in a package it loads is not: the package
/// profile turns `comment-marker` off. Pins: a document run linted the package's lines by the
/// document rules (9 TODO notes in a loaded .sty that `satex lint -f the.sty` leaves alone).
#[test]
fn a_package_a_document_loads_is_linted_by_the_package_rules() {
    if !crate::support::installed() {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("profiles-per-file"));
    std::fs::write(dir.join("localpkg.sty"), "\\ProvidesPackage{localpkg}\n% TODO: in the package\n\\def\\pkgcmd{x}\n")
        .unwrap();
    let main = "\\documentclass{article}\n\\usepackage{localpkg}\n% TODO: in the document\n\\begin{document}\n\\pkgcmd\n\\end{document}\n";
    std::fs::write(dir.join("main.tex"), main).unwrap();
    let out = crate::support::satex()
        .args(["lint", "--format", "json", "-f", "main.tex"])
        .current_dir(&dir)
        .output()
        .unwrap();
    let rows: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let markers: Vec<String> = (rows.as_array().into_iter().flatten())
        .filter(|r| r["code"] == "comment-marker")
        .map(|r| r["path"].as_str().unwrap_or_default().to_string())
        .collect();
    assert!(markers.iter().any(|p| p.ends_with("main.tex")), "{rows}");
    assert!(!markers.iter().any(|p| p.ends_with("localpkg.sty")), "{markers:?}");
}

/// Intuition: a main file that sets a flag and `\input`s a whole document is a LaTeX run, whatever its
/// own text looks like: pdflatex loads the class and packages the input names. Pins: the file was
/// taken for plain TeX, whose profile stopped class and package loading, and the run reported
/// "Unknown option `T1' for package `fontenc'" and "\normalsize is not defined" (67 errors on a
/// real wrapper) where pdflatex reports none.
#[test]
fn a_wrapper_that_inputs_a_document_loads_its_class_and_packages() {
    if !crate::support::installed() {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("profiles-wrapper"));
    std::fs::write(dir.join("main.tex"), "\\def\\WrapFlag{}\n\\input{sub}\n").unwrap();
    let sub = "\\documentclass{article}\n\\usepackage[T1]{fontenc}\n\
               \\ifdefined\\WrapFlag\\newcommand\\flagtext{set}\\else\\newcommand\\flagtext{unset}\\fi\n\
               \\begin{document}\n\\flagtext\n\\end{document}\n";
    std::fs::write(dir.join("sub.tex"), sub).unwrap();
    let out = crate::support::satex()
        .args(["lint", "--format", "json", "-f", "main.tex"])
        .current_dir(&dir)
        .output()
        .unwrap();
    let rows: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let raised: Vec<&serde_json::Value> =
        (rows.as_array().into_iter().flatten()).filter(|r| r["code"] == "raised-error").collect();
    assert!(raised.is_empty(), "{raised:?}");
}

/// A plain display ended by `\bye` closes its formula: `pdftex` sets the page with no error. The lint took
/// the formula's last character, which is math, for math left open at the text's end, and gave plain TeX
/// LaTeX's `\[ … \]` advice for `$$`.
#[test]
fn a_plain_display_before_bye_is_closed() {
    let analysis = analyze_as(Profile::Plain, "$$ x $$\n\\bye\n", "display.tex");
    assert!(analysis.facts.job_ended);
    let findings = satex::linter::lint(&analysis);
    let codes: Vec<&str> = findings.iter().filter_map(|r| r["code"].as_str()).collect();
    assert!(!codes.iter().any(|c| matches!(*c, "math-still-open" | "math-shift-dollars")), "{codes:?}");
}

/// A format is dumped from the installation's `plain.tex`, so a document of that name beside the one
/// analyzed is no kernel. Taken as one, its few lines were "the format": every plain macro was undefined,
/// the paragraph came out unknown, and the run said `format-incomplete`.
#[test]
fn a_sibling_document_named_like_the_kernel_is_no_kernel() {
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("satex-sibling-plain"));
    std::fs::write(dir.join("plain.tex"), "\\def\\hello{Hello}\n\\hello\n\\bye\n").unwrap();
    let path = dir.join("doc.tex");
    let source = "Text \\TeX\n\\bye\n";
    std::fs::write(&path, source).unwrap();
    let cfg =
        satex::project::config::Config { kernel: Some(satex::plugins::Kernel::Plain), ..crate::support::config() };
    let a = satex::analysis::machine::Machine::analyze(source, Some(&path), &cfg);
    let codes: Vec<&str> = a.facts.diagnostics.iter().map(|d| d.code).collect();
    assert!(!codes.contains(&"format-incomplete") && !crate::support::undefined(&a, "TeX"), "{codes:?}");
    let format = a.format.as_ref().map(|f| f.source.clone()).unwrap_or_default();
    assert!(!std::path::Path::new(&format).starts_with(&dir), "{format}");
}
