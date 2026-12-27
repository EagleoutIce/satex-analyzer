//! The `build-*` lints: a `latexmkrc` or `% arara:` directive held against
//! what the run observed the document to need.

use std::path::PathBuf;

use serde_json::Value as Json;

use crate::support::installed;
use satex::analysis::machine::Machine;

fn scratch(name: &str) -> PathBuf {
    let directory = crate::support::tmp_root().join(format!("satex-build-lints-{}", std::process::id())).join(name);
    let _ = std::fs::remove_dir_all(&directory);
    std::fs::create_dir_all(&directory).expect("a scratch directory");
    directory
}

/// `code@file:line` for every `build-*` finding on `document` with `rc` as
/// its latexmkrc (none when `rc` is empty).
fn findings(name: &str, rc: &str, document: &str) -> Vec<String> {
    records(name, rc, document)
        .iter()
        .map(|record| {
            let field = |key: &str| record[key].as_str().map_or_else(|| record[key].to_string(), str::to_string);
            format!("{}@{}:{}", field("code"), field("file"), field("line"))
        })
        .collect()
}

/// The `build-*` findings themselves.
fn records(name: &str, rc: &str, document: &str) -> Vec<serde_json::Map<String, Json>> {
    let directory = scratch(name);
    if !rc.is_empty() {
        std::fs::write(directory.join("latexmkrc"), rc).unwrap();
    }
    let main = directory.join("main.tex");
    std::fs::write(&main, document).unwrap();
    let mut cfg = crate::support::discover(&directory);
    // three exact runs show a build that takes turns; the default widens before the third
    (cfg.limits.build_runs, cfg.limits.build_widen_after) = (4, 2);
    let analysis = Machine::analyze(document, Some(&main), &cfg);
    let mut out = satex::linter::lint(&analysis);
    out.retain(|record| record["code"].as_str().is_some_and(|code| code.starts_with("build-")));
    let _ = std::fs::remove_dir_all(&directory);
    out
}

fn has(found: &[String], wanted: &str) -> bool {
    found.iter().any(|f| f == wanted)
}

const PLAIN_DOCUMENT: &str = "\\documentclass{article}\n\\begin{document}\nText.\n\\end{document}\n";

const SHELL_DOCUMENT: &str =
    "\\documentclass{article}\n\\begin{document}\n\\immediate\\write18{echo hi}\n\\end{document}\n";

#[test]
fn a_document_that_calls_the_shell_needs_shell_escape_in_the_build() {
    if !installed() {
        return;
    }
    let rc = "$pdf_mode = 1;\n$pdflatex = 'pdflatex %O %S';\n";
    let found = findings("shell-missing", rc, SHELL_DOCUMENT);
    assert!(has(&found, "build-shell-escape-missing@latexmkrc:2"), "{found:?}");
    let rc = "$pdf_mode = 1;\n$pdflatex = 'pdflatex -shell-escape %O %S';\n";
    let found = findings("shell-given", rc, SHELL_DOCUMENT);
    assert!(!found.iter().any(|f| f.starts_with("build-shell-escape")), "{found:?}");
}

#[test]
fn shell_escape_the_document_never_uses_is_criticised() {
    if !installed() {
        return;
    }
    let rc = "$pdf_mode = 1;\n$pdflatex = 'pdflatex -shell-escape %O %S';\n";
    let found = findings("shell-unneeded", rc, PLAIN_DOCUMENT);
    assert!(has(&found, "build-shell-escape-unneeded@latexmkrc:2"), "{found:?}");
    let rc = "set_tex_cmds('--shell-escape %O %S');\n";
    let found = findings("shell-unneeded-all", rc, PLAIN_DOCUMENT);
    assert!(has(&found, "build-shell-escape-unneeded@latexmkrc:1"), "{found:?}");
}

/// The advice is the least that builds the document: the programs it runs, by name. Every program is allowed only where
/// a command needs the shell itself. Bug pinned: the advice was `-shell-escape` for every document.
#[test]
fn the_advice_allows_the_programs_the_document_runs_and_no_others() {
    if !installed() {
        return;
    }
    let runs = |command: &str| SHELL_DOCUMENT.replace("echo hi", command);
    let rc = "$pdf_mode = 1;\n$pdflatex = 'pdflatex %O %S';\n";
    let advice = |name: &str, command: &str| {
        let found = records(name, rc, &runs(command));
        let found = found.iter().find(|r| r["code"] == "build-shell-escape-missing");
        found.and_then(|r| r["fix"].as_str().map(str::to_string)).unwrap_or_default()
    };
    let one = advice("least-one", "echo hi");
    assert!(one.contains("$ENV{'shell_escape_commands'} = 'echo';"), "{one}");
    let shell = advice("least-shell", "echo hi | cat > x");
    assert!(shell.contains("only `-shell-escape`") && shell.contains("any program"), "{shell}");
    // what TeX Live allows needs no advice, and what the build names is allowed
    assert_eq!(advice("least-allowed", "repstopdf a.eps"), "");
    let named = format!("$ENV{{'shell_escape_commands'}} = 'echo';\n{rc}");
    let found = findings("least-named", &named, SHELL_DOCUMENT);
    assert!(!found.iter().any(|f| f.starts_with("build-shell-escape")), "{found:?}");
    // `-shell-escape` for a program every build allows buys nothing
    let full = "$pdf_mode = 1;\n$pdflatex = 'pdflatex -shell-escape %O %S';\n";
    let found = findings("least-full", full, &runs("repstopdf a.eps"));
    assert!(has(&found, "build-shell-escape-unneeded@latexmkrc:2"), "{found:?}");
}

#[test]
fn arara_directives_are_held_against_the_shell_escape_too() {
    if !installed() {
        return;
    }
    let document = format!("% arara: pdflatex\n{SHELL_DOCUMENT}");
    let found = findings("arara-missing", "", &document);
    assert!(has(&found, "build-shell-escape-missing@main.tex:1"), "{found:?}");
    let document = format!("% arara: pdflatex: {{ shell: yes }}\n{PLAIN_DOCUMENT}");
    let found = findings("arara-unneeded", "", &document);
    assert!(has(&found, "build-shell-escape-unneeded@main.tex:1"), "{found:?}");
}

#[test]
fn the_engine_the_build_selects_has_to_be_the_one_the_document_needs() {
    if !installed() {
        return;
    }
    let rc = "$pdf_mode = 1;\n";
    let document = format!("% !TeX program = lualatex\n{PLAIN_DOCUMENT}");
    let found = findings("engine-magic", rc, &document);
    assert!(has(&found, "build-engine-mismatch@latexmkrc:1"), "{found:?}");
    let document = "\\documentclass{article}\n\\begin{document}\n\\directlua{tex.print('x')}\n\\end{document}\n";
    let found = findings("engine-primitive", rc, document);
    assert!(has(&found, "build-engine-mismatch@latexmkrc:1"), "{found:?}");
    let found = findings("engine-agrees", "$pdf_mode = 4;\n", document);
    assert!(!found.iter().any(|f| f.starts_with("build-engine-mismatch")), "{found:?}");
}

#[test]
fn pdfoutput_contradicting_pdf_mode_is_found() {
    if !installed() {
        return;
    }
    let document = "\\pdfoutput=0\n\\documentclass{article}\n\\begin{document}\nText.\n\\end{document}\n";
    let found = findings("pdfoutput-dvi", "$pdf_mode = 1;\n", document);
    assert!(has(&found, "build-engine-mismatch@latexmkrc:1"), "{found:?}");
    let document = "\\pdfoutput=1\n\\documentclass{article}\n\\begin{document}\nText.\n\\end{document}\n";
    let found = findings("pdfoutput-pdf", "$pdf_mode = 1;\n", document);
    assert!(!found.iter().any(|f| f.starts_with("build-engine-mismatch")), "{found:?}");
}

const BIBLIOGRAPHY: &str = "\\documentclass{article}\n\\begin{document}\n\\cite{k}\n\\bibliographystyle{plain}\n\\bibliography{refs}\n\\end{document}\n";

#[test]
fn a_bibliography_needs_bibtex_or_biber_to_run() {
    if !installed() {
        return;
    }
    let found = findings("bib-disabled", "$bibtex_use = 0;\n", BIBLIOGRAPHY);
    assert!(has(&found, "build-bibliography-disabled@latexmkrc:1"), "{found:?}");
    let found = findings("bib-unneeded", "$bibtex_use = 2;\n", PLAIN_DOCUMENT);
    assert!(has(&found, "build-bibliography-unneeded@latexmkrc:1"), "{found:?}");
    let found = findings("bib-fine", "$bibtex_use = 2;\n", BIBLIOGRAPHY);
    assert!(!found.iter().any(|f| f.starts_with("build-bibliography")), "{found:?}");
}

const GLOSSARY: &str = "\\documentclass{article}\n\\usepackage{glossaries}\n\\makeglossaries\n\
\\newglossaryentry{x}{name=x,description=y}\n\\begin{document}\n\\gls{x}\n\\printglossaries\n\\end{document}\n";

#[test]
fn a_glossary_needs_a_custom_dependency_and_a_dependency_needs_a_use() {
    if !installed() {
        return;
    }
    let found = findings("glossary-missing", "$pdf_mode = 1;\n", GLOSSARY);
    assert!(has(&found, "build-missing-custom-dependency@latexmkrc:1"), "{found:?}");
    let rc = "add_cus_dep('glo', 'gls', 0, 'makeglossaries');\n";
    let found = findings("glossary-given", rc, GLOSSARY);
    assert!(!found.iter().any(|f| f.contains("custom-dependency")), "{found:?}");
    let found = findings("dependency-unused", rc, PLAIN_DOCUMENT);
    assert!(has(&found, "build-unused-custom-dependency@latexmkrc:1"), "{found:?}");
}

#[test]
fn engine_commands_need_their_placeholders_and_may_want_more_options() {
    if !installed() {
        return;
    }
    let found = findings("placeholders", "$pdf_mode = 1;\n$pdflatex = 'pdflatex';\n", PLAIN_DOCUMENT);
    assert!(has(&found, "build-command-placeholders@latexmkrc:2"), "{found:?}");
    assert!(has(&found, "build-engine-options@latexmkrc:2"), "{found:?}");
    let rc = "$pdf_mode = 1;\n$pdflatex = 'pdflatex -file-line-error -synctex=1 %O %S';\n";
    let found = findings("options-given", rc, PLAIN_DOCUMENT);
    assert!(found.is_empty(), "{found:?}");
}

/// A `\pageref` whose own value decides a page break moves its label each run: page 1 breaks the
/// page, page 2 does not. The build never settles, and its text depends on how many runs it took.
/// Bug pinned: satex joined the runs' pages into `⟨1 or 2⟩` without a word.
#[test]
fn a_reference_that_moves_its_own_label_never_settles() {
    if !installed() {
        return;
    }
    let cycle = "\\documentclass{article}\n\\usepackage{refcount}\n\\begin{document}\nOn page \\pageref{x}.\n\\ifnum\\getpagerefnumber{x}=1 \\newpage\\fi\n\\label{x}Here.\n\\end{document}\n";
    let found = findings("never-settles", "", cycle);
    assert!(has(&found, "build-never-settles@main.tex:4"), "{found:?}");
    // the same reference, settled on its second run
    let settles = "\\documentclass{article}\n\\begin{document}\nOn page \\pageref{x}.\n\\newpage\n\\label{x}Here.\n\\end{document}\n";
    let found = findings("settles", "", settles);
    assert!(!found.iter().any(|f| f.starts_with("build-never-settles")), "{found:?}");
}

/// `latexmkrc` is a Perl program that reads like settings. Settings and TeX's own programs, as the manuals of latexmk and
/// glossaries give them, are fine. Any other line that runs something is said once, with its number.
#[test]
fn a_latexmkrc_that_runs_code_is_reported() {
    if !installed() {
        return;
    }
    let runs = |i: usize, rc: &str| {
        let found = findings(&format!("rc-{i}"), rc, PLAIN_DOCUMENT);
        found
            .into_iter()
            .filter_map(|f| f.strip_prefix("build-runs-code@latexmkrc:").map(str::to_string))
            .collect::<Vec<_>>()
    };
    let code = [
        ("$pdf_mode = 1;\nsystem('touch x');\nsystem('touch y');\n", "2"),
        ("$pdf_mode = 1;\nmy $x = `touch x`;\n", "2"),
        ("$a = \"@{[ system 'touch x' ]}\";\n", "1"),
        ("eval 'system(\"touch x\")';\n", "1"),
        ("require './evil.pl';\n", "1"),
        ("$pdflatex = './pdflatex %O %S';\n", "1"),
        ("$pdflatex = 'pdflatex %O %S; touch x';\n", "1"),
        ("$success_cmd = 'touch x';\n", "1"),
        ("sub makeglossaries {\n  system(\"makeglossaries '$_[0]'; touch x\");\n}\n", "2"),
        ("$ENV{'PATH'} = './bin';\n", "1"),
        ("open(F, '>x');\n", "1"),
        ("$pdflatex = 'touch x';\n", "1"),
        ("my $n = $#ARGV; system('touch x');\n", "1"),
        ("$a = 'it\\'s #'; system('touch x');\n", "1"),
        ("&{'sys' . 'tem'}('touch x');\n", "1"),
        ("$a = 'a\n'; system('touch x'); '\n';\n", "1"),
    ];
    for (i, (rc, line)) in code.into_iter().enumerate() {
        assert_eq!(runs(i, rc), [line], "{rc}");
    }
    let settings = [
        "$pdf_mode = 4; # lualatex, not `pdflatex`\n$lualatex = 'lualatex -interaction=nonstopmode %O %S';\n",
        "set_tex_cmds('-synctex=1 %O %S');\n$clean_ext .= ' %R.ist %R.xdy';\npush @generated_exts, 'glo', 'gls';\n",
        "add_cus_dep('glo', 'gls', 0, 'makeglossaries');\nsub makeglossaries {\n  if ($silent) { system(\"makeglossaries -q '$_[0]'\"); }\n  else { system(\"makeglossaries '$_[0]'\"); };\n}\n",
        "add_cus_dep('glo', 'gls', 0, 'run');\nsub run {\n  my ($base, $path) = fileparse( $_[0] ); # -outdir\n  pushd $path;\n  my $r = system \"makeglossaries '$base'\";\n  popd;\n  return $r;\n}\n",
        "ensure_path('TEXINPUTS', './sty//');\n$ENV{'TEXINPUTS'} = './sty:' . $ENV{TEXINPUTS};\n@default_files = ('main.tex');\n1;\n",
        "my $dir = 'build'; $aux_dir = \"${dir}/aux\";\n$pdf_previewer = 'evince %O %S';\n$out_dir = 'build';\n$max_repeat = 5;\n",
    ];
    for (i, rc) in settings.into_iter().enumerate() {
        assert!(runs(100 + i, rc).is_empty(), "{rc}");
    }
}

/// arara reads its configuration beside the document and runs the rules it points to. A `texmf.cnf` there is read by no
/// program of TeX Live (`kpsewhich texmf.cnf`), so it is no finding.
#[test]
fn an_arara_configuration_with_rules_is_reported() {
    if !installed() {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("satex-arararc"));
    std::fs::create_dir_all(&dir).unwrap();
    let main = dir.join("main.tex");
    std::fs::write(&main, PLAIN_DOCUMENT).unwrap();
    let lint = || {
        let analysis = Machine::analyze(PLAIN_DOCUMENT, Some(&main), &crate::support::config());
        let found = satex::linter::lint(&analysis).into_iter().filter(|r| r["code"] == "build-runs-code");
        found.map(|r| (r["file"].to_string(), r["line"].as_u64())).collect::<Vec<_>>()
    };
    std::fs::write(dir.join("texmf.cnf"), "shell_escape = t\n").unwrap();
    std::fs::write(dir.join("arararc.yaml"), "!config\nverbose: true\n").unwrap();
    assert_eq!(lint(), []);
    std::fs::write(dir.join("arararc.yaml"), "!config\npaths:\n- '.'\n").unwrap();
    assert_eq!(lint(), [("\"arararc.yaml\"".to_string(), Some(2))]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Who opens a document of somebody else reads first what it reaches for. Two calls of one program are one program.
#[test]
fn the_report_begins_with_what_the_document_reaches() {
    let finding = |code: &str, name: &str| {
        let record = serde_json::json!({"code": code, "name": name, "category": "security", "severity": "warning",
            "file": "main.tex", "path": "main.tex", "line": 1, "col": 1, "message": "m"});
        record.as_object().unwrap().clone()
    };
    let text = |records: &[_]| satex::cli::render::lint(records, satex::cli::render::Links::default(), true);
    let shown = text(&[finding("shell-escape", "a"), finding("shell-escape", "a"), finding("foreign-read", "b")]);
    let first = shown.lines().next().unwrap_or_default();
    assert!(first.contains("this document asks to run 1 program and reads 1 file outside the project"), "{shown}");
    assert!(!text(&[finding("misleading-link", "a")]).contains("this document"));
}

/// The kinds of file a build takes orders from, each once: a finding where satex can judge that it does something.
/// Pins the note every project with a Makefile got, which nobody could act on.
#[test]
fn each_file_a_build_takes_orders_from_is_judged() {
    if !installed() {
        return;
    }
    let extern_ = |path: &str| format!("\\mmzNewExtern {{{path}}}{{1}}{{10.0pt}}{{5.0pt}}\n");
    let (good, bad) = (extern_("main.memo.dir/a.pdf"), extern_("../../a.pdf"));
    let cases: [(&str, &str, Option<&str>); 11] = [
        ("Makefile", "all:\n\ttouch x\n", None),
        ("build.lua", "module = 'x'\n", None),
        ("mine.xdy", "(markup-index)\n", None),
        ("main.xdy", "(markup-index)\n", None),
        ("Tectonic.toml", "[[output]]\nshell_escape = true\n", Some("every program")),
        ("Tectonic.toml", "[[output]]\nshell_escape = false\n", None),
        ("main.mmz", &bad, Some("not one memoize writes")),
        ("main.mmz", &good, None),
        ("satex.yaml", "compile: {trust: true}\n", None),
        ("satex.yaml", "compile: {trust: false}\nlint_off: [unused-label]\n", None),
        ("notes.lua", "os.execute('touch x')\n", None),
    ];
    for (i, (file, text, says)) in cases.into_iter().enumerate() {
        let directory = scratch(&format!("orders-{i}"));
        std::fs::write(directory.join(file), text).unwrap();
        let main = directory.join("main.tex");
        std::fs::write(&main, PLAIN_DOCUMENT).unwrap();
        let analysis = Machine::analyze(PLAIN_DOCUMENT, Some(&main), &crate::support::discover(&directory));
        let mut found = satex::linter::lint(&analysis);
        found.retain(|r| r["code"] == "build-runs-code");
        let _ = std::fs::remove_dir_all(&directory);
        let found: Vec<_> = found.iter().map(|r| r["message"].to_string()).collect();
        match says {
            None => assert!(found.is_empty(), "{file}: {found:?}"),
            Some(part) => assert!(found.len() == 1 && found[0].contains(part), "{file}: {found:?}"),
        }
    }
}

/// A document of somebody else must not hide what it does: whatever it or its `satex.yaml` switches off is counted on top
/// and marked in JSON and SARIF. What the user switches off is the user's word. Pins `% satex-disable-file` and
/// `lint_off` in the project that left no trace.
#[test]
fn a_document_cannot_hide_a_security_finding() {
    use satex::cli::format::Format;
    use satex::linter::{lint, lint_products};
    use satex::queries::query::Filter;
    if !installed() {
        return;
    }
    const ACT: &str = "\\immediate\\pdfobj{<</S/Launch/F(a.exe)>>}";
    let document =
        |act: &str| format!("\\documentclass{{article}}\n\\begin{{document}}\n{act}\nx\n\\end{{document}}\n");
    let (plain, off) = (document(ACT), "lint_off: [pdf-action]\n");
    // the text, the project's satex.yaml, what the user sets, and who hid the finding: `None` where it stands
    let gone = Some("gone");
    let ways: [(String, &str, &[(&str, &str)], Option<&str>); 15] = [
        (plain.clone(), "", &[], None),
        (format!("% satex-disable-file\n{plain}"), "", &[], Some("document")),
        (format!("% satex-disable-file X005\n{plain}"), "", &[], Some("document")),
        (document(&format!("{ACT}% satex-disable-line")), "", &[], Some("document")),
        (document(&format!("% satex-disable-next-line pdf-action\n{ACT}")), "", &[], Some("document")),
        (document(&format!("% satex-disable\n{ACT}\n% satex-enable")), "", &[], Some("document")),
        (plain.clone(), off, &[], Some("project")),
        (plain.clone(), "lint_off+: [X005]\n", &[], Some("project")),
        (plain.clone(), "profiles: {document: {lint_off: [pdf-action]}}\n", &[], Some("project")),
        (plain.clone(), "project: {frozen: ['*.tex']}\n", &[], Some("project")),
        // no setting switches off a category or lowers a severity
        (plain.clone(), "lint_off: [security]\nlints: {pdf-action: {severity: info}}\n", &[], None),
        (plain.clone(), "", &[("lint_off+", "[pdf-action]")], gone),
        (plain.clone(), off, &[("lint_off+", "[pdf-action]")], gone),
        (format!("% satex-disable-file\n{plain}"), "", &[("lint_off+", "[X005]")], gone),
        (plain.clone(), off, &[("lint_off", "[]")], None),
    ];
    for (i, (text, yaml, sets, by)) in ways.iter().enumerate() {
        let directory = scratch(&format!("hides-{i}"));
        let main = directory.join("main.tex");
        std::fs::write(&main, text).unwrap();
        if !yaml.is_empty() {
            std::fs::write(directory.join("satex.yaml"), yaml).unwrap();
        }
        let mut cfg = crate::support::discover(&directory);
        cfg.apply_profile(satex::project::config::Profile::Document).unwrap();
        sets.iter().for_each(|(key, value)| cfg.set(key, value).unwrap());
        let analysis = Machine::analyze(text, Some(&main), &cfg);
        let is = |r: &serde_json::Map<String, Json>| r["code"] == "pdf-action";
        let stands = lint(&analysis).iter().any(is);
        let mut all = lint_products(&analysis, text, &Filter::Always);
        all.retain(is);
        let _ = std::fs::remove_dir_all(&directory);
        let shown = |format: Format| format.render(&all, satex::cli::render::Links::default(), "0");
        let listed = satex::cli::render::lint(&all, satex::cli::render::Links::default(), true);
        let way = format!("{i}: {yaml:?} {sets:?} {text}");
        assert_eq!(stands, by.is_none(), "{way}");
        match by {
            Some("gone") => assert!(all.is_empty(), "{way}"),
            None => {
                assert!(all.len() == 1 && !shown(Format::Sarif).contains("suppressions"), "{way}");
                assert!(!listed.contains("switched off"), "{way}{listed}");
            }
            Some(by) => {
                assert!(all.len() == 1 && all[0]["suppressed"] == *by, "{way}{all:?}");
                assert!(shown(Format::Json).contains("\"suppressed\""), "{way}");
                let kind = if *by == "document" { "inSource" } else { "external" };
                assert!(shown(Format::Sarif).contains(kind) && !shown(Format::Github).contains("a.exe"), "{way}");
                let first = listed.lines().next().unwrap_or_default();
                assert!(first.contains("1 security finding is switched off by the"), "{way}{listed}");
            }
        }
    }
}

/// Findings in a nested repository are its own project's to fix, but a folder with a `.git` in it is no way to hide.
#[test]
fn a_nested_repository_hides_no_security_finding() {
    if !installed() {
        return;
    }
    let directory = scratch("nested");
    std::fs::create_dir_all(directory.join(".git")).unwrap();
    std::fs::create_dir_all(directory.join("sub/.git")).unwrap();
    std::fs::write(directory.join("sub/a.tex"), "\\immediate\\pdfobj{<</S/Launch/F(a.exe)>>}\n").unwrap();
    let (main, text) = (directory.join("main.tex"), PLAIN_DOCUMENT.replace("Text.", "\\input{sub/a}Text."));
    std::fs::write(&main, &text).unwrap();
    let analysis = Machine::analyze(&text, Some(&main), &crate::support::discover(&directory));
    let found = satex::linter::lint(&analysis);
    let _ = std::fs::remove_dir_all(&directory);
    assert!(found.iter().any(|r| r["code"] == "pdf-action"), "{found:?}");
}

/// Each glossary tool the run needs has a rule of its own: one for makeglossaries says nothing about bib2gls.
#[test]
fn a_second_glossary_tool_needs_its_own_dependency() {
    if !installed() || !crate::support::installed_file_has("glossaries-extra.sty", "") {
        return;
    }
    // bib2gls is run for the entries a resource file is asked for
    let hybrid = GLOSSARY
        .replace("{glossaries}", "[record=hybrid]{glossaries-extra}")
        .replace("\\makeglossaries\n", "\\makeglossaries\n\\GlsXtrLoadResources\n");
    let rc = "add_cus_dep('glo', 'gls', 0, 'makeglossaries');\n";
    let found = findings("glossary-hybrid", rc, &hybrid);
    assert!(has(&found, "build-missing-custom-dependency@latexmkrc:1"), "{found:?}");
    let both = format!("{rc}add_cus_dep('aux', 'glstex', 0, 'run_bib2gls');\n");
    let found = findings("glossary-hybrid-given", &both, &hybrid);
    assert!(!found.iter().any(|f| f.contains("missing-custom-dependency")), "{found:?}");
}
