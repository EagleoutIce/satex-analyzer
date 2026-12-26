//! Chktex warnings about the source a reader writes, not about what the document sets.
//! Each rule checks itself against the run: a bracket in math is not structure,
//! a pattern in a comment is not text, and a verbatim tail is reported only where the run set none of it.

use crate::engine::source::{byte_of_col, col_of_byte};
use crate::fixed::{HashMap, HashSet};

use regex::Regex;

use crate::analysis::machine::Analysis;
use crate::engine::tex::{Catcode, CatcodeTable, FileId, Span, Tok};
use crate::linter::fix::{Applicability, Fix, Pos, Scan};
use crate::linter::text::View;
use crate::linter::verbatim::{Bodies, files, verbatims};
use crate::linter::{Category, Ref, Report, Rule, Severity, Source};
use crate::project::config::{CommentMarker, UserPattern};

pub static RULES: &[Rule] = &[
    Rule {
        code: "unbalanced-brackets",
        since: "0.2.0",
        category: Category::Correctness,
        severity: Severity::Warning,
        summary: "unbalanced brackets",
        explanation: "\
TeX gives `(`, `)`, `[` and `]` no meaning of their own, but a document uses
them for structure, so a count that does not match lost a bracket
(chktex 17).

This rule counts the brackets the run really set, so one a macro produced
counts and one a macro read as an argument does not.  A bracket in math is a
delimiter, and one read verbatim is program text.  Labels that count on
(`1) … 2)`, `a) … b)`) need no opening bracket.  The finding points at the
first bracket left over.

Fix by adding the bracket that is missing.",
        references: &[Ref { source: Source::Chktex, at: "17" }, Ref { source: Source::TeXbook, at: "chapter 2" }],
        fixes: &[],
        engines: &[],
        run: unbalanced_brackets,
    },
    Rule {
        code: "user-pattern",
        since: "0.2.0",
        category: Category::Style,
        severity: Severity::Warning,
        summary: "matches a project pattern",
        explanation: "\
chktex keeps two lists of its own in `chktexrc`: `UserWarn`, literal strings
to report (warning 20), and `UserWarnRegex`, regular expressions
(warning 44).

satex reads both from `lints.user-pattern` in `satex.yaml`, and both are
empty by default.  A regex is written as
[the `regex` crate](https://docs.rs/regex) reads it, and one that does not
compile is skipped.  A match inside a comment or a verbatim body is not
reported.

Fix by writing what the project's own rule asks for, or by removing the
pattern from `satex.yaml`.",
        references: &[Ref { source: Source::Chktex, at: "20" }, Ref { source: Source::Chktex, at: "44" }],
        fixes: &[],
        engines: &[],
        run: user_pattern,
    },
    Rule {
        code: "unintended-escape",
        since: "0.2.0",
        category: Category::Correctness,
        severity: Severity::Info,
        summary: "command followed by escaped punctuation",
        explanation: "\
`\\TeX\\. Right?` does not set `TeX. Right?`.  `\\.` is the dot accent, so it
takes the `R` and sets `TeXṘight?` (chktex 21).

The rule looks for a control word followed with nothing between by `\\.`, `\\,`,
`\\;`, `\\:`, `\\!` or `\\?`, where a space and a word follow.  It stays quiet in
math mode, where `\\,` is a thin space, inside a body the run read verbatim,
and where the run really did set that mark there.

Fix by removing the backslash.",
        references: &[Ref { source: Source::Chktex, at: "21" }, Ref { source: Source::TeXbook, at: "chapter 9" }],
        fixes: &[Applicability::Unsafe],
        engines: &[],
        run: unintended_escape,
    },
    Rule {
        code: "misspelled-magic-comment",
        since: "0.2.5",
        category: Category::Correctness,
        severity: Severity::Warning,
        summary: "misspelled magic comment",
        explanation: "\
Editors and satex read `% !TeX program = …`, `% !TeX root = …` and their kin
before the run: the engine, the root file, the encoding.  A typo in the head
or the key (`% !rex program`, `% !TeX progam`) turns the line into a plain
comment, so the document builds with another engine or root than you meant.

The rule reports a comment that is one or two letters away from a known head
(`magic.prefixes`) or key.  Fix by writing the head or key as it should be.",
        references: &[],
        fixes: &[Applicability::Unsafe],
        engines: &[],
        run: misspelled_magic_comment,
    },
    Rule {
        code: "unescaped-percent",
        since: "0.2.11",
        category: Category::Correctness,
        severity: Severity::Warning,
        summary: "percent sign starts a comment",
        explanation: "\
`%` starts a comment, so `The rate rose by 50% in our tests.` sets `The rate
rose by 50` and drops the rest of the line without a word from TeX.

The rule reports a `%` right after a digit the run set as text, with more on
the line after it, or one that takes the `}` of an argument TeX then never
finds the end of (`\\footnote{up by 12% over 2019.}`).  A `%` after a command,
a brace or a space, at the start of a line, or after a number TeX read as a
value (`\\penalty 100% note`) is a comment as meant.

Fix by writing `\\%`.",
        references: &[Ref { source: Source::TeXbook, at: "chapter 7" }],
        fixes: &[Applicability::Unsafe],
        engines: &[],
        run: unescaped_percent,
    },
    Rule {
        code: "comment-marker",
        since: "0.2.0",
        category: Category::Style,
        severity: Severity::Info,
        summary: "TODO marker in a comment",
        explanation: "\
chktex's warning 22 prints every comment it finds, which is noise in a
document of any size.

This rule reports only the comments carrying a marker that says the note is
unfinished work.  The defaults are `TODO`, `FIXME`, `XXX` and `HACK`, matched
as whole words and case-sensitively, and `lints.comment-marker` in
`satex.yaml` sets its own list.  A `%` inside a body the run read verbatim is
a character, not a comment.

Fix by doing what the note asks and deleting it.",
        references: &[Ref { source: Source::Chktex, at: "22" }],
        fixes: &[],
        engines: &[],
        run: comment_marker,
    },
    Rule {
        code: "ignored-verbatim-tail",
        since: "0.2.0",
        category: Category::Correctness,
        severity: Severity::Warning,
        summary: "text lost after verbatim end",
        explanation: "\
A verbatim environment that reads its body line by line throws away whatever
follows `\\end{…}` on the same line.  `fancyvrb` does this and the kernel's
`verbatim` does not, so chktex reports warning 31 for both.

satex reports only where the text was really lost.  It knows which
environments the run read verbatim, because opening one changed the category
code of `\\`, and reports the tail only where the run set none of it.

Fix by moving the text to the next line.",
        references: &[Ref { source: Source::Chktex, at: "31" }],
        fixes: &[Applicability::Unsafe],
        engines: &[],
        run: ignored_verbatim_tail,
    },
];

fn user_pattern_settings(analysis: &Analysis) -> UserPattern {
    analysis.settings.lints.user_pattern.clone()
}

fn comment_marker_settings(analysis: &Analysis) -> CommentMarker {
    analysis.settings.lints.comment_marker.clone()
}

/// Every character the run set, by file and line, columns ascending, with its view index.
fn by_line(view: &View) -> HashMap<(FileId, u32), Vec<(u32, usize)>> {
    let mut out: HashMap<(FileId, u32), Vec<(u32, usize)>> = HashMap::default();
    for i in 0..view.len() {
        if let Some(span) = view.span(i) {
            out.entry((span.file, span.line)).or_default().push((span.col, i));
        }
    }
    for cols in out.values_mut() {
        cols.sort_unstable();
    }
    out
}

// ---- chktex 17 -------------------------------------------------------------

/// Pairs TeX gives no meaning to, but a document uses for structure (chktex warning 17).
const PAIRS: [(char, char); 2] = [('(', ')'), ('[', ']')];

/// The value of the number or letter the closer at `index` stands behind where that is a word of its own (`2)`, `b)`).
fn label(view: &View, index: usize) -> Option<u32> {
    let word = view.word_range_before(index);
    if word.start > 0 && view.beside(word.start) && !view.char_at(word.start - 1).is_some_and(char::is_whitespace) {
        return None;
    }
    // as the reader sees it: OT1 measures the `e` of an `é` in a box it never places, then builds the one letter
    let text: String = word.filter(|i| view.on_page(*i)).map(|i| view.shown(i..i + 1)).collect();
    let mut chars = text.chars();
    // apart from the numbers, so `9)` is no neighbour of a letter
    let letter = |c: char| c.is_alphabetic().then_some(u32::MAX / 2 + u32::from(c));
    text.parse::<u32>()
        .ok()
        .filter(|n| *n < u32::MAX / 2)
        .or(chars.next().filter(|_| chars.next().is_none()).and_then(letter))
}

/// The closers of each of [`PAIRS`] no opener stands before, each with the value of the label it may end.
type Surplus = [Vec<(Span, Option<u32>)>; 2];

fn unbalanced_brackets(report: &mut Report) {
    let analysis = report.analysis;
    let view = report.text();
    let files = files(report.analysis, report.edits().sources);
    let diagnosed: HashSet<(FileId, u32)> =
        analysis.facts.diagnostics.iter().map(|d| (d.span.file, d.span.line)).collect();
    let mut counts: HashMap<FileId, [[usize; 2]; 2]> = HashMap::default();
    let mut opened: HashMap<FileId, [Vec<Span>; 2]> = HashMap::default();
    let mut surplus: HashMap<FileId, Surplus> = HashMap::default();
    // An unplaced bracket proves nothing, nor does any count in its file: its partner may be placed.
    let mut unplaced: HashSet<FileId> = HashSet::default();
    // A bracket that may have been set in math or text is unplaced, not math.
    let pair_of = |c| PAIRS.iter().position(|(open, close)| *open == c || *close == c);
    // A bracket the text wrote is set once, where it stands.  One a macro body holds is set per
    // call, and one in a label format (`\alph*)`) per item: they belong to the macro's or the
    // list's own count, not to the file's.
    let in_body: HashSet<Span> = analysis
        .facts
        .defs
        .iter()
        .filter_map(|d| d.mac.as_ref())
        .flat_map(|m| m.replacement_text.iter())
        .filter(|t| matches!(t.tok, Tok::Chr(c, _) if pair_of(c).is_some()))
        .map(|t| t.span)
        .collect();
    let mut sets: HashMap<Span, usize> = HashMap::default();
    for (i, _) in view.find(|c| pair_of(c).is_some()) {
        if let Some(span) = view.span(i) {
            *sets.entry(span).or_default() += 1;
        }
    }
    for (i, c) in view.find(|c| pair_of(c).is_some()) {
        let Some(pair) = pair_of(c).filter(|_| view.is_prose(i)) else { continue };
        let Some(span) = view.span(i) else { continue };
        if in_body.contains(&span) || sets[&span] > 1 {
            continue;
        }
        if !view.modes(i).is_known() {
            unplaced.insert(span.file);
            continue;
        }
        if view.math(i) {
            continue;
        }
        let count = counts.entry(span.file).or_default();
        let stack = opened.entry(span.file).or_default();
        if c == PAIRS[pair].0 {
            count[pair][0] += 1;
            stack[pair].push(span);
        } else {
            count[pair][1] += 1;
            if stack[pair].pop().is_none() {
                surplus.entry(span.file).or_default()[pair].push((span, label(view, i)));
            }
        }
    }
    for file in files.iter().filter(|file| !unplaced.contains(&file.id)) {
        for (pair, (open, close)) in PAIRS.iter().enumerate() {
            let [opens, closes] = counts.get(&file.id).map_or([0, 0], |count| count[pair]);
            let extra = surplus.get(&file.id).map_or(&[][..], |s| &s[pair][..]);
            // `1) … 2)` numbers a list: a label whose neighbour stands there too has lost no bracket
            let has = |n: Option<u32>| n.is_some() && extra.iter().any(|(_, m)| *m == n);
            let numbers = |n: Option<u32>| n.is_some_and(|n| has(n.checked_add(1)) || has(n.checked_sub(1)));
            let closes = closes - extra.iter().filter(|(_, n)| numbers(*n)).count();
            if opens == closes {
                continue;
            }
            let at = opened
                .get(&file.id)
                .and_then(|stack| stack[pair].first().copied())
                .or_else(|| extra.iter().find(|(_, n)| !numbers(*n)).map(|(at, _)| *at));
            let Some(at) = at else { continue };
            if diagnosed.contains(&(at.file, at.line)) {
                continue;
            }
            let missing = if opens > closes { close } else { open };
            report.add(
                at,
                &format!("{open}{close}"),
                format!("the file set {opens} `{open}` and {closes} `{close}`"),
                Some(format!("add the `{missing}` that is missing")),
            );
        }
    }
}

// ---- chktex 20 and 44 ------------------------------------------------------

/// What a match came from: a literal string or a regular expression.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Pattern,
    Regex,
}

/// One match in a source line: its start, matched text, and the list entry that found it.
#[derive(Debug)]
struct Match {
    at: usize,
    text: String,
    entry: String,
    kind: Kind,
}

/// The two lists of [`UserPattern`], with the regexes compiled.
struct Patterns {
    patterns: Vec<String>,
    regexes: Vec<(String, Regex)>,
}

impl Patterns {
    fn of(settings: &UserPattern) -> Patterns {
        Patterns {
            patterns: settings.patterns.iter().filter(|p| !p.is_empty()).cloned().collect(),
            regexes: settings
                .regexes
                .iter()
                .filter_map(|source| Regex::new(source).ok().map(|regex| (source.clone(), regex)))
                .collect(),
        }
    }

    fn is_empty(&self) -> bool {
        self.patterns.is_empty() && self.regexes.is_empty()
    }

    /// Every match in one source line, outside whatever comment it carries.
    fn find(&self, line: &str) -> Vec<Match> {
        let code = &line[..crate::engine::tex::comment_start(line).unwrap_or(line.len())];
        let mut out = Vec::new();
        for pattern in &self.patterns {
            let found = code.match_indices(pattern.as_str());
            out.extend(found.map(|(at, text)| Match {
                at,
                text: text.to_string(),
                entry: pattern.clone(),
                kind: Kind::Pattern,
            }));
        }
        for (source, regex) in &self.regexes {
            let found = regex.find_iter(code);
            out.extend(found.map(|m| Match {
                at: m.start(),
                text: m.as_str().to_string(),
                entry: source.clone(),
                kind: Kind::Regex,
            }));
        }
        out.sort_by_key(|m| m.at);
        out
    }
}

fn user_pattern(report: &mut Report) {
    let patterns = Patterns::of(&user_pattern_settings(report.analysis));
    if patterns.is_empty() {
        return;
    }
    let files = files(report.analysis, report.edits().sources);
    let bodies = Bodies::of(&verbatims(report.analysis, &files));
    let mut findings = Vec::new();
    for file in &files {
        for (i, line) in file.text.body().lines().enumerate() {
            let at_line = i as u32 + 1;
            for found in patterns.find(line) {
                let col = col_of_byte(line, found.at);
                if bodies.holds(file.id, at_line, col) {
                    continue;
                }
                findings.push((Span { file: file.id, line: at_line, col }, found));
            }
        }
    }
    for (span, found) in findings {
        let message = match found.kind {
            Kind::Pattern => format!("`{}` is on the project's pattern list", found.text),
            Kind::Regex => format!("`{}` matches the project's regex `{}`", found.text, found.entry),
        };
        report.add(span, &found.entry, message, Some("write what the project's own rule asks for".into()));
    }
}

// ---- chktex 21 -------------------------------------------------------------

fn unintended_escape(report: &mut Report) {
    let view = report.text();
    let mut files = files(report.analysis, report.edits().sources);
    files.retain(|file| escapes_a_mark(file.text.body()));
    if files.is_empty() {
        return;
    }
    // What the run set last from a place in the source.
    let set = |at: Span| (0..view.len()).rev().find(|i| view.span(*i) == Some(at)).and_then(|i| view.char_at(i));
    // A mark a package gives its own meaning (algorithm2e's `\;` ends a line) is that package's command.
    let loaded: HashSet<FileId> = report.analysis.facts.loads.iter().filter_map(|l| l.file).collect();
    let redefined: HashSet<String> = report
        .analysis
        .facts
        .defs
        .iter()
        .filter(|d| d.package.is_some() || loaded.contains(&d.span.file))
        .map(|d| report.analysis.interner.name(d.name).to_string())
        .filter(|n| n.chars().count() == 1)
        .collect();
    let mut findings = Vec::new();
    for file in &files {
        let Some(mut scan) = Scan::at(&file.text, Pos::new(1, 1), CatcodeTable::latex()) else { continue };
        let mut math = false;
        let mut word: Option<(Pos, String)> = None;
        while let Some(lexeme) = scan.advance() {
            let name = scan.name(&lexeme).map(str::to_string);
            let single = name.as_deref().filter(|n| n.chars().count() == 1);
            match (&lexeme.tok, name.as_deref(), single) {
                (Tok::Chr(_, Catcode::Math), ..) => {
                    math = !math;
                    word = None;
                }
                (Tok::Cs(_), Some("(" | "["), _) => {
                    math = true;
                    word = None;
                }
                (Tok::Cs(_), Some(")" | "]"), _) => {
                    math = false;
                    word = None;
                }
                (Tok::Cs(_), _, Some(n)) if crate::linter::text::PUNCTUATION.contains(n) => {
                    let punct = n.chars().next().unwrap_or('.');
                    let Some((before_at, before)) = word.take() else { continue };
                    let at = lexeme.start;
                    // The run read both commands as spelled: not verbatim, not `\p@.` under `\makeatletter`.
                    if math
                        || before_at.line != at.line
                        || !view.read_as_lexed(file.id, at, Some(n))
                        || !view.read_as_lexed(file.id, before_at, Some(&before))
                    {
                        continue;
                    }
                    if redefined.contains(n) {
                        continue;
                    }
                    if !ends_a_word(file.text.line(at.line), at.col) || !opens_a_word(file.text.line(at.line), at.col) {
                        continue;
                    }
                    let span = Span { file: file.id, line: at.line, col: at.col };
                    if set(span) != Some(punct) {
                        findings.push((span, before, punct));
                    }
                }
                (Tok::Cs(_), Some(n), None) if !n.is_empty() && n.chars().all(char::is_alphabetic) => {
                    word = Some((lexeme.start, n.to_string()));
                }
                _ => word = None,
            }
        }
    }
    for (span, before, punct) in findings {
        let start = Pos::new(span.line, span.col);
        let edits = report.edits().replace_in(span.file, start, Pos::new(span.line, span.col + 1), "");
        let edits = edits.map(|e| vec![e]);
        report.add_fix(
            span,
            &format!("\\{punct}"),
            format!("`\\{before}` is followed by `\\{punct}`, which is a command and not the mark `{punct}`"),
            Fix::new(format!("write `{punct}`"), Applicability::Unsafe, edits),
        );
    }
}

/// Whether an escaped mark may follow a control word somewhere in `source`, read without
/// category codes. A file where none may is not read as TeX for it.
fn escapes_a_mark(source: &str) -> bool {
    let after_word = |before: &str| {
        let before = before.trim_end_matches([' ', '\t']);
        let word = before.trim_end_matches(char::is_alphabetic);
        word.len() < before.len() && word.ends_with('\\')
    };
    let marks = source.match_indices('\\').filter(|(at, _)| source[at + 1..].starts_with(is_mark));
    // `^^5c` is a backslash too
    source.contains("^^") || marks.into_iter().any(|(at, _)| after_word(&source[..at]))
}

fn is_mark(c: char) -> bool {
    crate::linter::text::PUNCTUATION.contains(c)
}

/// Whether the character before the 1-based `col` ends a control word.
fn ends_a_word(line: &str, col: u32) -> bool {
    col >= 2 && line[..byte_of_col(line, col)].chars().next_back().is_some_and(char::is_alphabetic)
}

/// Whether a space then a word, or the line end, follows the mark at the 1-based `col`.
fn opens_a_word(line: &str, col: u32) -> bool {
    let rest = &line[byte_of_col(line, col + 2).min(line.len())..];
    let trimmed = rest.trim_start();
    trimmed.is_empty() || (trimmed.len() < rest.len() && trimmed.starts_with(char::is_alphabetic))
}

// ---- a percent sign meant as text ------------------------------------------

/// Whether `text` holds a `}` that closes a group opened before it.
fn closes_more(text: &str) -> bool {
    let (mut depth, mut escaped) = (0i32, false);
    text.chars().any(|c| {
        match c {
            _ if escaped => {}
            '{' => depth += 1,
            '}' => depth -= 1,
            _ => {}
        }
        escaped = c == '\\' && !escaped;
        depth < 0
    })
}

fn unescaped_percent(report: &mut Report) {
    let files = files(report.analysis, report.edits().sources);
    // `50% of`: a digit right before the comment, text after it
    let candidates: Vec<(FileId, u32, u32, String)> = files
        .iter()
        .flat_map(|file| {
            file.text.body().lines().enumerate().filter_map(|(i, line)| {
                let at = crate::engine::tex::comment_start(line)?;
                let lost = line[at + 1..].trim();
                (line[..at].ends_with(|c: char| c.is_ascii_digit()) && !lost.is_empty())
                    .then(|| (file.id, i as u32 + 1, col_of_byte(line, at), lost.to_string()))
            })
        })
        .collect();
    if candidates.is_empty() {
        return;
    }
    let view = report.text();
    let lines = by_line(view);
    // A `%` that takes the `}` of an argument leaves the argument open: TeX sets nothing of it and stops at the end of
    // the file or paragraph. It stands behind the call, in its paragraph.
    let open: Vec<Span> = (report.analysis.facts.diagnostics.iter())
        .filter(|d| d.code == "runaway-argument")
        .map(|d| d.origin.unwrap_or(d.span))
        .collect();
    let swallowed = |file: FileId, line: u32, col: u32, lost: &str| {
        let text = files.iter().find(|f| f.id == file).map(|f| f.text.body());
        let between = |from: u32| {
            let lines = text.into_iter().flat_map(str::lines);
            lines.skip(from as usize - 1).take((line - from) as usize + 1).all(|l| !l.trim().is_empty())
        };
        closes_more(lost)
            && open
                .iter()
                .any(|at| at.file == file && at.line > 0 && (at.line, at.col) < (line, col) && between(at.line))
    };
    let mut findings = Vec::new();
    for (file, line, col, lost) in candidates {
        if swallowed(file, line, col, &lost) {
            findings.push((Span { file, line, col }, lost));
            continue;
        }
        let Some(set) = lines.get(&(file, line)) else { continue };
        let at = |c: u32| set.iter().find(|(col, _)| *col == c).map(|(_, i)| *i);
        // The run set the digit as text and read the `%` as a comment, not as a character.
        if at(col).is_none() && at(col - 1).is_some_and(|i| !view.math(i) && !view.code(i)) {
            findings.push((Span { file, line, col }, lost));
        }
    }
    for (span, lost) in findings {
        let start = Pos::new(span.line, span.col);
        let edits = report.edits().replace_in(span.file, start, Pos::new(span.line, span.col + 1), "\\%");
        let edits = edits.map(|e| vec![e]);
        report.add_fix(
            span,
            "%",
            match closes_more(&lost) {
                true => format!("`%` starts a comment, so the run drops `{lost}` and a closing `}}` with it"),
                false => format!("`%` starts a comment, so the run drops `{lost}`"),
            },
            Fix::new("write `\\%`", Applicability::Unsafe, edits),
        );
    }
}

// ---- chktex 22 -------------------------------------------------------------

fn comment_marker(report: &mut Report) {
    let markers = comment_marker_settings(report.analysis).markers;
    let files = files(report.analysis, report.edits().sources);
    let bodies = Bodies::of(&verbatims(report.analysis, &files));
    let mut findings = Vec::new();
    for file in &files {
        for (i, line) in file.text.body().lines().enumerate() {
            let at_line = i as u32 + 1;
            let Some(start) = crate::engine::tex::comment_start(line) else { continue };
            if bodies.holds(file.id, at_line, col_of_byte(line, start)) {
                continue;
            }
            let comment = &line[start + 1..];
            for marker in &markers {
                let Some(at) = whole_word(comment, marker) else { continue };
                let col = col_of_byte(line, start + 1 + at);
                let note = comment[at + marker.len()..].trim_start_matches([':', ' ', '\t', '-']).trim_end();
                findings.push((Span { file: file.id, line: at_line, col }, marker.clone(), note.to_string()));
            }
        }
    }
    for (span, marker, note) in findings {
        let message = match note.is_empty() {
            true => format!("`{marker}` left in a comment"),
            false => format!("`{marker}` left in a comment: {note}"),
        };
        report.add(span, &marker, message, Some("do what the note asks and delete it".into()));
    }
}

fn misspelled_magic_comment(report: &mut Report) {
    let prefixes = report.analysis.settings.magic.prefixes.clone();
    let keys: Vec<String> = crate::plugins::magic::KEYS.iter().map(|k| k.to_string()).collect();
    let files = files(report.analysis, report.edits().sources);
    let mut findings = Vec::new();
    for file in &files {
        for (i, line) in file.text.body().lines().enumerate() {
            let Some((head, key)) = crate::plugins::magic::head_and_key(line) else { continue };
            // the head's own place, then the key's: whichever is the typo
            let col = |word: &str| col_of_byte(line, line.find(word).unwrap_or(0));
            let known = prefixes.iter().any(|p| p.eq_ignore_ascii_case(head));
            let fix = match known {
                false => crate::util::nearest::closest(head, &prefixes).map(|p| (head, p.to_string())),
                true if !keys.iter().any(|k| k.eq_ignore_ascii_case(key)) => {
                    crate::util::nearest::closest(key, &keys).map(|k| (key, k.to_string()))
                }
                true => None,
            };
            if let Some((wrong, right)) = fix {
                let span = Span { file: file.id, line: i as u32 + 1, col: col(wrong) };
                findings.push((span, wrong.to_string(), right));
            }
        }
    }
    for (span, wrong, right) in findings {
        let end = Pos::new(span.line, span.col + wrong.chars().count() as u32);
        let edits = report.edits().replace_in(span.file, Pos::new(span.line, span.col), end, &right);
        let edits = edits.map(|e| vec![e]);
        report.add_fix(
            span,
            &wrong,
            format!("`{wrong}` in a magic comment: editors read only `{right}`"),
            Fix::new(format!("write `{right}`"), Applicability::Unsafe, edits),
        );
    }
}

/// Where `word` stands in `text` with no letter or digit against it.
fn whole_word(text: &str, word: &str) -> Option<usize> {
    let edge = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric());
    text.match_indices(word)
        .map(|(at, _)| at)
        .find(|at| edge(text[..*at].chars().next_back()) && edge(text[at + word.len()..].chars().next()))
}

// ---- chktex 31 -------------------------------------------------------------

fn ignored_verbatim_tail(report: &mut Report) {
    let view = report.text();
    let files = files(report.analysis, report.edits().sources);
    let verbatims = verbatims(report.analysis, &files);
    if verbatims.bodies.is_empty() {
        return;
    }
    let lines = by_line(view);
    let mut findings = Vec::new();
    for v in &verbatims.bodies {
        let Some(file) = files.iter().find(|f| f.id == v.file) else { continue };
        let line = file.text.line(v.to);
        let start = byte_of_col(line, v.after);
        let end = crate::engine::tex::comment_start(line).unwrap_or(line.len()).max(start);
        let tail = line[start..end].trim();
        // a brace ends an argument or a group and is no text (`\defverbatim\x{… \end{verbatim}}`)
        if tail.chars().all(|c| c == '}' || c.is_whitespace()) {
            continue;
        }
        // The run set something there, so this implementation kept it.
        if lines.get(&(v.file, v.to)).is_some_and(|cols| cols.iter().any(|(col, _)| *col >= v.after)) {
            continue;
        }
        // So did a command that sets no text (`\label`): the run read the tail. An error that quotes it did not.
        let after = |at: Span| at.file == v.file && at.line == v.to && at.col >= v.after;
        let facts = &report.analysis.facts;
        let ran = |o: &crate::analysis::facts::Occurrence| {
            after(o.span) && !crate::linter::shared::is_error(report.analysis, o)
        };
        if facts.expansions.iter().any(|e| after(e.span)) || facts.occurrences.iter().any(ran) {
            continue;
        }
        findings.push((Span { file: v.file, line: v.to, col: v.after }, v.name.clone(), tail.to_string()));
    }
    for (span, name, tail) in findings {
        let at = Pos::new(span.line, span.col);
        let edits = report.edits().text(span.file).map(|(path, _)| vec![crate::linter::fix::insert(path, at, "\n")]);
        report.add_fix(
            span,
            &name,
            format!("`{tail}` stands after `\\end{{{name}}}` and the run set none of it"),
            Fix::new("move the text to the next line", Applicability::Unsafe, edits),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn user_patterns_match_outside_comments() {
        let settings = UserPattern { patterns: vec!["ChkTeX".to_string()], regexes: vec![r"\\hline".to_string()] };
        let patterns = Patterns::of(&settings);
        assert!(!patterns.is_empty());
        let found = patterns.find(r"ChkTeX and \hline % ChkTeX again");
        assert_eq!(found.len(), 2, "{found:?}");
        assert_eq!(found[0].kind, Kind::Pattern);
        assert_eq!(found[0].at, 0);
        assert_eq!(found[1].kind, Kind::Regex);
        assert_eq!(found[1].text, r"\hline");
    }

    #[test]
    fn an_empty_list_matches_nothing() {
        let patterns = Patterns::of(&UserPattern::default());
        assert!(patterns.is_empty());
        assert!(patterns.find(r"ChkTeX and \hline").is_empty());
    }

    #[test]
    fn a_regex_that_does_not_compile_is_skipped() {
        let settings = UserPattern { patterns: Vec::new(), regexes: vec!["(".to_string()] };
        assert!(Patterns::of(&settings).is_empty());
    }

    #[test]
    fn markers_are_whole_words() {
        assert_eq!(whole_word(" TODO: fix", "TODO"), Some(1));
        assert_eq!(whole_word(" TODOS are fine", "TODO"), None);
        assert_eq!(whole_word(" see FIXME", "FIXME"), Some(5));
    }

    /// A file is read as TeX for this rule only where a plain look finds a candidate. The look must miss
    /// none the rule could report, and must skip thin spaces in formulas.
    #[test]
    fn the_look_for_escaped_marks_misses_none() {
        for source in [r"A \TeX\. Right?", r"a \, b \LaTeX\;", r"\TeX ^^5c. x", "\\TeX \t\\!"] {
            assert!(escapes_a_mark(source), "{source}");
        }
        for source in [r"A \TeX. Right?", r"$x\,dx$", r"\TeX{}\, y", r"word\. Right?", r"a \\, b"] {
            assert!(!escapes_a_mark(source), "{source}");
        }
    }

    #[test]
    fn an_escaped_mark_needs_a_word_on_both_sides() {
        assert!(ends_a_word(r"A \TeX\. Right?", 7));
        assert!(opens_a_word(r"A \TeX\. Right?", 7));
        assert!(!ends_a_word(r"A \. Right?", 3));
    }
}
