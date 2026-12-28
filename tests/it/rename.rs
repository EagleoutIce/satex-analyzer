use crate::support::installed;
use satex::analysis::machine::{Analysis, Machine};
use satex::linter::fix::Sources;
use satex::project::config::{Config, Load, Texmf};
use satex::queries::rename;
use satex::text::Pos;

// tex.web § 232: without a format the catcodes are INITEX's.
const PRELUDE: &str = "\\catcode`\\{=1 \\catcode`\\}=2 \\catcode`\\#=6 \\catcode`\\^=7\n";

struct Fixture {
    directory: std::path::PathBuf,
    path: std::path::PathBuf,
    analysis: Analysis,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.directory);
    }
}

fn write(name: &str, source: &str, cfg: Config) -> Fixture {
    let directory = crate::support::tmp_root().join(format!("satex-rename-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let path = directory.join("doc.tex");
    std::fs::write(&path, source).unwrap();
    let analysis = Machine::analyze(source, Some(&path), &cfg);
    Fixture { directory, path, analysis }
}

fn plain(name: &str, source: &str) -> Fixture {
    let cfg = Config {
        load: Load { packages: false, classes: false, inputs: false, format: false, ..Default::default() },
        texmf: Texmf { kpsewhich: false, ..Default::default() },
        ..crate::support::config()
    };
    write(name, &format!("{PRELUDE}{source}"), cfg)
}

fn rename(
    fixture: &Fixture,
    line: u32,
    col: u32,
    name: &str,
    is_command: bool,
    new_name: &str,
) -> Result<Vec<String>, String> {
    let path = fixture.path.to_string_lossy().to_string();
    let sources = Sources::default();
    let plan = rename::plan(&fixture.analysis, &sources, &path, Pos::new(line, col), name, is_command)?;
    let edits = rename::edits(&plan, &fixture.analysis, new_name)?;
    Ok(edits.iter().map(|e| format!("{}:{}={}", e.start.line, e.start.col, e.replacement)).collect())
}

#[test]
fn the_sites_of_a_name_are_read_without_the_others() {
    use satex::queries::query::{self, Filter, Query, Record};
    const OTHERS: usize = 200;
    let others = "\\other ".repeat(OTHERS);
    let source = format!("\\def\\greet#1{{Hi #1}}\\def\\other{{}}\n\\greet{{a}}{others}\\greet{{b}}\n");
    let fixture = plain("sites", &source);
    let of = |query: Query| -> Vec<Record> {
        let named = |r: &Record| r.get("name").and_then(|n| n.as_str()) == Some("\\greet");
        query::run(&fixture.analysis, query, &Filter::Always).into_iter().filter(named).collect()
    };
    let ask = || query::calls_and_definitions_of(&fixture.analysis, "\\greet");
    let ((calls, defs), rows) = satex::util::work::during("place", ask);
    assert_eq!((&calls, &defs), (&of(Query::Expansions), &of(Query::Definitions)));
    assert_eq!((calls.len(), defs.len()), (2, 1));
    assert!(rows <= 2 * (calls.len() + defs.len()) as u64, "{rows} places made for 3 rows");
}

#[test]
fn a_rename_asks_only_for_the_files_of_the_name() {
    const OTHERS: usize = 50;
    let others: String = (0..OTHERS).map(|i| format!("\\def\\x{}{{}}", "i".repeat(i + 1))).collect();
    let fixture = plain("asked", &format!("\\def\\greet#1{{Hi}}{others}\n\\greet{{a}}\n"));
    let path = fixture.path.to_string_lossy().to_string();
    let line = PRELUDE.lines().count() as u32 + 2;
    let ask = || rename::target(&fixture.analysis, &path, Pos::new(line, 1), "greet", true);
    let (key, asked) = satex::util::work::during("editable", ask);
    assert_eq!((key.as_deref(), asked), (Ok("greet"), 1));
}

#[test]
fn a_macro_moves_with_every_site_that_spells_it() {
    let fixture = plain(
        "macro",
        "\\def\\greet#1{Hello, #1!}\n\\greet{world}\n\\def\\unused{\\greet{x}}\n\\let\\alias\\greet\n\\csname greet\\endcsname{z}\n",
    );
    let sites = rename(&fixture, 3, 2, "greet", true, "shout").expect("a rename");
    assert_eq!(
        sites,
        ["2:6=shout", "3:2=shout", "4:14=shout", "5:12=shout", "6:9=shout"],
        "the definition, the call, the unexpanded body, the `\\let` and the `\\csname` all spell it"
    );
}

#[test]
fn an_alias_keeps_the_name_it_was_made_from() {
    let fixture = plain("alias", "\\def\\greet#1{Hello, #1!}\n\\let\\alias\\greet\n\\alias{there}\n");
    let sites = rename(&fixture, 4, 2, "alias", true, "other").expect("a rename");
    assert_eq!(sites, ["3:6=other", "4:2=other"], "`\\greet` is another binding and stays");
}

#[test]
fn a_name_another_definition_holds_is_refused() {
    let fixture = plain("clash", "\\def\\greet#1{x}\n\\def\\hello{y}\n\\greet{a}\\hello\n");
    let error = rename(&fixture, 4, 2, "greet", true, "hello").expect_err("a refusal");
    assert!(error.contains("already defined"), "{error}");
}

#[test]
fn an_environment_moves_with_its_two_halves() {
    if !installed() {
        return;
    }
    let cfg = Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() };
    let fixture = write(
        "environment",
        "\\documentclass{article}\n\\newenvironment{note}{\\par}{\\par}\n\\begin{document}\n\\begin{note}x\\end{note}\n\\end{document}\n",
        cfg,
    );
    let sites = rename(&fixture, 4, 8, "note", false, "remark").expect("a rename");
    assert_eq!(sites, ["2:17=remark", "4:8=remark", "4:19=remark"]);
}

#[test]
fn a_counter_moves_with_the_names_it_allocates() {
    if !installed() {
        return;
    }
    let cfg = Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() };
    let fixture = write(
        "counter",
        "\\documentclass{article}\n\\newcounter{step}\n\\begin{document}\n\\stepcounter{step}\\thestep\n\\end{document}\n",
        cfg,
    );
    for (line, col, name, is_command) in [(2, 13, "step", false), (4, 15, "step", false), (4, 23, "thestep", true)] {
        let sites = rename(&fixture, line, col, name, is_command, "phase").expect("a rename");
        assert_eq!(sites, ["2:13=phase", "4:14=phase", "4:23=phase"], "from {line}:{col}");
    }
}

#[test]
fn a_name_a_primitive_reads_moves_too() {
    if !installed() {
        return;
    }
    let cfg = Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() };
    let source = "\\documentclass{article}\n\\newcounter{step}\n\\makeatletter\n\\let\\c@other\\c@step \\advance\\c@step by 1 \\c@steps\n\\makeatother\n\\begin{document}\n\\stepcounter{step}\\the\\value{step} \\verb|\\thestep| % \\thestep\n\\end{document}\n";
    let fixture = write("primitive", source, cfg);
    let sites = rename(&fixture, 2, 13, "step", false, "phase").expect("a rename");
    assert_eq!(sites, ["2:13=phase", "4:16=phase", "4:32=phase", "7:14=phase", "7:30=phase"]);
    let fixture = plain("register", "\\countdef\\kk=20 \\advance\\kk by 1 \\the\\kk\n");
    let sites = rename(&fixture, 2, 11, "kk", true, "nn").expect("a rename");
    assert_eq!(sites, ["2:11=nn", "2:26=nn", "2:39=nn"], "a register");
}

#[test]
fn a_kernel_environment_is_refused() {
    if !installed() {
        return;
    }
    let cfg = Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() };
    let fixture = write(
        "kernel-env",
        "\\documentclass{article}\n\\begin{document}\n\\begin{center}x\\end{center}\n\\begin{itemize}\\item y\\end{itemize}\n\\end{document}\n",
        cfg,
    );
    for (line, name) in [(3, "center"), (4, "itemize")] {
        let refused = rename(&fixture, line, 8, name, false, "other").expect_err("refused");
        assert!(refused.contains("renaming it here would only change its uses"), "{refused}");
    }
}

#[test]
fn a_label_moves_with_references_in_arguments() {
    if !installed() {
        return;
    }
    let cfg = Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() };
    let fixture = write(
        "ref-in-argument",
        "\\documentclass{article}\n\\begin{document}\n\\section{A}\\label{s:one}\nX.\\footnote{see \\ref{s:one}.}\n\\textbf{in \\ref{s:one}}\n\\end{document}\n",
        cfg,
    );
    let sites = rename(&fixture, 3, 19, "s:one", false, "s:two").expect("a rename");
    assert_eq!(sites, ["3:19=s:two", "4:22=s:two", "5:17=s:two"]);
}

#[test]
fn a_key_moves_at_every_site_or_is_refused() {
    if !installed() || !crate::support::installed_file_has("cleveref.sty", "") {
        return;
    }
    let cfg = Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() };
    let fixture = write(
        "key-sites",
        "\\documentclass{article}\n\\usepackage{amsmath,cleveref}\n\\newcommand\\see{see \\ref{e}}\n\\newcommand\\figref[1]{\\ref{fig:#1}}\n\\begin{document}\n\\begin{equation}\\label{e}x\\end{equation}\n\\begin{align}a&=b\\label{f}\\\\c&=d\\label{ef}\\end{align}\n\\cref{f,e} \\eqref{ef} \\see\n\\section{C}\\label{fig:c}\\figref{c} \\cite{x, y}\n\\begin{thebibliography}{9}\\bibitem{x}X\\bibitem{y}Y\\end{thebibliography}\n\\end{document}\n",
        cfg,
    );
    let moved = |line, col, name| rename(&fixture, line, col, name, false, "new");
    assert_eq!(moved(6, 24, "e").unwrap(), ["3:26=new", "6:24=new", "8:9=new"]);
    assert_eq!(moved(7, 25, "f").unwrap(), ["7:25=new", "8:7=new"]);
    // an `align` writes both labels at its end
    assert_eq!(moved(7, 40, "ef").unwrap(), ["7:40=new", "8:19=new"]);
    assert_eq!(moved(10, 48, "y").unwrap(), ["9:45=new", "10:48=new"]);
    let refused = moved(9, 19, "fig:c").expect_err("built by a macro");
    assert!(refused.contains("cannot reach it"), "{refused}");
}

#[test]
fn a_longer_key_in_a_body_stays() {
    if !installed() {
        return;
    }
    let cfg = Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() };
    let source = "\\documentclass{article}\n\\newcounter{step}\\newcounter{stepper}\n\\newcommand\\x{\\stepcounter{stepper}\\stepcounter{step}}\n\\begin{document}\n\\stepcounter{step}\n\\end{document}\n";
    let fixture = write("longer-key", source, cfg);
    assert_eq!(rename(&fixture, 2, 13, "step", false, "phase").unwrap(), ["2:13=phase", "3:49=phase", "5:14=phase"]);
}

#[test]
fn a_rename_stays_in_its_namespace_and_reaches_the_database() {
    if !installed() {
        return;
    }
    let cfg = Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() };
    let source = "\\documentclass{article}\n\\newcounter{item}\n\\begin{document}\n\\section{A}\\label{item}\\ref{item}\\cite{item}\\stepcounter{item}\n\\label{alpha}\\ref{alpha}\n\\bibliographystyle{plain}\\bibliography{refs}\n\\end{document}\n";
    let directory = crate::support::tmp_root().join(format!("satex-rename-spaces-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let bib = "@book{item,\n  title = {item}}\n@inbook{ part ,\n  crossref = {item},\n  title = \"item\"}\n";
    std::fs::write(directory.join("refs.bib"), bib).unwrap();
    let fixture = write("spaces", source, cfg);
    let moved = |line, col, name| rename(&fixture, line, col, name, false, "new");
    assert_eq!(moved(4, 19, "item").unwrap(), ["4:19=new", "4:29=new"], "the label");
    assert_eq!(moved(4, 40, "item").unwrap(), ["4:40=new", "1:7=new", "4:15=new"], "the citation");
    assert_eq!(moved(4, 58, "item").unwrap(), ["2:13=new", "4:58=new"], "the counter");
    assert_eq!(moved(5, 8, "alpha").unwrap(), ["5:8=new", "5:19=new"]);
    let sources = Sources::default();
    let entry = fixture.directory.join("refs.bib").to_string_lossy().to_string();
    let plan = rename::plan(&fixture.analysis, &sources, &entry, Pos::new(1, 7), "item", false).expect("a rename");
    assert_eq!(plan.sites.len(), 3, "the same from the database");
}

#[test]
fn a_name_with_an_at_needs_it_to_be_a_letter_at_every_site() {
    let fixture = plain("at", "\\def\\one{x}\\one\n\\catcode`\\@=11 \\def\\two{y}\\two\n\\catcode`\\@=12 \\two\n");
    let error = rename(&fixture, 2, 6, "one", true, "a@b").expect_err("`@` is no letter there");
    assert!(error.contains("not a valid name"), "{error}");
    let error = rename(&fixture, 3, 28, "two", true, "a@b").expect_err("one use is outside the letters");
    assert!(error.contains("not a valid name"), "{error}");
    let inside = plain("at-inside", "\\catcode`\\@=11 \\def\\two{y}\\two\n");
    assert!(rename(&inside, 2, 29, "two", true, "a@b").is_ok(), "`@` is a letter at both sites");
}

#[test]
fn a_counter_renames_in_the_reset_list_it_is_named_in() {
    if !installed() {
        return;
    }
    let source = "\\documentclass{article}\n\\newcounter{main}\n\\newcounter{sub}[main]\n\\begin{document}\n\
                  \\stepcounter{main}\\themain\n\\end{document}\n";
    let fixture = write("reset-list", source, crate::support::config());
    let sites = rename(&fixture, 2, 13, "main", false, "top").expect("renamed");
    assert_eq!(sites, ["2:13=top", "3:18=top", "5:14=top", "5:23=top"]);
}
