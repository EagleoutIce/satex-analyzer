//! `profiles.*` in `satex.yaml`: input-kind defaults (`Profile` in `crates/tex/src/project/config.rs`) and `--profile`
//! overriding them.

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

fn unused_private(source: &str) -> Vec<String> {
    unused_private_in(source, "demo.sty")
}

fn unused_private_in(source: &str, file: &str) -> Vec<String> {
    let analysis = analyze_as(Profile::Package, source, file);
    let unused = |r: &&satex::queries::query::Record| r["code"] == "unused-definition" && r["origin"] == "document";
    let mut names: Vec<String> =
        satex::linter::lint(&analysis).iter().filter(unused).filter_map(|r| Some(r["name"].as_str()?.into())).collect();
    names.sort();
    names
}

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

fn call_errors(source: &str) -> Vec<String> {
    static CALLS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let call = CALLS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = crate::support::tmp_root().join(format!("satex-calls-{}-{call}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("calls.sty");
    std::fs::write(&file, source).unwrap();
    let findings = satex::linter::lint(&analyze_as(Profile::Package, source, file.to_str().unwrap()));
    std::fs::remove_dir_all(&dir).unwrap();
    let named = |r: &satex::queries::query::Record| {
        let message = r["message"].as_str().unwrap_or_default();
        message.split('`').nth(1).unwrap_or_default().to_string()
    };
    findings.iter().filter(|r| r["code"] == "package-call-error").map(named).collect()
}

#[test]
fn a_command_that_works_in_one_place_is_not_reported() {
    let source = "\\newcommand\\inmath{\\alpha^2}\n\\newcommand\\cells{a & b \\\\ \\hline}\n\\newcommand\\skiprow{\\noalign{\\vskip 1pt}}\n\
                  \\newcommand\\width{\\dimexpr 1pt+\\parindent\\relax}\n\\newcommand\\three{\\numexpr 1+2\\relax}\n\
                  \\newcommand\\lifted{\\raise 1pt\\hbox{x}}\n\\newcommand\\wide{\\omit x}\n\
                  \\newcommand\\never{\\hskip 1pt\\moveleft 2pt\\hbox{x}}\n\\newcommand\\broken{\\undefinedthing & $}\n\
                  \\newcommand\\unset[1]{\\gdef{\\foo}{#1}}\n";
    assert_eq!(call_errors(source), ["\\never", "\\broken", "\\unset"]);
}

/// `\DefineLook` refuses an empty name itself.
#[test]
fn an_error_the_command_means_is_not_reported() {
    let source = "\\newcommand\\DefineLook[1]{\\ifx\\relax#1\\relax\\PackageError{looks}{A look must have a name}{}\\else\\@namedef{look@#1}{}\\fi}\n\
                  \\newcommand\\Old{\\PackageError{looks}{Gone}{}}\n\\newcommand\\Often[1]{\\ifnum#1>3 \\undefinedoften\\fi}\n";
    assert_eq!(call_errors(source), ["\\Often"]);
}

/// `\Tail` and `\Foot` are for the inside of `\Bird`. A name that only the failing commands use is missing.
#[test]
fn a_command_that_needs_what_another_sets_is_not_reported() {
    let source = "\\newcommand\\Tail{[\\bird@name-tail]}\n\\newcommand\\Foot{[\\bird@name-foot]}\n\
                  \\newcommand\\Bird[2]{\\begingroup\\def\\bird@name{#1}#2\\endgroup}\n\
                  \\newcommand\\Left{\\bird@sied l}\n\\newcommand\\Right{\\bird@sied r}\n";
    assert_eq!(call_errors(source), ["\\Left", "\\Right"]);
}

#[test]
fn an_item_works_in_its_list() {
    let source = "\\newcommand\\entry{\\item[x]}\n\\newcommand\\broken{\\item[\\undefinedthing]}\n";
    assert_eq!(call_errors(source), ["\\broken"]);
}

/// Only its own package calls an internal macro, with the state it needs. What no other code names is missing anyhow.
#[test]
fn an_internal_macro_is_reported_only_for_a_name_nothing_sets() {
    let source = "\\def\\my@cell{\\my@x\\my@y}\n\\newcommand\\MyCell[2]{\\def\\my@x{(#1}\\def\\my@y{,#2)}\\my@cell}\n\
                  \\def\\my@digit#1{\\ifcase#1a\\else\\my@fail\\fi}\n\\def\\my@typo{\\my@forrmat{x}}\n\\def\\my@format#1{#1}\n";
    assert_eq!(call_errors(source), ["\\my@digit", "\\my@typo"]);
}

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

/// An option that is off by default, and a name in a regex. A comment is no use, and neither is a longer name.
#[test]
fn a_private_macro_named_in_code_the_run_passed_by_is_used() {
    let source = "\\newif\\ifmy@nb\n\\ExplSyntaxOn\n\\cs_new_protected:Npn \\__my_begin:n #1 { [#1] }\n\
                  \\legacy_if:nT { my@nb } { \\NewDocumentCommand \\Cell { m } { \\__my_begin:n {#1} } }\n\
                  \\tl_const:Nn \\c__my_yield_tl { x } % \\c__my_yield_tl\n\\tl_const:Nn \\c__my_yields_tl { x }\n\
                  \\cs_new_protected:Npn \\MyPlain #1\n{ \\tl_set:Nn \\l_tmpa_tl {#1}\n\
                  \\regex_replace_all:nnN { a } { \\u{c__my_yields_tl} } \\l_tmpa_tl }\n\\ExplSyntaxOff\n";
    let dir = crate::support::tmp_root().join("satex-passed-by");
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("demo.sty");
    std::fs::write(&file, source).unwrap();
    let unused = unused_private_in(source, file.to_str().unwrap());
    std::fs::remove_dir_all(&dir).unwrap();
    assert_eq!(unused, ["\\c__my_yield_tl"]);
}

#[test]
fn comments_choose_no_profile_and_a_lvt_is_a_test() {
    let wrapper = "% inputs a file with its own class line\n\\def\\flag{}\n\\input{sub}\n";
    assert_eq!(Profile::detect(Some(Path::new("main.tex")), wrapper), Profile::Plain);
    let noted = "% \\documentclass{article} is in sub.tex\n\\def\\flag{}\n\\input{sub}\n";
    assert_eq!(Profile::detect(Some(Path::new("main.tex")), noted), Profile::Plain);
    assert_eq!(Profile::detect(Some(Path::new("main.tex")), "50\\% \\documentclass{article}\n"), Profile::Document);
    assert_eq!(Profile::detect(Some(Path::new("t.lvt")), DOCUMENT), Profile::Test);
}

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

/// What a file is decides how its lines are linted, not which file the run started from. A document's `% TODO` is
/// reported, the same note in a package it loads is not: the package profile turns `comment-marker` off.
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

#[test]
fn a_plain_display_before_bye_is_closed() {
    let analysis = analyze_as(Profile::Plain, "$$ x $$\n\\bye\n", "display.tex");
    assert!(analysis.facts.job_ended);
    let findings = satex::linter::lint(&analysis);
    let codes: Vec<&str> = findings.iter().filter_map(|r| r["code"].as_str()).collect();
    assert!(!codes.iter().any(|c| matches!(*c, "math-still-open" | "math-shift-dollars")), "{codes:?}");
}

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
    let codes: Vec<&str> = a.facts.diagnostics.iter().map(|d| d.code.as_str()).collect();
    assert!(!codes.contains(&"format-incomplete") && !crate::support::undefined(&a, "TeX"), "{codes:?}");
    let format = a.format.as_ref().map(|f| f.source.clone()).unwrap_or_default();
    assert!(!std::path::Path::new(&format).starts_with(&dir), "{format}");
}
