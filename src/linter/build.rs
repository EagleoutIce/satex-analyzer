//! The build configuration beside the document (a `latexmkrc`, `% arara:` directives),
//! held against what the run observed the document to need. Option meanings come from
//! latexmk's and arara's manuals. What the document needs is never guessed from a package
//! name: a `\write18` the run reached, a primitive another engine has, a `\pdfoutput`
//! assignment, a bibliography, glossary or index the document writes.

use std::path::{Path, PathBuf};

use super::{Category, Ref, Report, Rule, Severity, Source};
use crate::analysis::machine::Analysis;
use crate::engine::builtins::OccKind;
use crate::engine::tex::{Interner, Span};
use crate::project::config::Engine;

pub static RULES: &[Rule] = &[
    Rule {
        code: "build-shell-escape-missing",
        since: "0.1.0",
        category: Category::Correctness,
        severity: Severity::Error,
        summary: "build forbids needed shell escape",
        explanation: "\
The document runs a program (`\\write18`, a pipe, Lua's `os.execute`) that this build
refuses.  By default TeX Live runs only the programs of `shell_escape_commands` in
`texmf.cnf`.  latexmk starts the engine with the command in `$pdflatex`,
`$lualatex`, `$xelatex` or `$latex`, whichever `$pdf_mode` selects (latexmk(1),
`$pdf_mode`).

Fix by allowing the programs the document needs and no others.  TeX reads their list
from the environment, so in the latexmkrc:

    $ENV{'shell_escape_commands'} = 'gnuplot,repstopdf';

`-shell-escape` allows every program: whoever writes a file of the document can then
run anything as you.  Use it only for a document you trust, when a command needs the
shell itself (`a | b`, `a > b`).  arara's rules have only that, `shell: yes` (arara
manual, \"The official rules\").",
        references: &[
            Ref { source: Source::Latexmk, at: "$pdf_mode" },
            Ref { source: Source::Arara, at: "The official rules" },
            Ref { source: Source::TexLive, at: "shell_escape_commands" },
        ],
        fixes: &[],
        engines: &[],
        run: shell_escape_missing,
    },
    Rule {
        code: "build-shell-escape-unneeded",
        since: "0.1.0",
        category: Category::Security,
        severity: Severity::Warning,
        summary: "build allows unused shell escape",
        explanation: "\
`-shell-escape` lets every package and every `.aux` or `.bbl` line the
document reads run any program as you.  The document runs none, or only programs
TeX Live allows without the option, so it buys nothing and only widens what a hostile
input file can do.

Fix by removing `-shell-escape` from the engine command (or `shell: yes` from
the arara directive).",
        references: &[Ref { source: Source::Pdftex, at: "-shell-escape" }],
        fixes: &[],
        engines: &[],
        run: shell_escape_unneeded,
    },
    Rule {
        code: "build-engine-mismatch",
        since: "0.1.0",
        category: Category::Correctness,
        severity: Severity::Error,
        summary: "build uses the wrong engine or output",
        explanation: "\
latexmk's `$pdf_mode` picks the engine: 1 runs `$pdflatex`, 4 `$lualatex`, 5
`$xelatex`, and 0, 2 and 3 run `$latex` for DVI (latexmk(1), `$pdf_mode`).  The
document contradicts it when a `% !TeX program` line names another engine,
when it uses a primitive only another engine has (`\\directlua` is LuaTeX's,
`\\XeTeXrevision` XeTeX's), or when it sets `\\pdfoutput` to the other output
than latexmk waits for.

Fix by setting `$pdf_mode` to the engine the document is written for.",
        references: &[Ref { source: Source::Latexmk, at: "$pdf_mode" }],
        fixes: &[],
        engines: &[],
        run: engine_mismatch,
    },
    Rule {
        code: "build-bibliography-disabled",
        since: "0.1.0",
        category: Category::Correctness,
        severity: Severity::Error,
        summary: "build never runs BibTeX or biber",
        explanation: "\
`$bibtex_use = 0` tells latexmk never to run BibTeX or biber (latexmk(1),
`$bibtex_use`), so the `.bbl` file the bibliography is read from is never made
and every citation stays undefined.

Fix by removing the setting.  latexmk's default, 1, runs them whenever the
`.bib` files exist.",
        references: &[Ref { source: Source::Latexmk, at: "$bibtex_use" }],
        fixes: &[],
        engines: &[],
        run: bibliography_disabled,
    },
    Rule {
        code: "build-bibliography-unneeded",
        since: "0.1.0",
        category: Category::Style,
        severity: Severity::Info,
        summary: "build runs BibTeX without a bibliography",
        explanation: "\
The latexmkrc sets `$bibtex_use`, `$bibtex` or `$biber`, but the document names
no bibliography database (`\\bibliography`, `\\addbibresource`), so the setting
never takes effect (latexmk(1), `$bibtex_use`).

Fix by removing the setting.",
        references: &[Ref { source: Source::Latexmk, at: "$bibtex_use" }],
        fixes: &[],
        engines: &[],
        run: bibliography_unneeded,
    },
    Rule {
        code: "build-missing-custom-dependency",
        since: "0.1.0",
        category: Category::Correctness,
        severity: Severity::Warning,
        summary: "glossary files have no latexmk rule",
        explanation: "\
latexmk runs BibTeX, biber and makeindex by itself, but a glossary is sorted by
a program it does not know about (`makeglossaries`, `makeindex` with a glossary
style, `bib2gls`).  Without a custom dependency (latexmk(1), \"CUSTOM
DEPENDENCIES\") the glossary files are never made and the glossary stays empty.
The glossaries manual gives the rule, e.g.

    add_cus_dep('glo', 'gls', 0, 'makeglossaries');
    sub makeglossaries { system(\"makeglossaries '$_[0]'\"); }",
        references: &[
            Ref { source: Source::Latexmk, at: "CUSTOM DEPENDENCIES" },
            Ref { source: Source::Glossaries, at: "bib2gls" },
        ],
        fixes: &[],
        engines: &[],
        run: missing_custom_dependency,
    },
    Rule {
        code: "build-unused-custom-dependency",
        since: "0.1.0",
        category: Category::Style,
        severity: Severity::Info,
        summary: "unused latexmk dependency",
        explanation: "\
`add_cus_dep(from, to, …)` makes latexmk run a program when a file with the
`from` extension is newer than the `to` file it produces (latexmk(1), \"CUSTOM
DEPENDENCIES\").  The document writes no glossary or index, and no file with the
`from` extension is in the project, so the rule never runs.

Fix by removing the rule, or keep it if another document of the project needs it.",
        references: &[Ref { source: Source::Latexmk, at: "CUSTOM DEPENDENCIES" }],
        fixes: &[],
        engines: &[],
        run: unused_custom_dependency,
    },
    Rule {
        code: "build-command-placeholders",
        since: "0.1.0",
        category: Category::Correctness,
        severity: Severity::Error,
        summary: "engine command lacks %S or %O",
        explanation: "\
latexmk substitutes `%S` with the source file and `%O` with the options it
passes itself (latexmk(1), \"FORMAT OF COMMAND SPECIFICATIONS\").  A command
without `%S` compiles nothing, and one without `%O` loses `-jobname`,
`-output-directory` and the options given on latexmk's own command line.

Fix by ending the command with `%O %S`.",
        references: &[Ref { source: Source::Latexmk, at: "FORMAT OF COMMAND SPECIFICATIONS" }],
        fixes: &[],
        engines: &[],
        run: command_placeholders,
    },
    Rule {
        code: "build-engine-options",
        since: "0.1.0",
        category: Category::Style,
        severity: Severity::Info,
        summary: "engine command lacks file:line or SyncTeX",
        explanation: "\
`-file-line-error` makes the engine report `file:line: message` instead of
`! message`, which editors and satex's log reading can jump to.  `-synctex=1`
writes the data that links the PDF back to the source.

Fix by adding them to the command, e.g.
`$pdflatex = 'pdflatex -file-line-error -synctex=1 %O %S';`.",
        references: &[
            Ref { source: Source::Pdftex, at: "-file-line-error" },
            Ref { source: Source::Luatex, at: "-synctex" },
        ],
        fixes: &[],
        engines: &[],
        run: engine_options,
    },
    Rule {
        code: "build-runs-code",
        since: "0.2.11",
        category: Category::Security,
        severity: Severity::Warning,
        summary: "build file runs code of its own",
        explanation: "\
Some files beside a document look like settings and are code for the build.  latexmk runs
`latexmkrc` and `.latexmkrc` as Perl as soon as it starts, whatever document it is given.
arara runs the rules an `arararc.yaml` of the project points to, and a `Tectonic.toml` can
let the document run every program.  So building a document you were sent can run a
program although its `.tex` files are harmless.

Reported once per file, at the first line that does more than set a value, name a file
ending or start a program of TeX's own (`makeglossaries`, `makeindex`).  A Makefile, a
`build.lua` and an xindy style (`.xdy`) are not reported.  Nothing runs them unless you or
the document ask for it.  `satex compile` runs none of these files unless you trust the
folder or name the tool, and says what it left out.

Fix by reading the file before you build, or build without it: `latexmk -norc`.",
        references: &[
            Ref { source: Source::Latexmk, at: "CONFIGURATION/INITIALIZATION (RC) FILES" },
            Ref { source: Source::Arara, at: "Configuration file" },
        ],
        fixes: &[],
        engines: &[],
        run: runs_code,
    },
];

/// One `$name = value;` of a latexmkrc, where it stands.
struct Setting {
    line: u32,
    key: String,
    value: String,
}

/// One `add_cus_dep(from, to, must, sub)`.
struct CustomDependency {
    line: u32,
    from: String,
    to: String,
}

/// What satex reads from a latexmkrc without running Perl: plain assignments, `set_tex_cmds(…)`
/// and `add_cus_dep(…)`.
struct Latexmkrc {
    path: PathBuf,
    settings: Vec<Setting>,
    /// `set_tex_cmds('…')`: the options every engine command gets.
    tex_cmds: Option<Setting>,
    dependencies: Vec<CustomDependency>,
}

/// Whether the shell command `text` runs only programs of the TeX installation, or those satex knows as a build's.
fn tex_command(analysis: &Analysis, text: &str) -> bool {
    let known = |program: &str| {
        let own = |path: PathBuf| {
            let path = path.canonicalize().unwrap_or(path);
            let real = |root: &PathBuf| root.canonicalize().unwrap_or_else(|_| root.clone());
            analysis.distribution.roots.iter().any(|root| crate::project::paths::within(&real(root), &path))
        };
        program == "internal" // latexmk's own word for a `sub` of the file, whose lines are read too
            || program_engine(program).is_some()
            || crate::plugins::tool::Tool::all().any(|tool| tool.as_str() == program)
            || !program.contains(['/', '\\']) && crate::project::paths::which(program).is_ok_and(own)
    };
    let programs = text.split(['|', '&', ';', '\n']).filter_map(|part| {
        // `VAR=value program`
        part.split_whitespace().find(|word| !word.contains('=') || word.starts_with("PATH="))
    });
    !text.contains(['`', '(']) && programs.into_iter().all(known)
}

/// Perl's own words for values and conditions, and latexmk's for settings (latexmk(1)): none runs anything.
const PERL_SETS: &str = "sub my our local if elsif else unless return foreach for in and or not eq ne lt gt le ge x \
    defined undef push unshift join split lc uc print warn die use strict warnings Cwd cwd getcwd Cwd::cwd Cwd::getcwd \
    File::Basename fileparse basename dirname pushd popd set_tex_cmds add_cus_dep remove_cus_dep show_cus_dep \
    ensure_path add_hook rdb_add_generated"; // not prose

/// Whether the Perl line `code` does more than set values: another word than [`PERL_SETS`] and the file's `own`
/// `sub`s, whose lines are read too, a call by a built name, or backquotes. latexmk's `Run_subst` is a `system`.
fn perl_runs(analysis: &Analysis, own: &[&str], code: &str) -> bool {
    let mut chars = code.char_indices().peekable();
    // The program a call before it takes, and the last character outside strings.
    let (mut system, mut before) = (false, ' ');
    while let Some((at, c)) = chars.next() {
        match c {
            '`' => return true,
            '\'' | '"' => {
                let mut text = String::new();
                loop {
                    match chars.next() {
                        Some((_, d)) if d == c => break,
                        Some((_, d)) => {
                            text.push(d);
                            text.extend(chars.next_if(|_| d == '\\').map(|(_, d)| d));
                        }
                        // the next lines are read as code, so the string must end here
                        None => return true,
                    }
                }
                // `@{[ … ]}` and `${\ … }` run what they hold, `${name}` is a value
                let block = |part: &str| !part.starts_with(|c: char| c.is_alphanumeric() || c == '_' || c == '$');
                let runs = |open: &str| text.split(open).skip(1).any(block);
                if c == '"' && (runs("@{") || runs("${")) || system && !tex_command(analysis, &text) {
                    return true;
                }
                system = false;
            }
            c if c.is_alphabetic() || c == '_' => {
                let mut end = at + c.len_utf8();
                while let Some((i, d)) = chars.next_if(|(_, d)| d.is_alphanumeric() || *d == '_' || *d == ':') {
                    end = i + d.len_utf8();
                }
                let word = &code[at..end];
                let rest = code[end..].trim_start();
                let name = matches!(before, '$' | '@' | '%' | '^')
                    || rest.starts_with("=>")
                    || before == '{' && rest.starts_with('}');
                let named = code[..at].trim_end().ends_with("sub");
                let test = before == '-' && word.len() == 1; // `-e $file`
                if matches!(word, "system" | "Run_subst") {
                    system = true;
                } else if !(name
                    || named
                    || test
                    || own.contains(&word)
                    || PERL_SETS.split_whitespace().any(|w| w == word))
                {
                    return true;
                }
            }
            // `system($command)`: any program
            '$' | '@' if system => return true,
            // a call by a name the line builds: `&$f`, `&{'sys' . 'tem'}`
            '&' if before != '&' && code[at + 1..].starts_with(['$', '{']) => return true,
            '>' if before == '-' && code[at + 1..].trim_start().starts_with(['(', '$']) => return true,
            _ => {}
        }
        before = c;
    }
    system
}

/// Whether the setting `s` names a program to run that is not TeX's: an engine or tool command (`%S`, `%O`), or a
/// `…_cmd`. A viewer is the reader's own choice.
fn setting_runs(analysis: &Analysis, s: &Setting) -> bool {
    let command = s.key.ends_with("_cmd")
        || COMMANDS.iter().any(|(name, _)| *name == s.key)
        || (s.value.contains("%S") || s.value.contains("%O")) && !s.key.ends_with("previewer");
    command && !tex_command(analysis, &s.value) || s.key.replace(['\'', '"'], "") == "ENV{PATH}"
}

fn runs_code(report: &mut Report) {
    const READ: &str = "read the file before you build, or build without it";
    let analysis = report.analysis();
    let main = analysis.main_path();
    let brought = crate::project::trust::brought(&analysis.project, &analysis.plugins.magic, main);
    let rcs = latexmkrcs(analysis);
    // each file once: the line and what it does
    let mut say = |path: &Path, line: u32, message: String| {
        report.add_in(path, line, &file_name(path), message, Some(READ.into()));
    };
    for file in &brought {
        let Ok(text) = crate::project::overlay::read_to_string(&file.path) else { continue };
        let quoted = |line: &str| super::correctness::shortened(line.trim()).to_string();
        let first = |runs: &dyn Fn(&str) -> bool| text.lines().zip(1..).find(|(line, _)| runs(line));
        match &*file.tool {
            "latexmk" => {
                let Some(rc) = rcs.iter().find(|rc| rc.path == file.path) else { continue };
                if let Some((n, line)) = rc_runs(analysis, rc, &text) {
                    say(&file.path, n, format!("latexmk runs this line: `{}`", quoted(line)));
                }
            }
            // the document's own lines name rules: arara's, or those its configuration here points to
            "arara" => {
                if file.path != main
                    && let Some((line, n)) = first(&|line| line.trim_start().starts_with("paths:"))
                {
                    let message = format!("arara runs the rules this names: `{}`", quoted(line));
                    say(&file.path, n, message);
                }
            }
            "tectonic" => {
                let open = |line: &str| {
                    line.split_once('=')
                        .is_some_and(|(k, v)| k.trim() == "shell_escape" && v.trim().starts_with("true"))
                };
                if let Some((_, n)) = first(&open) {
                    let message = "tectonic lets the document run every program".to_string();
                    say(&file.path, n, message);
                }
            }
            "memoize" => {
                if let Some(n) = crate::plugins::memoize::odd(&text, &analysis.project.root) {
                    let message =
                        "this entry is not one memoize writes, and its tools use it as a file name".to_string();
                    say(&file.path, n, message);
                }
            }
            // a Makefile, a `build.lua`, an xindy style: most projects have one, and nothing runs it unasked
            _ => {}
        }
    }
}

/// The first line of the latexmkrc `rc`, whose text is `text`, that runs something.
fn rc_runs<'a>(analysis: &Analysis, rc: &Latexmkrc, text: &'a str) -> Option<(u32, &'a str)> {
    let options = |s: &Setting| !tex_command(analysis, &format!("latex {}", s.value));
    let set = |n: u32| {
        rc.settings.iter().any(|s| s.line == n && setting_runs(analysis, s))
            || rc.tex_cmds.as_ref().is_some_and(|s| s.line == n && options(s))
    };
    let own: Vec<&str> = text
        .lines()
        .filter_map(|line| {
            line.trim_start().strip_prefix("sub ")?.split(|c: char| c != '_' && !c.is_alphanumeric()).next()
        })
        .collect();
    let mut lines = text.lines().zip(1..);
    lines.find(|(line, n)| set(*n) || perl_runs(analysis, &own, perl_code(line))).map(|(line, n)| (n, line))
}

/// The engine command variables latexmk knows (latexmk(1)), each with the engine it runs.
const COMMANDS: [(&str, Engine); 4] =
    [("pdflatex", Engine::PdfTeX), ("lualatex", Engine::LuaTeX), ("xelatex", Engine::XeTeX), ("latex", Engine::PdfTeX)];

/// The options that let `\write18` through (pdftex(1), `-shell-escape`,
/// `-enable-write18`).
const SHELL_ESCAPE: [&str; 4] = ["-shell-escape", "--shell-escape", "-enable-write18", "--enable-write18"];

impl Latexmkrc {
    fn read(path: &Path) -> Option<Latexmkrc> {
        let text = crate::project::overlay::read_to_string(path).ok()?;
        let mut rc =
            Latexmkrc { path: path.to_path_buf(), settings: Vec::new(), tex_cmds: None, dependencies: Vec::new() };
        let mut pod = false;
        let lines = text.lines().zip(1u32..).filter(|(line, _)| {
            // `=pod` to `=cut` is documentation (perlpod)
            let mark = line.strip_prefix('=').filter(|l| l.starts_with(|c: char| c.is_ascii_alphabetic()));
            let inside = pod || mark.is_some();
            pod = inside && !mark.is_some_and(|m| m.starts_with("cut"));
            !inside
        });
        for (code, line) in lines.flat_map(|(raw, line)| statements(perl_code(raw)).into_iter().map(move |s| (s, line)))
        {
            if let Some(rest) = code.strip_prefix('$')
                && let Some((key, value)) = rest.split_once('=')
                && !key.ends_with(['.', '!', '=', '<', '>'])
            {
                let key = key.trim().to_string();
                rc.settings.push(Setting { line, key, value: perl_value(value) });
            } else if let Some(arguments) = call(code, "set_tex_cmds") {
                let value = arguments.first().cloned().unwrap_or_default();
                rc.tex_cmds = Some(Setting { line, key: "set_tex_cmds".into(), value });
            } else if let Some(arguments) = call(code, "add_cus_dep")
                && let [from, to, ..] = arguments.as_slice()
            {
                rc.dependencies.push(CustomDependency { line, from: extension(from), to: extension(to) });
            }
        }
        Some(rc)
    }

    fn setting(&self, key: &str) -> Option<&Setting> {
        self.settings.iter().rev().find(|s| s.key == key)
    }

    /// The engine command variable `$pdf_mode` selects, and its engine. `None` when
    /// `$pdf_mode` is not set here, leaving the choice to latexmk's command line.
    fn selected(&self) -> Option<(&'static str, Engine)> {
        let mode = self.setting("pdf_mode")?;
        Some(match mode.value.as_str() {
            "1" => COMMANDS[0],
            "4" => COMMANDS[1],
            "5" => COMMANDS[2],
            _ => COMMANDS[3],
        })
    }

    /// The command lines in force for the engines this build may run: the selected one, or
    /// every one the file sets when none is selected.
    fn commands(&self) -> Vec<(&'static str, Option<&Setting>)> {
        match self.selected() {
            Some((name, _)) => vec![(name, self.setting(name))],
            None => COMMANDS.iter().map(|(name, _)| (*name, self.setting(name))).collect(),
        }
    }

    /// Whether the command for `name` lets `\write18` through.
    fn shell_escape(&self, name: &str) -> Option<u32> {
        let allows = |setting: &Setting| setting.value.split_whitespace().any(|word| SHELL_ESCAPE.contains(&word));
        if let Some(setting) = self.setting(name).filter(|s| allows(s)) {
            return Some(setting.line);
        }
        self.tex_cmds.as_ref().filter(|s| allows(s)).map(|s| s.line)
    }

    fn place(&self) -> (&Path, u32) {
        (&self.path, 1)
    }
}

/// A Perl line without its comment.  A `#` inside a quoted string is text.
fn perl_code(line: &str) -> &str {
    let mut quote: Option<char> = None;
    let mut before = ' ';
    for (at, c) in line.char_indices() {
        match (quote, c) {
            (Some(_), _) if before == '\\' => {
                before = ' ';
                continue;
            }
            (None, '\'' | '"') => quote = Some(c),
            (Some(open), _) if c == open => quote = None,
            // `$#list` is the last index of a list
            (None, '#') if before != '$' => return &line[..at],
            _ => {}
        }
        before = c;
    }
    line
}

/// The statements of a Perl line, without the blocks around them: `if (1) { $x = 0; }` holds `$x = 0`.
fn statements(line: &str) -> Vec<&str> {
    let (mut quote, mut escaped) = (None, false);
    // each open brace, whether it is a block's
    let (mut open, mut start, mut out) = (Vec::new(), 0, Vec::new());
    for (at, c) in line.char_indices() {
        let before = &line[start..at];
        let ends = match (quote, c) {
            _ if std::mem::take(&mut escaped) => false,
            (_, '\\') => {
                escaped = true;
                false
            }
            (None, '\'' | '"') => {
                quote = Some(c);
                false
            }
            (Some(q), _) => {
                quote = Some(q).filter(|_| c != q);
                false
            }
            (None, '{') => {
                // `if (…) {`, `else {`, `sub x {`, not `$ENV{` nor `$x = {`
                let word = |b: &str| b.ends_with(' ') && b.trim_end().ends_with(|c: char| c.is_alphanumeric());
                let block = before.trim_end().ends_with(')') || word(before) || before.trim().is_empty();
                open.push(block);
                block
            }
            (None, '}') => open.pop().unwrap_or(true),
            (None, _) => c == ';',
        };
        if ends {
            out.push(before.trim());
            start = at + c.len_utf8();
        }
    }
    out.push(line[start..].trim());
    out.retain(|s| !s.is_empty());
    out
}

/// A file extension as `add_cus_dep` takes it: latexmk drops a leading dot.
fn extension(written: &str) -> String {
    written.trim_start_matches('.').to_string()
}

/// The right-hand side of an assignment, without its quotes and `;`.
fn perl_value(value: &str) -> String {
    let value = value.trim().trim_end_matches(';').trim();
    value.trim_matches(['"', '\'']).trim().to_string()
}

/// The arguments of `name(…)` on one line, unquoted.
fn call(code: &str, name: &str) -> Option<Vec<String>> {
    let rest = code.strip_prefix(name)?.trim_start();
    let inner = rest.strip_prefix('(')?;
    let inner = &inner[..inner.rfind(')')?];
    Some(inner.split(',').map(perl_value).collect())
}

/// The latexmkrc files of the project, read.
fn latexmkrcs(analysis: &Analysis) -> Vec<Latexmkrc> {
    read_all(&analysis.project).collect()
}

fn read_all(project: &crate::project::build_files::Project) -> impl Iterator<Item = Latexmkrc> + '_ {
    project.files.iter().filter(|file| file.tool == "latexmk").filter_map(|file| Latexmkrc::read(&file.path))
}

/// One `% arara:` directive: the rule it runs and its options.
struct Directive {
    line: u32,
    rule: String,
    options: String,
}

fn directives(analysis: &Analysis) -> Vec<Directive> {
    directives_of(&analysis.plugins.magic)
}

fn directives_of(magic: &[crate::plugins::magic::Magic]) -> Vec<Directive> {
    magic
        .iter()
        .filter(|m| m.key == "arara")
        .map(|m| {
            let text = m.value.trim();
            let (rule, options) = match text.split_once(':') {
                Some((rule, options)) => (rule.trim(), options.trim()),
                None => (text, ""),
            };
            Directive { line: m.line as u32, rule: rule.to_string(), options: options.to_string() }
        })
        .collect()
}

impl Directive {
    /// The engine an arara rule runs, when it is one of the engine rules (arara manual:
    /// `pdflatex`, `lualatex`, `xelatex`, `latex`).
    fn engine(&self) -> Option<Engine> {
        COMMANDS.iter().find(|(name, _)| *name == self.rule).map(|(_, engine)| *engine)
    }

    /// `shell: yes` (or `true`, `on`), as arara's YAML reads it.
    fn shell_escape(&self) -> bool {
        let options = self.options.replace(' ', "");
        ["shell:yes", "shell:true", "shell:on"].iter().any(|o| options.contains(o))
    }
}

/// The `\write18` access the build asks for: a latexmkrc engine command with `-shell-escape`,
/// or an arara engine directive with `shell: yes`. `None` when neither says, leaving the default.
pub(crate) fn requested_shell_escape(
    project: &crate::project::build_files::Project,
    magic: &[crate::plugins::magic::Magic],
) -> Option<crate::project::config::ShellEscape> {
    let latexmk = read_all(project).any(|rc| rc.commands().iter().any(|(name, _)| rc.shell_escape(name).is_some()));
    let arara = directives_of(magic).iter().any(|d| d.engine().is_some() && d.shell_escape());
    (latexmk || arara).then_some(crate::project::config::ShellEscape::Full)
}

fn used(analysis: &Analysis, kinds: &[OccKind]) -> bool {
    analysis.facts.occurrences.iter().any(|o| kinds.contains(&o.kind))
}

/// Whether one of `files` has one of `extensions`.
fn any_with<'a>(mut files: impl Iterator<Item = &'a String>, extensions: &[&str]) -> bool {
    files.any(|file| Path::new(file).extension().and_then(|e| e.to_str()).is_some_and(|e| extensions.contains(&e)))
}

/// Whether the document writes lines to a file with one of `extensions`.
fn writes(analysis: &Analysis, extensions: &[&str]) -> bool {
    any_with(analysis.facts.written_files.iter(), extensions)
}

/// Whether the document makes such a file: `\openout` does, without a line in it.
fn makes(analysis: &Analysis, extensions: &[&str]) -> bool {
    writes(analysis, extensions) || any_with(analysis.written.iter().map(|(name, _)| name), extensions)
}

fn file_name(path: &Path) -> String {
    path.file_name().and_then(|n| n.to_str()).unwrap_or_default().to_string()
}

/// The programs a restricted build of this document runs: those the latexmkrc names, else TeX Live's. `None` when
/// nothing can be asked.
pub(super) fn restricted(analysis: &Analysis) -> Option<Vec<String>> {
    let named = latexmkrcs(analysis).iter().find_map(|rc| {
        let set = |key: &str| rc.setting(&format!("ENV{{{key}}}"));
        let list = ["'shell_escape_commands'", "\"shell_escape_commands\"", "shell_escape_commands"];
        list.into_iter().find_map(set).map(|s| s.value.split(',').map(|p| p.trim().to_string()).collect())
    });
    named.or_else(|| super::correctness::restricted_commands(analysis.plugins.provider).map(<[String]>::to_vec))
}

/// What the document hands to the shell.
struct Programs {
    /// Each program, once.
    all: Vec<String>,
    /// Those a restricted build refuses.
    refused: Vec<String>,
    /// Each command is a program and its words, which a restricted build can run once it allows the program.
    plain: bool,
}

/// `None` for a document that runs none.
fn programs(analysis: &Analysis) -> Option<Programs> {
    let commands: Vec<&str> =
        analysis.facts.occurrences.iter().filter(|o| o.kind == OccKind::ShellEscape).map(|o| o.key.as_str()).collect();
    if commands.is_empty() {
        return None;
    }
    let mut all: Vec<String> = Vec::new();
    for program in commands.iter().filter_map(|c| c.split_whitespace().next()) {
        if !all.iter().any(|p| p == program) {
            all.push(program.to_string());
        }
    }
    let allowed = restricted(analysis).unwrap_or_default();
    let refused = all.iter().filter(|p| !allowed.contains(p)).cloned().collect();
    let shell = |c: char| "|&;<>()$`*?~…".contains(c) || crate::engine::tex::is_unknown_char(c);
    Some(Programs { all, refused, plain: !commands.iter().any(|c| c.contains(shell)) })
}

/// `a`, `b` and `c` in code.
fn listed(names: &[String]) -> String {
    let names: Vec<String> = names.iter().map(|n| format!("`{n}`")).collect();
    match names.as_slice() {
        [all @ .., last] if !all.is_empty() => format!("{} and {last}", all.join(", ")),
        names => names.concat(),
    }
}

fn shell_escape_missing(report: &mut Report) {
    let analysis = report.analysis();
    let Some(programs) = programs(analysis) else { return };
    for rc in latexmkrcs(analysis) {
        for (name, setting) in rc.commands() {
            let current = setting.map_or(format!("{name} %O %S"), |s| s.value.clone());
            let off = current.split_whitespace().any(|w| w.trim_start_matches('-') == "no-shell-escape");
            if rc.shell_escape(name).is_some() || (programs.refused.is_empty() && !off) {
                continue;
            }
            let line = setting.map_or(rc.place().1, |s| s.line);
            let (ran, least) = match programs.refused.is_empty() {
                true => (&programs.all, "write `-shell-restricted` for `-no-shell-escape`".to_string()),
                false if programs.plain => {
                    let list = format!("$ENV{{'shell_escape_commands'}} = '{}';", programs.all.join(",")); // not prose
                    (&programs.refused, format!("`{list}` allows these alone, `-shell-escape` any program"))
                }
                false => (
                    &programs.refused,
                    "only `-shell-escape` runs these commands, and it lets the document run any program".to_string(),
                ),
            };
            report.add_in(
                &rc.path,
                line,
                &format!("${name}"),
                format!("the document runs {}, but `${name}` is `{current}`", listed(ran)),
                Some(least),
            );
        }
    }
    let main = analysis.file_name(analysis.main_file).to_string();
    for directive in directives(analysis) {
        if directive.engine().is_some() && !directive.shell_escape() && !programs.refused.is_empty() {
            report.add_in(
                Path::new(&main),
                directive.line,
                &directive.rule,
                format!(
                    "the document runs {}, but `% arara: {}` has no `shell: yes`",
                    listed(&programs.refused),
                    directive.rule
                ),
                Some(format!("`% arara: {}: {{ shell: yes }}` allows it, and any other program", directive.rule)),
            );
        }
    }
}

/// `command` with `option` added right after the program name.
fn with_option(command: &str, option: &str) -> String {
    match command.split_once(' ') {
        Some((program, rest)) => format!("{program} {option} {rest}"),
        None => format!("{command} {option}"),
    }
}

fn shell_escape_unneeded(report: &mut Report) {
    report.absent("needed");
    let analysis = report.analysis();
    // A run that did not read the packages cannot say that none of them calls the shell.
    if !analysis.settings.load.packages {
        return;
    }
    let why = match programs(analysis) {
        None => "the document never runs one".to_string(),
        Some(p) if p.refused.is_empty() => {
            format!("the document runs only {}, which every build allows", listed(&p.all))
        }
        Some(_) => return,
    };
    for rc in latexmkrcs(analysis) {
        let mut lines: Vec<u32> = rc.commands().into_iter().filter_map(|(name, _)| rc.shell_escape(name)).collect();
        lines.sort_unstable();
        lines.dedup();
        for line in lines {
            report.add_in(
                &rc.path,
                line,
                "-shell-escape",
                format!("the build lets the document run any program, and {why}"),
                Some("remove -shell-escape".into()),
            );
        }
    }
    let main = analysis.file_name(analysis.main_file).to_string();
    for directive in directives(analysis) {
        if directive.engine().is_some() && directive.shell_escape() {
            report.add_in(
                Path::new(&main),
                directive.line,
                &directive.rule,
                format!("`shell: yes` lets the document run any program, and {why}"),
                Some(format!("% arara: {}", directive.rule)),
            );
        }
    }
}

/// The engines whose own primitives the document runs: one that
/// calls `\directlua` needs LuaTeX whatever it was compiled with.
fn engines_needed(analysis: &Analysis) -> Vec<(Engine, String)> {
    let mut it = Interner::default();
    let tables: Vec<(Engine, crate::fixed::HashMap<crate::engine::tex::Sym, crate::engine::tex::Meaning>)> =
        [Engine::PdfTeX, Engine::LuaTeX, Engine::XeTeX]
            .into_iter()
            .map(|engine| (engine, crate::engine::builtins::initial_meanings(&mut it, engine)))
            .collect();
    let mut out: Vec<(Engine, String)> = Vec::new();
    for expansion in &analysis.facts.expansions {
        // one the run's engine has is needed too, where the document's own text asks for no engine before it
        let at = expansion.span;
        let tested = |c: &crate::analysis::facts::Conditional| {
            let place = |s: Span| (s.line, s.col);
            c.at.file == at.file && place(c.at) <= place(at) && c.fi.is_none_or(|fi| place(at) <= place(fi))
        };
        let runs = expansion.meaning == crate::analysis::facts::MeaningKind::Primitive
            && analysis.project_file(at.file)
            && !analysis.facts.conditionals.iter().any(tested);
        if !(expansion.meaning.undefined() || runs) {
            continue;
        }
        let name = analysis.interner.name(expansion.name);
        let Some(sym) = it.lookup(name) else { continue };
        let having: Vec<Engine> =
            tables.iter().filter(|(_, table)| table.contains_key(&sym)).map(|(e, _)| *e).collect();
        if having.len() == 1 && !out.iter().any(|(_, n)| n == name) {
            out.push((having[0], name.to_string()));
        }
    }
    out
}

fn program_engine(program: &str) -> Option<Engine> {
    let program = program.trim().to_ascii_lowercase();
    COMMANDS
        .iter()
        .chain(&[("pdftex", Engine::PdfTeX), ("luatex", Engine::LuaTeX), ("xetex", Engine::XeTeX)])
        .find(|(name, _)| *name == program)
        .map(|(_, engine)| *engine)
}

fn engine_mismatch(report: &mut Report) {
    let analysis = report.analysis();
    let rcs = latexmkrcs(analysis);
    let arara: Vec<Directive> = directives(analysis).into_iter().filter(|d| d.engine().is_some()).collect();
    if rcs.is_empty() && arara.is_empty() {
        return;
    }
    let named = analysis
        .plugins
        .magic
        .iter()
        .find(|m| m.key.eq_ignore_ascii_case("TeX program"))
        .and_then(|m| program_engine(&m.value).map(|engine| (engine, m.value.trim().to_string())));
    let needed = engines_needed(analysis);
    let pdfoutput = analysis.interner.lookup("pdfoutput").and_then(|sym| {
        let site = analysis.graph.vertices.iter().rev().find(|v| {
            v.name == sym
                && v.span.file == analysis.main_file
                && v.tag == crate::analysis::graph::VertexTag::VariableDefinition
        })?;
        Some((analysis.env.value(sym).as_int()?, site.span.line))
    });
    let main = analysis.file_name(analysis.main_file).to_string();
    let mut builds: Vec<(PathBuf, u32, String, Engine, bool)> = Vec::new();
    for rc in &rcs {
        if let (Some(mode), Some((name, engine))) = (rc.setting("pdf_mode"), rc.selected()) {
            builds.push((rc.path.clone(), mode.line, format!("$pdf_mode = {}", mode.value), engine, name != "latex"));
        }
    }
    for directive in &arara {
        let engine = directive.engine().unwrap_or(Engine::PdfTeX);
        builds.push((
            PathBuf::from(&main),
            directive.line,
            format!("% arara: {}", directive.rule),
            engine,
            directive.rule != "latex",
        ));
    }
    for (path, line, what, engine, pdf) in builds {
        if let Some((wanted, program)) = &named
            && *wanted != engine
        {
            report.add_in(
                &path,
                line,
                what.as_str(),
                format!("`{what}` runs {}, but the document asks for `{program}`", engine.as_str()),
                None,
            );
        }
        for (wanted, name) in needed.iter().filter(|(wanted, _)| *wanted != engine) {
            report.add_in(
                &path,
                line,
                what.as_str(),
                format!(
                    "`{what}` runs {}, but the document uses \\{name}, which only {} has",
                    engine.as_str(),
                    wanted.as_str()
                ),
                None,
            );
        }
        if engine == Engine::PdfTeX
            && let Some((value, at)) = pdfoutput
            && (value > 0) != pdf
        {
            report.add_in(
                &path,
                line,
                what.as_str(),
                format!(
                    "`{what}` waits for a {}, but line {at} of the document sets `\\pdfoutput`={value}",
                    if pdf { "PDF" } else { "DVI file" }
                ),
                None,
            );
        }
    }
}

fn has_bibliography(analysis: &Analysis) -> bool {
    used(analysis, &[OccKind::Bibliography, OccKind::BibItem, OccKind::Cite])
}

fn bibliography_disabled(report: &mut Report) {
    let analysis = report.analysis();
    if !has_bibliography(analysis) {
        return;
    }
    for rc in latexmkrcs(analysis) {
        if let Some(setting) = rc.setting("bibtex_use").filter(|s| s.value.parse::<f64>() == Ok(0.0)) {
            report.add_in(
                &rc.path,
                setting.line,
                "$bibtex_use",
                "the document has a bibliography, but `$bibtex_use = 0` never builds it".into(),
                Some("remove `$bibtex_use = 0;`".into()),
            );
        }
    }
}

fn bibliography_unneeded(report: &mut Report) {
    report.absent("needed");
    let analysis = report.analysis();
    if used(analysis, &[OccKind::Bibliography]) || !analysis.settings.load.packages {
        return;
    }
    for rc in latexmkrcs(analysis) {
        for key in ["bibtex_use", "bibtex", "biber"] {
            let Some(setting) = rc.setting(key) else { continue };
            if key == "bibtex_use" && setting.value.parse::<f64>() == Ok(0.0) {
                continue;
            }
            report.add_in(
                &rc.path,
                setting.line,
                &format!("${key}"),
                format!("`${key}` is set, but the document names no bibliography database"),
                Some(format!("remove `${key}`")),
            );
        }
    }
}

fn missing_custom_dependency(report: &mut Report) {
    let analysis = report.analysis();
    // bib2gls writes the file the run looks for from the `.aux` (bib2gls manual, "Build Process")
    let wanted = [
        (writes(analysis, crate::plugins::tool::Tool::Makeglossaries.consumes()), "glo", "gls", "makeglossaries"),
        (any_with(analysis.facts.absent.iter(), &["glstex"]), "aux", "glstex", "run_bib2gls"),
    ];
    let Some((_, from, to, by)) = wanted.into_iter().find(|w| w.0) else { return };
    for rc in latexmkrcs(analysis) {
        // another program may make the same file from another one
        if rc.dependencies.iter().any(|d| d.from == from || d.to == to) {
            continue;
        }
        let (path, line) = rc.place();
        report.add_in(
            path,
            line,
            "add_cus_dep",
            format!("the document has a glossary, but {} gives latexmk no rule to build it", file_name(path)),
            Some(format!("add_cus_dep('{from}', '{to}', 0, '{by}');")), // not prose
        );
    }
}

fn unused_custom_dependency(report: &mut Report) {
    report.absent("used");
    let analysis = report.analysis();
    if !analysis.settings.load.packages {
        return;
    }
    for rc in latexmkrcs(analysis) {
        let directory = crate::project::paths::dir_of(&rc.path);
        for dependency in &rc.dependencies {
            if makes(analysis, &[&dependency.from]) || has_extension(&directory, &dependency.from) {
                continue;
            }
            report.add_in(
                &rc.path,
                dependency.line,
                "add_cus_dep",
                format!(
                    "the rule from .{} to .{} never runs: the document writes no .{} file, and none is here",
                    dependency.from, dependency.to, dependency.from
                ),
                Some("remove the rule".into()),
            );
        }
    }
}

/// Whether a file with extension `extension` is in `directory` or below it.
fn has_extension(directory: &Path, extension: &str) -> bool {
    let wanted = std::ffi::OsStr::new(extension);
    let mut stack = vec![directory.to_path_buf()];
    let mut seen = 0usize;
    // A project directory, not the file system: a bound keeps a latexmkrc in a home
    // directory from walking all of it.
    const MAX_ENTRIES: usize = 10_000;
    while let Some(dir) = stack.pop() {
        for path in crate::project::overlay::names(&dir) {
            #[allow(clippy::disallowed_methods)] // The listing that named it was noted
            let folder = path.is_dir();
            seen += 1;
            if seen > MAX_ENTRIES {
                return true;
            }
            if folder {
                stack.push(path);
            } else if path.extension() == Some(wanted) {
                return true;
            }
        }
    }
    false
}

fn command_placeholders(report: &mut Report) {
    let analysis = report.analysis();
    for rc in latexmkrcs(analysis) {
        for (name, _) in COMMANDS {
            let Some(setting) = rc.setting(name) else { continue };
            // latexmk runs an internal command, not a program, for these.
            if setting.value.starts_with("internal ") || setting.value.is_empty() {
                continue;
            }
            let missing: Vec<&str> = ["%O", "%S"].into_iter().filter(|p| !setting.value.contains(p)).collect();
            if missing.is_empty() {
                continue;
            }
            report.add_in(
                &rc.path,
                setting.line,
                &format!("${name}"),
                format!("`${name}` has no {}", missing.join(" and ")),
                Some(format!("${name} = '{} {}';", setting.value, missing.join(" "))), // not prose
            );
        }
    }
}

fn engine_options(report: &mut Report) {
    let analysis = report.analysis();
    for rc in latexmkrcs(analysis) {
        for (name, setting) in rc.commands() {
            let Some(setting) = setting else { continue };
            // `-synctex=0` turns it off
            let off = |w: &str| w.trim_start_matches('-') == "synctex=0";
            let words: Vec<&str> = setting.value.split_whitespace().filter(|w| !off(w)).collect();
            let has = |prefixes: &[&str]| {
                words.iter().any(|w| {
                    prefixes.iter().any(|p| w.trim_start_matches('-') == p.trim_start_matches('-') || w.starts_with(p))
                })
            };
            let mut missing = Vec::new();
            if !has(&["-file-line-error"]) {
                missing.push("-file-line-error");
            }
            if !has(&["-synctex", "--synctex"]) {
                missing.push("-synctex=1");
            }
            if missing.is_empty() {
                continue;
            }
            let mut suggestion = words.join(" ");
            for option in &missing {
                suggestion = with_option(&suggestion, option);
            }
            report.add_in(
                &rc.path,
                setting.line,
                &format!("${name}"),
                format!("`${name}` could also pass {}", missing.join(" and ")),
                Some(format!("${name} = '{suggestion}';")), // not prose
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_latexmkrc_is_read_without_perl() {
        let dir = std::env::temp_dir().join("satex-lint-build-rc");
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("latexmkrc");
        std::fs::write(
            &path,
            "# a comment\n$pdf_mode = 4; # lualatex\n$lualatex = \"lualatex -shell-escape %O %S\";\n\
             add_cus_dep('glo', 'gls', 0, 'makeglossaries');\nset_tex_cmds('-synctex=1 %O %S');\n",
        )
        .unwrap();
        let rc = Latexmkrc::read(&path).unwrap();
        assert_eq!(rc.selected().map(|(n, _)| n), Some("lualatex"));
        assert_eq!(rc.setting("lualatex").map(|s| s.line), Some(3));
        assert_eq!(rc.shell_escape("lualatex"), Some(3));
        assert_eq!(rc.dependencies.len(), 1);
        assert_eq!((rc.dependencies[0].from.as_str(), rc.dependencies[0].to.as_str()), ("glo", "gls"));
        assert_eq!(rc.tex_cmds.as_ref().map(|s| s.value.as_str()), Some("-synctex=1 %O %S"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_perl_line_holds_each_of_its_statements() {
        assert_eq!(statements("$a = 1; $b = 'x;y';"), ["$a = 1", "$b = 'x;y'"]);
        assert_eq!(statements("if (1) { $a = 0; } else { $a = 1; }"), ["if (1)", "$a = 0", "else", "$a = 1"]);
        assert_eq!(statements("$ENV{'X'} = { a => 1 };"), ["$ENV{'X'} = { a => 1 }"]);
    }
}
