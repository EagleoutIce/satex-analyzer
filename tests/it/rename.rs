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
    cfg: Config,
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
    Fixture { directory, path, analysis, cfg }
}

fn plain(name: &str, source: &str) -> Fixture {
    let cfg = Config {
        load: Load { packages: false, classes: false, inputs: false, format: false, ..Default::default() },
        texmf: Texmf { kpsewhich: false, ..Default::default() },
        ..crate::support::config()
    };
    write(name, &format!("{PRELUDE}{source}"), cfg)
}

fn rename_in(
    fixture: &Fixture,
    sources: &Sources,
    at: (&str, Pos),
    name: (&str, bool),
    new_name: &str,
) -> Result<Vec<satex::text::Edit>, String> {
    noted(fixture, sources, at, name, new_name).map(|r| r.edits)
}

fn noted(
    fixture: &Fixture,
    sources: &Sources,
    at: (&str, Pos),
    name: (&str, bool),
    new_name: &str,
) -> Result<rename::Renamed, String> {
    rename::rename(&fixture.analysis, sources, at, name, new_name, || {
        let source = satex::project::overlay::read_to_string(&fixture.path).ok()?;
        Some(Machine::analyze(&source, Some(&fixture.path), &fixture.cfg))
    })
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
    let edits = rename_in(fixture, &sources, (&path, Pos::new(line, col)), (name, is_command), new_name)?;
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
    let ask = || rename::target(&fixture.analysis, "greet", true);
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
    let edits = rename_in(&fixture, &sources, (&entry, Pos::new(1, 7)), ("item", false), "new").expect("a rename");
    assert_eq!(edits.len(), 3, "the same from the database");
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

/// Names of every kind with their definition, their uses and whether a rename must reach every site.
/// The rename starts at the first `@N@`; every other one is a site too.
const KINDS: [(&str, bool, &str, &str, bool); 16] = [
    (
        "foo",
        true,
        "\\newcommand\\@N@{x}\\providecommand\\@N@{y}\\renewcommand{\\@N@}{z}",
        "\\@N@{} \\csname @N@\\endcsname{} \\ifcsname @N@\\endcsname Y\\else N\\fi{} \\ifdefined\\@N@ y\\else n\\fi",
        true,
    ),
    (
        "cond",
        true,
        "\\usepackage{etoolbox}\\newcommand\\@N@{x}",
        "\\@N@{} \\ifcsdef{@N@}{Y}{N}\\makeatletter\\@ifundefined{@N@}{N}{Y}\\makeatother",
        true,
    ),
    (
        "my",
        true,
        "\\newcommand\\@N@{M}\\makeatletter\\def\\my@foo{Z}\\def\\useit{\\my@foo}\\makeatother",
        "\\useit{} \\@N@{}",
        true,
    ),
    (
        "orig",
        true,
        "\\newcommand\\@N@{o}\\let\\copied\\@N@ \\newcommand\\wrap{(\\@N@)}\\newcommand\\never{\\@N@}",
        "\\copied\\@N@\\wrap",
        true,
    ),
    ("dc", true, "\\NewDocumentCommand\\@N@{m}{<#1>}", "\\@N@{a} \\textbf{\\@N@{b}}", true),
    ("gap", true, "\\newlength\\@N@ \\setlength{\\@N@}{3pt}", "\\the\\@N@\\hspace{\\@N@}x", true),
    ("draft", true, "\\newif\\ifdraft \\drafttrue \\newcommand\\@N@{d}", "\\@N@ \\ifdraft D\\else F\\fi", true),
    ("note", false, "\\newenvironment{@N@}{[}{]}", "\\begin{@N@}a\\end{@N@} \\@N@ b\\end@N@", true),
    (
        "step",
        false,
        "\\newcounter{@N@}\\newcounter{below}[@N@]\\renewcommand{\\the@N@}{(\\arabic{@N@})}",
        "\\stepcounter{@N@}\\the@N@{} \\the\\value{@N@} \\ifnum\\value{@N@}>0 p\\else q\\fi \\setcounter{@N@}{5}\\roman{@N@}",
        true,
    ),
    (
        "thm",
        false,
        "\\usepackage{amsthm}\\newtheorem{@N@}{Theorem}\\newtheorem{lem}[@N@]{Lemma}",
        "\\begin{@N@}a\\end{@N@}\\begin{lem}b\\end{lem}\\arabic{@N@}\\the@N@",
        true,
    ),
    (
        "acc",
        false,
        "\\usepackage{xcolor}\\definecolor{@N@}{RGB}{1,2,3}\\colorlet{mid}{@N@!50}",
        "\\textcolor{@N@}{a}\\textcolor{@N@!50}{b}{\\color{@N@!20!black}c}\\colorbox{@N@}{d}\\textcolor{mid}{e}",
        true,
    ),
    ("sec:a", false, "", "\\section{A}\\label{@N@}\\ref{@N@} \\pageref{@N@} \\textbf{\\ref{@N@}}", true),
    (
        "size",
        false,
        "\\usepackage{keyval}\\makeatletter\\define@key{fam}{@N@}{[#1]}\\makeatother",
        "\\setkeys{fam}{@N@=3}",
        false,
    ),
    ("mode", true, "\\newif\\if@N@ \\@N@true", "\\if@N@ D\\else F\\fi", false),
    (
        "built",
        true,
        "\\makeatletter\\@namedef{@N@}{b}\\makeatother",
        "\\@N@{} \\csname buil\\ifnum1=1 t\\fi\\endcsname",
        false,
    ),
    ("shown", true, "\\newcommand\\@N@{s}", "\\@N@{} \\texttt{\\string\\@N@}", false),
];

fn kinds_installed() -> bool {
    let has = |file| crate::support::installed_file_has(file, "");
    installed() && ["xcolor.sty", "amsthm.sty", "etoolbox.sty"].into_iter().all(has)
}

struct Files {
    fixture: Fixture,
    /// Each file with `@N@` at every site.
    marked: Vec<(std::path::PathBuf, String)>,
}

/// The kind's definition in the preamble or in a package, its uses in the body or in an `\input` file.
fn laid_out(test: &str, kind: usize, place: usize) -> Files {
    let (key, _, define, uses, _) = KINDS[kind];
    let directory =
        crate::support::tmp_root().join(format!("satex-rename-{test}-{kind}-{place}-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let (load, body) = match place {
        0 => (define, uses),
        1 => ("\\usepackage{own}", uses),
        _ => (define, "\\input{part}"),
    };
    let doc = format!("\\documentclass{{article}}\n{load}\n\\begin{{document}}\n{body}\n\\end{{document}}\n");
    let package = format!(
        "\\ProvidesPackage{{own}}\n{}\n",
        define.replace("\\makeatother", "").replace("\\usepackage", "\\RequirePackage")
    );
    let mut marked = vec![("doc.tex", doc)];
    marked.extend((place == 1).then_some(("own.sty", package)));
    marked.extend((place == 2).then(|| ("part.tex", format!("{uses}\n"))));
    let marked: Vec<_> = marked.into_iter().map(|(file, text)| (directory.join(file), text)).collect();
    for (path, text) in &marked {
        std::fs::write(path, text.replace("@N@", key)).unwrap();
    }
    let cfg = crate::support::config();
    let path = directory.join("doc.tex");
    let analysis = Machine::analyze(&std::fs::read_to_string(&path).unwrap(), Some(&path), &cfg);
    Files { fixture: Fixture { directory, path, analysis, cfg }, marked }
}

#[test]
fn a_rename_reaches_every_site_of_every_kind_or_is_refused() {
    if !kinds_installed() {
        return;
    }
    let (mut renamed, mut refused) = (0, Vec::new());
    for (kind, &(key, is_command, .., must)) in KINDS.iter().enumerate() {
        for place in 0..3 {
            let files = laid_out("kind", kind, place);
            let (path, text) = files.marked.iter().find(|(_, t)| t.contains("@N@")).expect("a site");
            let line = text.lines().position(|l| l.contains("@N@")).unwrap();
            let col = text.lines().nth(line).unwrap().find("@N@").unwrap() as u32 + u32::from(!is_command);
            let at = (&*path.to_string_lossy(), Pos::new(line as u32 + 1, col));
            let edits = match rename_in(&files.fixture, &Sources::default(), at, (key, is_command), "zq") {
                Ok(edits) => edits,
                Err(why) if must => panic!("{key} in place {place}: {why}"),
                Err(why) => {
                    refused.push(format!("{key} {place}: {why}"));
                    continue;
                }
            };
            renamed += 1;
            for (path, text) in &files.marked {
                let mut now = std::fs::read_to_string(path).unwrap();
                let body = satex::text::Text::new(now.clone());
                let mut of: Vec<_> = edits.iter().filter(|e| std::path::Path::new(&e.path) == path).collect();
                of.sort_by_key(|e| std::cmp::Reverse(e.start));
                for e in of {
                    now.replace_range(body.offset(e.start).unwrap()..body.offset(e.end).unwrap(), &e.replacement);
                }
                assert_eq!(now, text.replace("@N@", "zq"), "{key} in place {place}");
            }
        }
    }
    assert!(renamed >= 36, "{renamed} renamed, refused: {refused:#?}");
}

/// The proof itself: whichever one site a plan had missed, the rename is refused.
#[test]
fn a_rename_that_misses_a_site_is_refused() {
    if !kinds_installed() {
        return;
    }
    let mut kept = Vec::new();
    for (kind, &(key, is_command, .., must)) in KINDS.iter().enumerate().filter(|(_, k)| k.4) {
        assert!(must);
        let files = laid_out("missed", kind, 0);
        let marked = &files.marked[0].1;
        let line = marked.lines().position(|l| l.contains("@N@")).unwrap();
        let col = marked.lines().nth(line).unwrap().find("@N@").unwrap() as u32 + u32::from(!is_command);
        let path = files.fixture.path.to_string_lossy().to_string();
        let mut states = satex::analysis::machine::Checkpoints::new(&files.fixture.cfg);
        for missed in 0..marked.matches("@N@").count() {
            let at = marked.match_indices("@N@").nth(missed).unwrap().0;
            let text = format!("{}{key}{}", &marked[..at], &marked[at + 3..]).replace("@N@", "zq");
            let run = || {
                satex::project::overlay::set(&files.fixture.path, text.clone());
                Some(Machine::build(&mut states, &text, &files.fixture.path, &files.fixture.cfg, true))
            };
            let at = (&*path, Pos::new(line as u32 + 1, col));
            if rename::rename(&files.fixture.analysis, &Sources::default(), at, (key, is_command), "zq", run).is_ok() {
                kept.push(format!("{key}: site {missed}"));
            }
        }
    }
    // `\never` never runs
    assert_eq!(kept, ["orig: site 3"]);
}

/// The note of renaming `key` where the preamble's second line first writes it.
fn note(test: &str, key: &str, is_command: bool, define: &str, body: &str, part: Option<&str>) -> Option<String> {
    let source = format!("\\documentclass{{article}}\n{define}\n\\begin{{document}}\n{body}\n\\end{{document}}\n");
    let directory = crate::support::tmp_root().join(format!("satex-rename-note-{test}-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    if let Some(part) = part {
        std::fs::write(directory.join("part.tex"), part).unwrap();
    }
    let fixture = write(&format!("note-{test}"), &source, crate::support::config());
    let (line, col) = (source.lines().enumerate())
        .find_map(|(n, l)| Some((n as u32 + 1, l.find(key)? as u32 + 1 - u32::from(is_command))))
        .unwrap();
    let path = fixture.path.to_string_lossy().to_string();
    let at = (&*path, Pos::new(line, col));
    noted(&fixture, &Sources::default(), at, (key, is_command), "zq").expect("a rename").note
}

#[test]
fn a_rename_names_the_places_no_run_reached() {
    if !kinds_installed() {
        return;
    }
    let foo = "\\newcommand\\foo{x}";
    let says = |place: &str, key: &str| Some(format!("`{key}` still stands in {place}, which the run did not reach"));
    let case = |test, body| note(test, "foo", true, foo, body, None);
    assert_eq!(case("arm", "\\foo\\iffalse \\csname foo\\endcsname\\fi"), says("doc.tex:4", "foo"));
    assert_eq!(case("tested", "\\foo\\iffalse\\ifcsname foo\\endcsname\\fi\\fi"), says("doc.tex:4", "foo"));
    let unused =
        note("unused", "foo", true, &format!("{foo}\n\\newcommand\\never{{\\csname foo\\endcsname}}"), "\\foo", None);
    assert_eq!(unused, says("doc.tex:3", "foo"));
    let define = "\\usepackage{xcolor}\\definecolor{acc}{RGB}{1,2,3}\n\\newcommand\\never{\\textcolor{acc!50}{x}}";
    assert_eq!(note("color", "acc", false, define, "\\textcolor{acc}{a}", None), says("doc.tex:3", "acc"));
    let part = Some("a\n\\foo\n");
    let input = note("input", "foo", true, foo, "\\foo\\iffalse\\input{part}\\fi", part);
    assert_eq!(input, says("part.tex:2", "foo"));
    let many =
        "\\iffalse\n\\csname foo\\endcsname\n".to_string() + &"\\csname foo\\endcsname\n".repeat(4) + "\\fi\\foo";
    let many = case("many", &many).unwrap();
    assert_eq!(many, "`foo` still stands in doc.tex:5, doc.tex:6, doc.tex:7 and 2 more places the run did not reach");
}

#[test]
fn a_rename_that_leaves_nothing_says_nothing() {
    if !kinds_installed() {
        return;
    }
    let foo = "\\newcommand\\foo{x}";
    let quiet = [
        ("all", "\\foo \\csname foo\\endcsname \\iffalse\\foo\\fi"),
        ("text", "\\foo\\ foo, foo, bar. \\textbf{foo} \\emph{a, foo, b} [foo] \\iffalse A foo here. \\fi"),
        ("comment", "\\foo % \\csname foo\\endcsname {foo}\n"),
        (
            "verb",
            "\\foo \\verb|\\csname foo\\endcsname| \\verb|{foo}|\n\\begin{verbatim}\n\\foo {foo}\n\\end{verbatim}",
        ),
        ("longer", "\\foo\\iffalse\\foobar\\csname foobar\\endcsname {food}\\fi"),
        ("other", "\\foo\\section{A}\\label{foo}\\ref{foo}"),
    ];
    for (test, body) in quiet {
        assert_eq!(note(test, "foo", true, foo, body, None), None, "{test}");
    }
    for (kind, &(key, is_command, .., must)) in KINDS.iter().enumerate().filter(|(_, k)| k.4) {
        assert!(must);
        let files = laid_out("quiet", kind, 0);
        let marked = &files.marked[0].1;
        let line = marked.lines().position(|l| l.contains("@N@")).unwrap();
        let col = marked.lines().nth(line).unwrap().find("@N@").unwrap() as u32 + u32::from(!is_command);
        let path = files.fixture.path.to_string_lossy().to_string();
        let at = (&*path, Pos::new(line as u32 + 1, col));
        let renamed = noted(&files.fixture, &Sources::default(), at, (key, is_command), "zq").expect("a rename");
        assert_eq!(renamed.note, None, "{key}");
    }
}
