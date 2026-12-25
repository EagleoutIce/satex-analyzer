//! What a run reads outside its project and writes for another program to run. Both follow the files the run
//! opened, whatever command, macro or package named them: a text search finds a spelling only.

use std::path::{Path, PathBuf};

use crate::analysis::machine::{Analysis, Machine};
use crate::engine::builtins::OccKind;
use crate::engine::tex::Span;
use crate::linter::fix::{Applicability, Edit, Fix, Pos};
use crate::linter::{Category, Ref, Report, Rule, Severity, Source};
use crate::project::config::Engine;
use crate::project::paths::{dir_of, within};
use crate::queries::query::Record;

pub static RULES: &[Rule] = &[
    Rule {
        code: "foreign-read",
        since: "0.2.8",
        category: Category::Security,
        severity: Severity::Warning,
        summary: "reads a file outside the project",
        explanation: "\
TeX reads any file you can read: `openin_any` in `texmf.cnf` is `a`, for all, by
default.  So `\\openin`, `\\input` or `\\verbatiminput` of a document somebody sent
you can put `~/.ssh/config` or `/etc/passwd` into the PDF you send back.  The run
opened a file that is neither in the project nor in the TeX installation, and whose
name is not that of a TeX file, a bibliography, an image or a data table
(`lints.foreign-read.kinds`).  The document also does not build elsewhere.

The finding says so where the run set the file's text on the page.

Fix by copying the file into the project, or by removing the command.  Do not pass on
the PDF of a stranger's document with this finding before you have read it.  Build
documents you do not trust with `openin_any=p`, which keeps TeX in the project.",
        references: &[Ref { source: Source::TeXWeb, at: "§ 1275" }, Ref { source: Source::TexLive, at: "openin_any" }],
        fixes: &[],
        engines: &[],
        run: foreign_read,
    },
    Rule {
        code: "runnable-write",
        since: "0.2.8",
        category: Category::Security,
        severity: Severity::Warning,
        summary: "writes code or outside the project",
        explanation: "\
TeX writes files in the project without shell escape, and Lua also moves and removes
them.  Reported is a document that writes

- a file some program runs as code: `latexmk` runs `.latexmkrc` as Perl, `make` runs a
  `Makefile`, a shell its scripts.  So a document can wait for the next build to run a
  program.  The names and endings are `lints.runnable-write.names` and
  `lints.runnable-write.endings`.
- a file outside the project, or a hidden one, such as `../.bashrc`.
- over its own main file, a package or a class of the project.

TeX Live refuses the hidden and outside names (`openout_any=p`), other systems and
`-shell-escape` with LuaTeX do not.  A name without an ending gets `.tex` from
`\\openout`, so `\\openout\\f=Makefile` writes `Makefile.tex`, which nothing runs.

Fix by removing the command, or by shipping the script as a file of the project.",
        references: &[
            Ref { source: Source::TeXWeb, at: "§ 1374" },
            Ref { source: Source::Latexmk, at: "CONFIGURATION/INITIALIZATION (RC) FILES" },
            Ref { source: Source::TexLive, at: "openout_any" },
        ],
        fixes: &[],
        engines: &[],
        run: runnable_write,
    },
    Rule {
        code: "hidden-characters",
        since: "0.2.11",
        category: Category::Security,
        severity: Severity::Warning,
        summary: "characters that hide what the text says",
        explanation: "\
Some Unicode characters are not seen but change what is.  A direction override (U+202E)
or an embedding that its line never closes makes an editor show the rest of the line in
another order than TeX reads it, so a harmless looking line can hold a command.  A
character without width (U+200B) in a file name or a link makes two names look alike.
Embeddings and isolates that are closed on their line, as Arabic and Hebrew text has
them, are fine, and so is a character without width in running text.

Fix by deleting the character.",
        references: &[],
        fixes: &[],
        engines: &[],
        run: hidden_characters,
    },
    Rule {
        code: "write-without-open",
        since: "0.2.11",
        category: Category::Correctness,
        severity: Severity::Warning,
        summary: "text written to a stream no file is open on",
        explanation: "\
`\\newwrite\\notes` only gives a stream its number.  Without
`\\immediate\\openout\\notes=notes.txt` before it, `\\immediate\\write\\notes{…}` goes to
the terminal and the log, and no file has the text (tex.web § 1370).  The same holds
after `\\closeout`.

Reported is a stream the document allocates itself.  `\\write-1`, `\\write16` and
`\\typeout` mean the terminal and are fine.

Fix by opening the stream first, or by writing with `\\typeout`.",
        references: &[Ref { source: Source::TeXWeb, at: "§ 1370" }],
        fixes: &[],
        engines: &[],
        run: write_without_open,
    },
    Rule {
        code: "unread-lua",
        since: "0.2.11",
        category: Category::Security,
        severity: Severity::Info,
        summary: "Lua that satex cannot judge",
        explanation: "\
satex runs the document's Lua to see what it does.  Two things it does not see.  A
function handed to a callback (`luatexbase.add_to_callback`) runs later, when TeX ships a
page or ends the run.  A call of the `socket` library talks to another machine: a
warning, as LuaTeX has that library only with `-shell-escape` (or `--socket`).

Fix by reading the function if you did not write the document.",
        references: &[Ref { source: Source::Luatex, at: "Callbacks" }],
        fixes: &[],
        engines: &[Engine::LuaTeX],
        run: unread_lua,
    },
    Rule {
        code: "lua-comment-eats-code",
        since: "0.2.11",
        category: Category::Correctness,
        severity: Severity::Warning,
        summary: "Lua comment that hides the lines after it",
        explanation: "\
TeX reads the argument of `\\directlua` first and makes a space of each line end.
Lua then gets one line, and a `--` comment runs to the end of the whole chunk:

    \\directlua{
      -- the sum
      tex.sprint(3 + 4)
    }

sets nothing and gives no error.  Right is `--[[ the sum ]]`, or a TeX comment with
`%`.  The `luacode` environment of the luacode package keeps the line ends, and there
`--` is fine.",
        references: &[Ref { source: Source::Luatex, at: "directlua" }],
        fixes: &[Applicability::Unsafe],
        engines: &[Engine::LuaTeX],
        run: lua_comment_eats_code,
    },
];

/// Where a `--` comment starts in `line`, outside a string. `None` for one in `--[[ ]]` or a long string before it.
fn line_comment(line: &str) -> Option<usize> {
    let (mut quote, mut escaped) = (None, false);
    for (i, c) in line.char_indices() {
        match quote {
            Some(_) if escaped => escaped = false,
            Some(_) if c == '\\' => escaped = true,
            Some(q) => quote = quote.filter(|_| c != q),
            None if line[i..].starts_with("--") => return (!line[i..].starts_with("--[")).then_some(i),
            None if line[i..].starts_with("[[") || line[i..].starts_with("[=") => return None,
            None => quote = Some(c).filter(|c| matches!(c, '"' | '\'')),
        }
    }
    None
}

/// A chunk whose text has no line end after its comment, where the source has more lines.
fn lua_comment_eats_code(report: &mut Report) {
    let analysis = report.analysis();
    let mut seen = std::collections::BTreeSet::new();
    for o in analysis.facts.occurrences.iter().filter(|o| o.kind == OccKind::Lua) {
        if !report.index().own(o.span.file)
            || !line_comment(&o.key).is_some_and(|at| !o.key[at..].contains('\n'))
            || !seen.insert(o.span)
        {
            continue;
        }
        let Some((path, text, mut scan, cs)) = report.edits().command(o.span) else { continue };
        if scan.name(&cs) != Some("directlua") {
            continue;
        }
        let Some(group) = scan.group() else { continue };
        let Some(source) = text.slice(group.inner_start, group.inner_end) else { continue };
        let mut lines = source.lines().enumerate();
        let Some((k, line, at)) = lines.find_map(|(k, line)| Some((k, line, line_comment(line)?))) else { continue };
        if !lines.any(|(_, l)| !l.trim().is_empty() && !l.trim().starts_with('%') && !l.trim().starts_with("--")) {
            continue;
        }
        let col = line[..at].chars().count() as u32 + if k == 0 { group.inner_start.col } else { 1 };
        let start = Pos::new(group.inner_start.line + k as u32, col);
        let comment = line[at..].trim_end();
        let end = Pos::new(start.line, col + comment.chars().count() as u32);
        // What TeX reads in the comment (`%`, a brace) stays as it is.
        let plain = !comment.contains(['%', '{', '}', ']', '\\', '#']);
        let replacement = format!("--[[{} ]]", &comment[2..]);
        let edits = plain.then(|| vec![Edit { path: path.clone(), start, end, replacement }]);
        report.add_fix(
            Span::new(o.span.file, start.line, start.col),
            "",
            "this comment hides the Lua lines after it: TeX makes a space of each line end".to_string(),
            Fix::new("write it as `--[[ … ]]`", Applicability::Unsafe, edits),
        );
    }
}

/// A write the run sent to the terminal, whose stream is a name the document defines.
fn write_without_open(report: &mut Report) {
    let analysis = report.analysis();
    let mut seen = std::collections::BTreeSet::new();
    for o in analysis.facts.occurrences.iter().filter(|o| o.kind == OccKind::Message && o.certain) {
        let number = o.detail.as_deref().and_then(|d| d.strip_prefix("stream ")?.parse::<i64>().ok());
        if !number.is_some_and(|n| (0..=15).contains(&n)) || !report.index().own(o.span.file) || !seen.insert(o.span) {
            continue;
        }
        let Some((_, _, mut scan, cs)) = report.edits().command(o.span) else { continue };
        if scan.name(&cs) != Some("write") {
            continue;
        }
        let Some(stream) = scan.advance().and_then(|t| scan.name(&t).map(str::to_string)) else { continue };
        let sym = analysis.interner.lookup(&stream);
        if !analysis.facts.defs.iter().any(|d| Some(d.name) == sym && report.index().own(d.span.file)) {
            continue;
        }
        let message = format!("no file is open on `\\{stream}`: the text goes to the terminal and the log");
        let help = format!("open it first: `\\immediate\\openout\\{stream}=⟨file⟩`");
        report.add(o.span, &stream, message, Some(help));
    }
}

/// What the document's own Lua hands on or does that satex does not follow. A package's callbacks are its business.
fn unread_lua(report: &mut Report) {
    let analysis = report.analysis();
    for o in analysis.facts.occurrences.iter().filter(|o| o.kind == OccKind::Lua) {
        let (at, via) = report.site(o);
        if !report.index().own(o.span.file) {
            continue;
        }
        let (severity, message) = match o.detail.as_deref() {
            Some("callback") => {
                (Severity::Info, format!("Lua sets the callback `{}`, a function satex does not run", o.key))
            }
            Some("socket") => {
                (Severity::Warning, format!("Lua calls `socket.{}`, which talks to other machines", o.key))
            }
            _ => continue,
        };
        let help = Some("read what it does if you did not write it".to_string());
        report.add_as(severity, at, &o.key, message + &via.unwrap_or_default(), help);
    }
}

/// Whether `c` has no width and joins nothing, so a name with it looks like one without.
fn unseen(c: char) -> bool {
    matches!(c, '\u{200B}' | '\u{2060}'..='\u{2064}' | '\u{FEFF}' | '\u{E0000}'..='\u{E007F}')
}

/// Where `line` stops reading in the order it is written (Unicode Annex 9): an override, or an embedding or isolate the
/// line does not close.
fn reordered(line: &str) -> Option<(usize, char)> {
    if line.is_ascii() {
        return None;
    }
    let mut open: Vec<(usize, char)> = Vec::new();
    for (at, c) in line.chars().enumerate() {
        match c {
            '\u{202D}' | '\u{202E}' => return Some((at, c)),
            '\u{202A}' | '\u{202B}' | '\u{2066}'..='\u{2068}' => open.push((at, c)),
            '\u{202C}' | '\u{2069}' => drop(open.pop()),
            _ => {}
        }
    }
    open.first().copied()
}

fn hidden_characters(report: &mut Report) {
    let analysis = report.analysis();
    let code = |c: char| format!("U+{:04X}", u32::from(c));
    let help = || Some("delete the character".to_string());
    let index = report.index();
    for file in (0..analysis.files.len() as crate::engine::tex::FileId).filter(|&f| index.own(f)) {
        let Some((_, text)) = report.edits().text(file) else { continue };
        let lines = text.body().lines().zip(1..).filter_map(|(line, n)| Some((n, reordered(line)?)));
        for (line, (at, c)) in lines {
            let message = format!("{} makes the rest of the line read in another order than TeX does", code(c));
            report.add(Span { file, line, col: at as u32 + 1 }, &code(c), message, help());
        }
    }
    let hidden = |name: &str| {
        name.chars().find(|&c| unseen(c) || matches!(c, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}'))
    };
    let mut found: Vec<(Span, char, &str)> = Vec::new();
    for name in analysis.facts.loads.iter().map(|l| &l.name).chain(&analysis.facts.absent) {
        // an 8-bit engine reads the name byte by byte
        let name = crate::engine::source::as_written(name);
        let Some(c) = hidden(&name) else { continue };
        let span = named_at(report, Path::new(&*name));
        if !found.iter().any(|f| f.0 == span) {
            found.push((span, c, "file name"));
        }
    }
    found.extend(
        super::links::addresses(report).into_iter().filter_map(|(span, link)| Some((span, hidden(&link)?, "link"))),
    );
    for (span, c, what) in found {
        report.add(span, &code(c), format!("the {what} holds {}, which nobody sees", code(c)), help());
    }
}

/// Where the document's own files write the name of `file`, else the main file's start: a macro or a package may
/// build the name.
fn named_at(report: &Report, file: &Path) -> Span {
    let analysis = report.analysis();
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    let stem = file.file_stem().unwrap_or_default().to_string_lossy();
    typed_at(report, &[&name, &stem]).unwrap_or(Span { file: analysis.main_file, line: 1, col: 1 })
}

/// The first place in the document's own files of the first of `words` they hold, an argument before running text.
fn typed_at(report: &Report, words: &[&str]) -> Option<Span> {
    let own = (0..report.analysis().files.len() as crate::engine::tex::FileId).filter(|&f| report.index.own(f));
    let texts: Vec<_> = own.filter_map(|f| Some((f, report.edits().text(f)?.1))).collect();
    // a brace on its line and no blank between: a name in an argument
    let argument = |body: &str, at: usize| {
        let open = body[..at].rfind(['{', '}', ' ', '\t', '\n']);
        open.is_some_and(|open| body[open..].starts_with('{'))
    };
    let first = |word: &str, wanted: &dyn Fn(&str, usize) -> bool| {
        texts.iter().find_map(|(file, text)| {
            let (at, _) = text.body().match_indices(word).find(|(at, _)| wanted(text.body(), *at))?;
            let at = text.pos(at);
            Some(Span { file: *file, line: at.line, col: at.col })
        })
    };
    let words = || words.iter().filter(|w| !w.is_empty());
    words().find_map(|w| first(w, &argument)).or_else(|| words().find_map(|w| first(w, &|_, _| true)))
}

fn ending(file: &Path) -> String {
    file.extension().unwrap_or_default().to_string_lossy().to_lowercase()
}

/// The folder of the main file, links resolved.
fn home(analysis: &Analysis) -> Option<PathBuf> {
    let main = analysis.files.get(analysis.main_file as usize)?;
    Some(dir_of(&Path::new(&main.path).canonicalize().ok()?).to_path_buf())
}

/// The files the run opened that neither the project nor the installation holds.
fn foreign(analysis: &Analysis) -> Vec<PathBuf> {
    let real = |p: &Path| p.canonicalize().ok();
    let Some(home) = home(analysis) else { return Vec::new() };
    let mut homes: Vec<PathBuf> = analysis.distribution.roots.iter().filter_map(|r| real(r)).collect();
    homes.push(home);
    let opened = analysis.files.iter().map(|f| f.path.as_str()).chain(analysis.facts.found.iter().map(String::as_str));
    let opened: std::collections::BTreeSet<PathBuf> =
        opened.filter_map(|p| real(Path::new(p))).filter(|p| crate::project::overlay::is_file(p)).collect();
    opened.into_iter().filter(|p| !homes.iter().any(|home| within(home, p))).collect()
}

/// [`foreign`] files of no kind that projects share: what `foreign-read` reports.
fn unshared(analysis: &Analysis) -> Vec<PathBuf> {
    let kinds = &analysis.settings.lints.foreign_read.kinds;
    foreign(analysis).into_iter().filter(|file| !kinds.contains(&ending(file))).collect()
}

/// Leaves out what the findings quote where the run read a file that is not the project's to show. A lint goes into
/// logs and annotations others read, and a document can put such a file into a message by any macro
/// (`\csname` of a line it read), so no word is trusted: a finding keeps its rule, its place and the rule's summary.
/// A file of the project's repository is the project's.
pub(crate) fn withhold(analysis: &Analysis, records: &mut Vec<Record>) {
    let mut files = unshared(analysis);
    if files.is_empty() {
        return;
    }
    files.retain(|file| !crate::project::paths::of_project(analysis.main_path(), file));
    let Some(first) = files.first() else { return };
    let note = format!("not quoted: `{}` outside the project was read", first.display());
    let theirs = |r: &Record| {
        let path = r.get("path").and_then(|p| Path::new(p.as_str()?).canonicalize().ok());
        path.is_some_and(|p| files.contains(&p))
    };
    records.retain(|r| !theirs(r));
    for record in records {
        let code = record.get("code").and_then(|c| c.as_str()).unwrap_or_default();
        let Some(rule) = crate::linter::explanation(code).filter(|r| !std::ptr::eq(*r, &RULES[0])) else { continue };
        record.insert("message".into(), format!("{} ({note})", rule.summary).into());
        record.insert("name".into(), "".into());
        record.insert("fix".into(), serde_json::Value::Null);
        ["edits", "applicability", "alternatives", "related"].iter().for_each(|k| _ = record.remove(*k));
    }
}

/// The files with characters on the page.
fn typeset(analysis: &Analysis) -> std::collections::HashSet<PathBuf> {
    let files: std::collections::HashSet<_> = analysis.facts.text.at.iter().map(|s| s.span.file).collect();
    let path = |f| Path::new(analysis.file_name(f)).canonicalize().ok();
    files.into_iter().filter_map(path).collect()
}

fn foreign_read(report: &mut Report) {
    let analysis = report.analysis();
    let foreign = unshared(analysis);
    if foreign.is_empty() {
        return;
    }
    let typeset = typeset(analysis);
    for file in foreign {
        let (span, shown) = (named_at(report, &file), file.display().to_string());
        let then = if typeset.contains(&file) { ", and puts its text into the PDF" } else { "" };
        let message = format!("reads `{shown}`, which is outside the project and the TeX installation{then}");
        report.add(span, &shown, message, Some("copy it into the project, or remove the command".into()));
    }
}

/// What the run does to a file: the verb, its name as the engine makes it, and the call where one is known.
struct Change {
    verb: &'static str,
    name: String,
    at: Option<Span>,
}

/// Every file the run writes, moves or removes, each once.
fn changes(report: &Report) -> Vec<Change> {
    let analysis = report.analysis();
    let mut out: Vec<Change> = Vec::new();
    let mut add = |verb, name: String, at| {
        let same = |c: &Change| c.verb == verb && c.name == name;
        if !name.starts_with('|') && !name.contains('…') && !out.iter().any(same) {
            out.push(Change { verb, name, at });
        }
    };
    for o in analysis.facts.occurrences.iter().filter(|o| o.kind == OccKind::Lua) {
        let verb = match o.detail.as_deref() {
            Some("os.remove" | "lfs.rmdir") => "removes",
            Some("latelua") | None => continue,
            Some(what) if crate::plugins::lua::UNREAD.contains(&what) => continue,
            Some(_) => "writes",
        };
        add(verb, o.key.clone(), Some(report.site(o).0).filter(|at| report.index().own(at.file)));
    }
    let opened = analysis.facts.written_files.iter().map(|name| Machine::output_name(name));
    for name in opened.chain(analysis.written.iter().map(|(name, _)| name.clone())) {
        if !out.iter().any(|c| c.name == name) && !name.starts_with('|') {
            out.push(Change { verb: "writes", name, at: None });
        }
    }
    out
}

/// `path` with its folder's links resolved, `..` by name where the folder is not there.
fn resolved(path: &Path) -> PathBuf {
    let folder = dir_of(path).canonicalize().ok();
    folder.zip(path.file_name()).map_or_else(|| path.to_path_buf(), |(dir, name)| dir.join(name))
}

fn runnable_write(report: &mut Report) {
    let analysis = report.analysis();
    let runs = &analysis.settings.lints.runnable_write;
    let Some(home) = home(analysis) else { return };
    let roots: Vec<PathBuf> = analysis.distribution.roots.iter().filter_map(|r| r.canonicalize().ok()).collect();
    // The project's own code: a run writes its data anew each time, never the files it is made of.
    let main = |f: &crate::analysis::machine::FileInfo| f.path == analysis.file_name(analysis.main_file);
    let sources = analysis.files.iter().filter(|f| main(f) || (f.kind.is_package() && !f.built));
    let sources: Vec<PathBuf> = sources.filter_map(|f| Path::new(&f.path).canonicalize().ok()).collect();
    for Change { verb, name, at } in changes(report) {
        let file = Path::new(&name);
        let base = file.file_name().unwrap_or_default().to_string_lossy();
        let path = resolved(&home.join(file));
        // a package's Lua keeps caches in the installation's own folders
        if at.is_none() && roots.iter().any(|r| within(r, &path)) {
            continue;
        }
        let what = if !within(&home, &path) {
            "which is outside the project"
        } else if sources.contains(&path) {
            "which is a source of the project"
        } else if verb == "writes" && (runs.names.contains(&base.to_string()) || runs.endings.contains(&ending(file))) {
            "which programs run as code"
        } else if base.starts_with('.') {
            "which is a hidden file"
        } else {
            continue;
        };
        let help = match verb {
            "writes" => "remove the command, or ship the file with the project",
            _ => "remove the command",
        };
        let span = at.unwrap_or_else(|| named_at(report, file));
        report.add(span, &base, format!("{verb} `{}`, {what}", file.display()), Some(help.into()));
    }
}
