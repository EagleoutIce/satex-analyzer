//! Mathematics, read off the modes the run was really in (tex.web § 211),
//! so a formula opened by a macro or environment counts like a `$` one.
//! The source is read only where the spelling is the finding.

use crate::fixed::{HashMap, HashSet};

use crate::analysis::machine::Analysis;
use crate::engine::builtins::{ModeCmd, Primitive};
use crate::engine::mode::Modes;
use crate::engine::tex::{Catcode, CatcodeTable, FileId, Meaning, Span, Sym, Tok, Token};
use crate::linter::fix::{Applicability, Edit, Edits, Fix, Lexeme, Pos, Scan, insert, replace};
use crate::linter::text::{PUNCTUATION, Rewrite, View};
use crate::linter::{Category, Ref, Report, Rule, Severity, Source};

pub static RULES: &[Rule] = &[
    Rule {
        code: "math-shift-dollars",
        since: "0.2.0",
        category: Category::Style,
        severity: Severity::Info,
        summary: "$$ instead of \\[",
        explanation: "\
`$$ … $$` is plain TeX's display.  LaTeX spells it `\\[ … \\]`, which obeys
the `fleqn` and `leqno` class options and the class's `\\everydisplay`
(source2e, ltmath.dtx).  Inline `$ … $` sets the same as `\\( … \\)` and is
left alone.

Both spellings put the run in the same mode.  satex takes the first
character set in math mode, reads the source before it with TeX's tokenizer,
and reports the math shift characters standing there, so math an environment
opened is left alone.

Fix by writing `\\[ … \\]`. Where the display starts a paragraph, `\\[` sets another
first line than `$$`, so the text below moves and the fix needs a review.",
        references: &[
            Ref { source: Source::Chktex, at: "45" },
            Ref { source: Source::Chktex, at: "46" },
            Ref { source: Source::Source2e, at: "ltmath.dtx" },
        ],
        fixes: &[Applicability::Safe, Applicability::Unsafe],
        engines: &[],
        run: math_shift_dollars,
    },
    Rule {
        code: "math-script-braces",
        since: "0.2.0",
        category: Category::Correctness,
        severity: Severity::Warning,
        summary: "script needs braces",
        explanation: "\
`^` and `_` attach the single next token to the atom before them (The TeXbook,
chapter 16).  `x^12` sets the exponent 1 and then a 2 of its own size, and
`(a+b)^2` puts the exponent on the closing parenthesis alone. That last one is
the usual notation and looks as meant, so it is only a note.  Letters (`x_ij`)
are a note too, as `x_i j` may be meant.  `H_2O` and `x^2y` are not reported.

The rule reads the source with TeX's tokenizer where the run really was in
math mode, so a `^` under another catcode regime is not one, and
`\\left( … \\right)^2` is one atom the script attaches to.

Fix by putting the script between `{` and `}`.  That sets another formula, so
the fix is an unsafe one.",
        references: &[
            Ref { source: Source::Chktex, at: "3" },
            Ref { source: Source::Chktex, at: "25" },
            Ref { source: Source::TeXbook, at: "chapter 16" },
        ],
        fixes: &[Applicability::Unsafe],
        engines: &[],
        run: math_script_braces,
    },
    Rule {
        code: "delimiter-not-followed",
        since: "0.2.0",
        category: Category::Correctness,
        severity: Severity::Warning,
        summary: "\\left or \\right before a brace",
        explanation: "\
`\\left`, `\\right` and `\\middle` scan a delimiter: one character with a
`\\delcode`, or one control sequence made by `\\delimiter` (tex.web § 1161).
A `{`, a `}` or a `$` is none of those, so TeX reports `Missing delimiter
(. inserted)` and sets nothing.

The rule asks what each command means rather than matching its name, so it
covers `\\middle` and any `\\let` alias, which chktex's name list does not.

Fix by writing `\\{` and `\\}` for brace delimiters, or `\\left.` where no
delimiter is wanted.",
        references: &[Ref { source: Source::Chktex, at: "43" }, Ref { source: Source::TeXWeb, at: "1161" }],
        fixes: &[Applicability::Unsafe],
        engines: &[],
        run: delimiter_not_followed,
    },
    Rule {
        code: "math-still-open",
        since: "0.2.0",
        category: Category::Correctness,
        severity: Severity::Error,
        summary: "math mode left open",
        explanation: "\
A `$` that is never closed leaves TeX in math mode.  The next `\\par` makes TeX
report `Missing $ inserted` and close the formula itself (tex.web § 1047
`insert_dollar_sign`), and everything up to there is set as mathematics.

The rule reports what the interpreter already saw: the `missing-dollar`
diagnostic it raised, or, where no `\\par` followed, a last character still
carrying a math mode (unless a limit stopped the run before the text's end).
It reports one finding per paragraph, never both.

Fix by closing the formula.",
        references: &[Ref { source: Source::Chktex, at: "16" }, Ref { source: Source::TeXWeb, at: "1047" }],
        fixes: &[],
        engines: &[],
        run: math_still_open,
    },
    Rule {
        code: "math-mode-mismatch",
        since: "0.2.0",
        category: Category::Correctness,
        severity: Severity::Info,
        summary: "math delimiter in the wrong mode",
        explanation: "\
LaTeX's four math delimiters each test the mode before they act.  `\\(` and
`\\[` require that math is off, while `\\)` requires inner math and `\\]` display math.  Where
the test fails they call `\\@badmath`, which reports `Bad math environment
delimiter` (source2e, ltmath.dtx).

The rule reads the mode each one really ran in, so it sees a `\\(` nested in a
`$ … $` and a delimiter reached through a macro, where chktex follows the
source and misses both.

Fix by pairing each delimiter with its own partner.",
        references: &[Ref { source: Source::Chktex, at: "49" }, Ref { source: Source::Source2e, at: "ltmath.dtx" }],
        fixes: &[],
        engines: &[],
        run: math_mode_mismatch,
    },
    Rule {
        code: "math-operator-name",
        since: "0.2.0",
        category: Category::Style,
        severity: Severity::Warning,
        summary: "operator name in math italic",
        explanation: "\
Letters in math mode are set in math italic, one variable per letter, with
the spacing of a product (The TeXbook, chapter 18), so `$sin(x)$` sets a product of
three variables.

satex decides this from the run, not from a list of names: the name the
letters spell has to be a command this document has whose body sets exactly
those letters.  So a `\\DeclareMathOperator` command such as `\\argmax` is suggested for its letters,
and `\\mathrm{sin}` is left alone.

Fix by writing the command.",
        references: &[Ref { source: Source::Chktex, at: "35" }, Ref { source: Source::TeXbook, at: "chapter 18" }],
        fixes: &[Applicability::Unsafe],
        engines: &[],
        run: math_operator_name,
    },
    Rule {
        code: "ellipsis-dots",
        since: "0.2.0",
        category: Category::Style,
        severity: Severity::Warning,
        summary: "three periods, not an ellipsis",
        explanation: "\
Three `.` characters are set with the spacing of three periods, which is
tighter than an ellipsis (The TeXbook, chapter 18).  `\\ldots` sets them on the
baseline and `\\cdots` at the height of a binary operator.

The rule reads the periods that reached the page, so an ellipsis a command
produced is already excluded.  In math it names `\\cdots` between the
operators chktex lists.

Fix by writing the command.",
        references: &[Ref { source: Source::Chktex, at: "11" }, Ref { source: Source::TeXbook, at: "chapter 18" }],
        fixes: &[Applicability::Unsafe],
        engines: &[],
        run: ellipsis_dots,
    },
    Rule {
        code: "doubled-punctuation",
        since: "0.2.4",
        category: Category::Style,
        severity: Severity::Warning,
        summary: "doubled punctuation",
        explanation: "\
`etc..` sets two periods where one does both jobs.  `,,`, `;;`, `?.`,
`!.`, `,.`, `;.` and `:.` are the same slip.  A period that a command sets also counts.  Three periods (`ellipsis-dots`) and `e.g.,` are fine.

Fix by deleting the extra mark.",
        references: &[],
        fixes: &[Applicability::Unsafe],
        engines: &[],
        run: doubled_punctuation,
    },
    Rule {
        code: "dimension-times",
        since: "0.2.0",
        category: Category::Style,
        severity: Severity::Warning,
        summary: "x instead of a times sign",
        explanation: "\
`640x480` sets the letter x between the numbers, and `2x larger` behind one.  The sign for a product is
`\\times`, a binary operator with the spacing of one (The TeXbook, chapter 16).

The rule reads the characters the run set, so it finds a dimension a macro
assembled as well as one typed out.  It names `\\times` where the letter was
already in math mode and `$\\times$` where it was in text.

Fix by writing the operator.",
        references: &[Ref { source: Source::Chktex, at: "29" }, Ref { source: Source::TeXbook, at: "chapter 16" }],
        fixes: &[Applicability::Unsafe],
        engines: &[],
        run: dimension_times,
    },
    Rule {
        code: "math-punctuation",
        since: "0.2.0",
        category: Category::Style,
        severity: Severity::Info,
        summary: "punctuation on the wrong side of a formula",
        explanation: "\
A formula is part of the sentence around it.  Punctuation that ends the
sentence goes after the closing delimiter of inline math, and inside a
display, where it is set on the display's own line (The TeXbook, chapter 18).

The rule reads the mode, so it treats every display alike, whether it came
from `\\[`, from `$$` or from an `equation` environment, where chktex follows
only `\\]` and `$$`.

Fix by moving the punctuation to the other side of the delimiter.",
        references: &[Ref { source: Source::Chktex, at: "40" }, Ref { source: Source::TeXbook, at: "chapter 18" }],
        fixes: &[],
        engines: &[],
        run: math_punctuation,
    },
];

/// A run of characters set in one known math mode, from one file, in ascending order.
struct Region {
    start: usize,
    end: usize,
    mode: Modes,
    first: Span,
    last: Span,
    /// Where the character set before the region stands, if earlier in the same file.
    after: Option<Span>,
}

/// The math the document set, split wherever the mode, file or source order breaks.
fn regions(view: &View) -> Vec<Region> {
    let mut out: Vec<Region> = Vec::new();
    for i in 0..view.len() {
        let mode = view.modes(i);
        if !mode.is_known() || !mode.meets(Modes::ANY_MATH) || !view.is_formula(i) {
            continue;
        }
        let Some(span) = view.span(i) else { continue };
        let joins = out.last().is_some_and(|last| {
            last.end == i
                && last.mode == mode
                && last.last.file == span.file
                && !span.before(last.last.line, last.last.col)
        });
        match out.last_mut().filter(|_| joins) {
            Some(last) => {
                last.end = i + 1;
                last.last = span;
            }
            None => {
                let after = i
                    .checked_sub(1)
                    .and_then(|j| view.span(j))
                    .filter(|before| before.file == span.file && before.before(span.line, span.col));
                out.push(Region { start: i, end: i + 1, mode, first: span, last: span, after });
            }
        }
    }
    out
}

fn span_at(file: FileId, at: Pos) -> Span {
    Span::new(file, at.line, at.col)
}

/// A document file lexed with TeX's mouth, once for the whole rule.
struct Lexed {
    path: String,
    scan: Scan,
    tokens: Vec<Lexeme>,
    /// How far from a formula its delimiter is searched.
    near: usize,
}

impl Lexed {
    fn of(edits: &Edits, file: FileId, math: &crate::project::config::MathConventions) -> Option<Lexed> {
        let (path, text) = edits.text(file)?;
        let mut scan = Scan::at(&text, Pos::new(1, 1), CatcodeTable::latex())?;
        let mut tokens = Vec::new();
        while tokens.len() < math.lexemes {
            let Some(lexeme) = scan.advance() else { break };
            tokens.push(lexeme);
        }
        Some(Lexed { path, scan, tokens, near: math.near })
    }

    fn at(&self, at: Pos) -> usize {
        self.tokens.partition_point(|lexeme| lexeme.start < at)
    }

    fn exactly(&self, at: Pos) -> Option<usize> {
        let index = self.at(at);
        self.tokens.get(index).filter(|lexeme| lexeme.start == at).map(|_| index)
    }

    fn name(&self, index: usize) -> Option<&str> {
        self.scan.name(self.tokens.get(index)?)
    }

    /// The first token from `from` on that is no space.
    fn skip_spaces(&self, mut from: usize) -> usize {
        while matches!(self.tokens.get(from).map(|l| l.tok), Some(Tok::Chr(_, Catcode::Space))) {
            from += 1;
        }
        from
    }

    /// Whether the run read the script character at `k` as one: it set no character there, and set
    /// the next one in math. A region spans the math between its ends, so a macro body's text there
    /// (`\cs_new:Npn` under `\ExplSyntaxOn`) is no formula the run read.
    fn read_as_script(&self, view: &View, file: FileId, k: usize) -> bool {
        let set = |i: usize| view.at_span(span_at(file, self.tokens[i].start));
        let next = (k + 1..self.tokens.len().min(k + 1 + self.near))
            .find(|&i| !matches!(self.tokens[i].tok, Tok::Chr(_, Catcode::Space | Catcode::Begin | Catcode::End)));
        set(k).is_none() && next.and_then(set).is_some_and(|c| view.math(c))
    }

    fn shift(&self, index: usize) -> bool {
        matches!(self.tokens.get(index).map(|l| l.tok), Some(Tok::Chr(_, Catcode::Math)))
    }
}

/// The document files the rule reads, each lexed once.
#[derive(Default)]
struct Files(crate::fixed::HashMap<FileId, Option<Lexed>>);

impl Files {
    fn get(&mut self, edits: &Edits, file: FileId) -> Option<&Lexed> {
        let math = &edits.analysis.settings.conventions.math;
        self.0.entry(file).or_insert_with(|| Lexed::of(edits, file, math)).as_ref()
    }
}

/// tex.web §§ 1161, 1191: the commands that scan a delimiter.
fn scans_delimiter(meaning: &Meaning) -> bool {
    matches!(meaning.prim(), Some(Primitive::Mode(ModeCmd::LeftRight { .. })))
}

fn meaning_of(analysis: &Analysis, name: &str) -> Meaning {
    analysis.interner.lookup(name).map_or(Meaning::Undefined, |sym| analysis.env.meaning(sym))
}

// chktex warnings 45 and 46: `Use \[ ... \] instead of $$ ... $$.` and
// `Use \( ... \) instead of $ ... $.`

fn math_shift_dollars(report: &mut Report) {
    let view = report.text();
    let edits = report.edits();
    let mut files = Files::default();
    let mut seen = HashSet::default();
    let mut findings = Vec::new();
    let split: Vec<Region> = regions(view)
        .into_iter()
        .flat_map(|whole| files.get(&edits, whole.first.file).map(|lexed| split_displays(view, lexed, whole)))
        .flatten()
        .collect();
    for region in split {
        let Some(lexed) = files.get(&edits, region.first.file) else { continue };
        let Some(open) = opening(lexed, &region) else { continue };
        if !seen.insert((region.first.file, lexed.tokens[open.start].start)) {
            continue;
        }
        // A script's group is inner math under `$$`, so the math shift count, not the mode, tells the display.
        // Inline `$ … $` sets the same as `\( … \)`. Only `$$`, which ignores `fleqn` and `leqno`, is noted.
        if open.len() != 2 {
            continue;
        }
        let (open_as, close_as) = ("\\[", "\\]");
        let at = lexed.tokens[open.start].start;
        let edit = closing(lexed, &region).filter(|close| close.len() == open.len()).map(|close| {
            vec![
                replace(lexed.path.clone(), at, lexed.tokens[open.end - 1].end, open_as),
                replace(lexed.path.clone(), lexed.tokens[close.start].start, lexed.tokens[close.end - 1].end, close_as),
            ]
        });
        // at a paragraph's start `\[` sets a first line of its own (`\nointerlineskip\makebox`, ltmath.dtx)
        let starts = report.analysis.facts.text.par_starts.iter().any(|(start, _)| *start as usize == region.start);
        let applicability = if starts { Applicability::Unsafe } else { Applicability::Safe };
        findings.push((span_at(region.first.file, at), open_as, close_as, edit, applicability));
    }
    for (span, open, close, edit, applicability) in findings {
        report.add_fix_as(
            Severity::Info,
            span,
            "display",
            format!("$$ … $$ is plain TeX's display math, where LaTeX spells it `{open} … {close}`"),
            Fix::new(format!("write `{open} … {close}`"), applicability, edit),
        );
    }
}

/// A region cut where two math shifts stand side by side between two set characters: the run saw one
/// display close and the next open there (`$$ a $$ $$ b $$`), so each gets its own delimiters.
fn split_displays(view: &View, lexed: &Lexed, whole: Region) -> Vec<Region> {
    let mut out: Vec<Region> = Vec::new();
    let mut previous = None;
    for i in whole.start..whole.end {
        let Some(span) = view.span(i) else { continue };
        let cut = previous.is_some_and(|before: Span| {
            let (from, to) = (lexed.at(Pos::of(before)) + 1, lexed.at(Pos::of(span)));
            (from..to.min(from + lexed.near)).any(|k| lexed.shift(k) && lexed.shift(k + 1))
        });
        match out.last_mut().filter(|_| !cut) {
            Some(last) => {
                last.end = i + 1;
                last.last = span;
            }
            None => out.push(Region {
                start: i,
                end: i + 1,
                first: span,
                last: span,
                after: previous.or(whole.after),
                ..whole
            }),
        }
        previous = Some(span);
    }
    out
}

/// The last run of math shift characters between the character set before the region and its first character.
fn opening(lexed: &Lexed, region: &Region) -> Option<std::ops::Range<usize>> {
    let from = match region.after {
        Some(before) => lexed.at(Pos::of(before)),
        None => lexed.at(Pos::new(region.first.line, 1)),
    };
    let stop = lexed.at(Pos::of(region.first));
    let mut run: Option<std::ops::Range<usize>> = None;
    for index in from..stop.min(from + lexed.near) {
        match (lexed.shift(index), run.take()) {
            (true, Some(range)) if range.end == index => run = Some(range.start..index + 1),
            (true, _) => run = Some(index..index + 1),
            (false, keep) => run = keep,
        }
    }
    run.filter(|range| range.end == stop || !lexed.shift(range.end))
}

/// The first run of math shift characters after the region's last character.
fn closing(lexed: &Lexed, region: &Region) -> Option<std::ops::Range<usize>> {
    let from = lexed.exactly(Pos::of(region.last))? + 1;
    let start = (from..(from + lexed.near).min(lexed.tokens.len())).find(|index| lexed.shift(*index))?;
    let mut end = start;
    while lexed.shift(end) {
        end += 1;
    }
    Some(start..end)
}

// chktex warnings 3 and 25: `You should enclose the previous parenthesis
// with '{}'.` and `You might wish to put this between a pair of '{}'`.

/// A script the source spells in a way TeX does not read as written.
struct Script {
    /// A note where the usual notation looks the same (`(a+b)^2`, `x_ij` for a product).
    severity: Severity,
    span: Span,
    name: &'static str,
    message: String,
    fix: String,
    edits: Option<Vec<Edit>>,
}

fn math_script_braces(report: &mut Report) {
    let analysis = report.analysis();
    let view = report.text();
    let edits = report.edits();
    let mut files = Files::default();
    let mut seen = HashSet::default();
    let mut findings = Vec::new();
    for region in regions(view) {
        let Some(lexed) = files.get(&edits, region.first.file) else { continue };
        let (from, to) = (lexed.at(Pos::of(region.first)), lexed.at(Pos::of(region.last)));
        for k in from..=to.min(lexed.tokens.len().saturating_sub(1)) {
            let Some(Tok::Chr(script, Catcode::Sup | Catcode::Sub)) = lexed.tokens.get(k).map(|l| l.tok) else {
                continue;
            };
            if !seen.insert((region.first.file, lexed.tokens[k].start))
                || !lexed.read_as_script(view, region.first.file, k)
            {
                continue;
            }
            findings.extend(previous_bracket(analysis, lexed, k).map(|bracket| Script {
                severity: Severity::Info,
                span: span_at(region.first.file, lexed.tokens[k - 1].start),
                name: "bracket",
                message: format!(
                    "script on a bracket only: `{script}` attaches only to the `{bracket}` before it, not to what that bracket closes"
                ),
                fix: format!("enclose the bracketed group in `{{}}` before the `{script}`"),
                edits: None,
            }));
            let run = script_run(lexed, k + 1);
            if run.len() < 2 {
                continue;
            }
            let (start, end) = (lexed.tokens[run.start].start, lexed.tokens[run.end - 1].end);
            let spelling: String = run.clone().filter_map(|i| character(&lexed.tokens[i])).collect();
            findings.push(Script {
                severity: if digit(lexed, run.start) { Severity::Warning } else { Severity::Info },
                span: span_at(region.first.file, start),
                name: "script",
                message: format!(
                    "script needs braces: `{script}` takes one token, so `{script}{spelling}` sets only `{}` as the script",
                    spelling.chars().next().unwrap_or(' ')
                ),
                fix: format!("write `{script}{{{spelling}}}`"),
                edits: Some(vec![
                    insert(lexed.path.clone(), start, "{"),
                    insert(lexed.path.clone(), end, "}"),
                ]),
            });
        }
    }
    for finding in findings {
        let fix = Fix::new(finding.fix, Applicability::Unsafe, finding.edits);
        report.add_fix_as(finding.severity, finding.span, finding.name, finding.message, fix);
    }
}

fn character(lexeme: &Lexeme) -> Option<char> {
    match lexeme.tok {
        Tok::Chr(c, Catcode::Letter | Catcode::Other) => Some(c),
        _ => None,
    }
}

/// The closing bracket right before the script at `k`, if one character and not set by a `\left`-family command.
fn previous_bracket(analysis: &Analysis, lexed: &Lexed, k: usize) -> Option<String> {
    let previous = lexed.tokens.get(k.checked_sub(1)?)?;
    let bracket = match previous.tok {
        Tok::Chr(c @ (')' | ']'), Catcode::Other) => c.to_string(),
        Tok::Cs(_) => format!("\\{}", lexed.name(k - 1).filter(|name| *name == "}")?),
        _ => return None,
    };
    // `\left( … \right)` is one atom that the script attaches to.
    let opened =
        k.checked_sub(2).and_then(|j| lexed.name(j)).is_some_and(|name| scans_delimiter(&meaning_of(analysis, name)));
    (!opened).then_some(bracket)
}

fn digit(lexed: &Lexed, at: usize) -> bool {
    lexed.tokens.get(at).and_then(character).is_some_and(|c| c.is_ascii_digit())
}

/// The characters after a `^` or `_` that read as one unit, though TeX takes the first alone: a number (`12`, `1.5`),
/// or a word. A letter ends a number: `H_2O` sets as meant.
fn script_run(lexed: &Lexed, from: usize) -> std::ops::Range<usize> {
    let start = lexed.skip_spaces(from);
    let character = |at: usize| lexed.tokens.get(at).and_then(character);
    let number = digit(lexed, start);
    let mut end = start;
    while match number {
        true => digit(lexed, end) || character(end) == Some('.') && digit(lexed, end + 1),
        false => character(end).is_some_and(char::is_alphanumeric),
    } {
        end += 1;
    }
    start..end
}

// chktex warning 43: `'%s' is normally not followed by '%c'.`

/// The brace that closes the group the one at `at` opens, or opens the one it closes.
fn partner(lexed: &Lexed, at: usize) -> Option<usize> {
    let step = |k: usize| match lexed.tokens[k].tok {
        Tok::Chr(_, Catcode::Begin) => 1i32,
        Tok::Chr(_, Catcode::End) => -1,
        _ => 0,
    };
    let mut depth = 0;
    let mut balanced = |k: &usize| {
        depth += step(*k);
        depth == 0
    };
    match step(at) {
        1 => (at..lexed.tokens.len()).find(|k| balanced(k)),
        -1 => (0..=at).rev().find(|k| balanced(k)),
        _ => None,
    }
}

fn delimiter_not_followed(report: &mut Report) {
    let analysis = report.analysis();
    let view = report.text();
    let edits = report.edits();
    let mut files = Files::default();
    let mut findings = Vec::new();
    for expansion in &analysis.facts.expansions {
        if !view.document(expansion.span.file) || !scans_delimiter(&analysis.env.meaning(expansion.name)) {
            continue;
        }
        let Some(lexed) = files.get(&edits, expansion.span.file) else { continue };
        let Some(index) = lexed.exactly(Pos::of(expansion.span)).filter(|k| lexed.name(*k).is_some()) else { continue };
        let next = lexed.skip_spaces(index + 1);
        let Some(lexeme) = lexed.tokens.get(next) else { continue };
        let (found, replacement) = match lexeme.tok {
            Tok::Chr(c @ ('{' | '}'), Catcode::Begin | Catcode::End) => (c, Some(format!("\\{c}"))),
            Tok::Chr(c, Catcode::Math) => (c, None),
            _ => continue,
        };
        // One brace alone leaves the text unbalanced: both of a pair are written, or none.
        let pair = partner(lexed, next).filter(|&other| {
            let before = (0..other).rev().find(|&k| lexed.skip_spaces(k) == k);
            let name = before.and_then(|k| lexed.name(k));
            name.is_some_and(|n| scans_delimiter(&meaning_of(analysis, n)))
        });
        let edit = replacement.clone().zip(pair).map(|(replacement, other)| {
            let (other, brace) = (&lexed.tokens[other], if found == '{' { "\\}" } else { "\\{" });
            let write = |l: &Lexeme, text: &str| replace(lexed.path.clone(), l.start, l.end, text.to_string());
            vec![write(lexeme, &replacement), write(other, brace)]
        });
        let name = report.cs(expansion.name);
        let fix = match replacement {
            Some(_) if pair.is_some() => "write `\\{` and `\\}`".to_string(),
            Some(_) => format!("write `\\{found}`"),
            None => format!("give `{name}` a delimiter, or `.` for none"),
        };
        findings.push((
            expansion.span,
            format!("missing delimiter after `{name}`: `{found}` is not one, so TeX inserts `.` and sets nothing"),
            fix,
            edit,
        ));
    }
    for (span, message, fix, edit) in findings {
        report.add_fix(span, "delimiter", message, Fix::new(fix, Applicability::Unsafe, edit));
    }
}

// chktex warning 16: `Mathmode still on at end of LaTeX file.`

fn math_still_open(report: &mut Report) {
    use crate::analysis::facts::Severity as Seen;
    let analysis = report.analysis();
    let fix = Some("close the formula".to_string());
    // The `\par` that turned math mode on. On an approximated path it may not be TeX's: the first of those, if no other.
    let raised = || analysis.facts.diagnostics.iter().filter(|d| d.code == "missing-dollar");
    let mut raised: Vec<_> = match raised().any(|d| d.severity == Seen::Warning) {
        true => raised().filter(|d| d.severity == Seen::Warning).collect(),
        false => raised().take(1).collect(),
    };
    let found = !raised.is_empty();
    // Each paragraph starts out of math, so it has a fault of its own; within one, the first `$` TeX puts in turns the rest.
    let mut paragraphs = crate::fixed::HashSet::default();
    raised.retain(|d| {
        let at = d.opened.or(d.origin).unwrap_or(d.span);
        paragraphs.insert((at.file, paragraph_start(report, at)))
    });
    for d in raised {
        let end = d.origin.unwrap_or(d.span);
        // The `$` TeX itself inserted for an earlier error has no character to blame: that error is reported.
        let opened = d.opened;
        if inserted_dollar_before(report, opened.unwrap_or(end), end) {
            continue;
        }
        let on = opened.map(|_| format!(" on line {}", end.line)).unwrap_or_default();
        let mut message = format!("math mode was still on where the paragraph ended{on}: {}", d.message);
        let severity = match d.severity {
            Seen::Warning => Severity::Error,
            _ => {
                message.push_str(" (the analysis approximated on the way: may not be TeX's)");
                Severity::Warning
            }
        };
        report.add_as(severity, opened.unwrap_or(end), "unclosed", message, fix.clone());
    }
    if found {
        return;
    }
    // A run stopped by a limit did not reach the end of the text, and an argument that swallowed the end is the fault.
    let swallowed =
        |d: &crate::analysis::facts::Diagnostic| d.code == "runaway-argument" && d.message.starts_with("File ended");
    let cut = analysis.facts.diagnostics.iter().any(|d| d.code == "budget-exhausted" || swallowed(d));
    if !analysis.coverage().ended() || cut {
        return;
    }
    // `\end` in math mode is `Missing $` (tex.web § 1047), raised above: a job that ran it closed its formulas.
    // plain's `\bye` and LaTeX's `\end{document}` both run it.
    if analysis.facts.job_ended {
        return;
    }
    let view = report.text();
    let Some(last) = view.ours().next_back() else { return };
    let modes = view.modes(last);
    if !modes.meets(Modes::ANY_MATH) {
        return;
    }
    let Some(span) = view.span(last) else { return };
    let message = "math mode was still on where the document's text ended";
    // On a path where the mode may differ, TeX may not be in math there.
    match modes.within(Modes::ANY_MATH) {
        true => report.add(span, "unclosed", message.into(), fix),
        false => report.add_as(Severity::Warning, span, "unclosed", format!("{message} (may not be)"), fix),
    }
}

/// The blank line before `at`, 0 for none. `None` where the text is not at hand.
fn paragraph_start(report: &Report, at: Span) -> Option<u32> {
    let (_, text) = report.edits().text(at.file)?;
    Some((1..at.line).rev().find(|&line| text.line(line).trim().is_empty()).unwrap_or(0))
}

/// Whether TeX inserted a `$` (`Missing $ inserted`) in the paragraph of `at`, where the formula opened, up to it or
/// before `end`, where the paragraph ended. That may be in a package file, or at a line before `at` (a body set again).
fn inserted_dollar_before(report: &Report, at: Span, end: Span) -> bool {
    let Some(from) = paragraph_start(report, at) else { return false };
    let to = if end.file == at.file { at.line.max(end.line.saturating_sub(1)) } else { at.line };
    let analysis = report.analysis;
    analysis.facts.occurrences.iter().any(|o| {
        o.span.file == at.file
            && o.span.line > from
            && o.span.line <= to
            && o.key.starts_with("Missing $ inserted")
            && crate::linter::shared::is_error(analysis, o)
    })
}

// chktex warning 49: `Expected math mode to be %s here.`

/// LaTeX's four math delimiters, the mode each needs and whether it must be in it (source2e, ltmath.dtx).
const DELIMITERS: [(&str, Modes, bool); 4] = [
    ("(", Modes::ANY_MATH, false),
    ("[", Modes::ANY_MATH, false),
    (")", Modes::MATH, true),
    ("]", Modes::DISPLAY_MATH, true),
];

fn math_mode_mismatch(report: &mut Report) {
    let analysis = report.analysis();
    let wanted: Vec<(Sym, Modes, bool)> = DELIMITERS
        .iter()
        .filter(|(name, _, _)| analysis.defined(name))
        .filter_map(|(name, modes, on)| Some((analysis.interner.lookup(name)?, *modes, *on)))
        .collect();
    // Only a use that raised the error counts: an expansion-only context (`\edef`, `\write`) never runs `\@badmath`.
    // One in a macro's text raises it at the call.
    let mut errors: HashMap<Span, bool> = HashMap::default();
    for o in analysis.facts.occurrences.iter().filter(|o| o.key.contains("Bad math environment delimiter")) {
        for at in std::iter::once(o.span).chain(report.index().in_body(o)) {
            *errors.entry(at).or_insert(false) |= o.certain;
        }
    }
    let mut seen = HashSet::default();
    let mut findings = Vec::new();
    for expansion in &analysis.facts.expansions {
        let Some((_, modes, on)) = wanted.iter().find(|(sym, _, _)| *sym == expansion.name) else { continue };
        let mode = expansion.mode;
        if !errors.contains_key(&expansion.span) || !seen.insert(expansion.span) {
            continue;
        }
        // a title is also written to a file, in another mode than the one it is set in
        let known = mode.is_known() && !mode.is_empty() && mode.meets(*modes) != *on;
        let ran =
            if known { format!(", and the run was in {} mode", mode.names().join(" or ")) } else { String::new() };
        let name = report.cs(expansion.name);
        let state = match on {
            true => "on",
            false => "off",
        };
        findings.push((
            expansion.span,
            format!(
                "`{name}` expects math mode to be {state} here{ran}: \
                 a real run reports `Bad math environment delimiter`"
            ),
        ));
    }
    for (span, message) in findings {
        // The run reached `\@badmath` here: this is the error itself.
        let severity = match errors.get(&span) == Some(&true) {
            true => Severity::Error,
            false => Severity::Info,
        };
        let fix = "pair each math delimiter with its own partner";
        report.add_as(severity, span, "delimiter", message, Some(fix.into()));
    }
}

// chktex warning 35: `You should perhaps use 'cmd' instead.`

fn math_operator_name(report: &mut Report) {
    let analysis = report.analysis();
    let view = report.text();
    let edits = report.edits();
    let mut findings = Vec::new();
    for region in regions(view) {
        let mut i = region.start;
        while i < region.end {
            if !view.char_at(i).is_some_and(char::is_alphabetic) {
                i += 1;
                continue;
            }
            let mut end = i + 1;
            while end < region.end && view.char_at(end).is_some_and(char::is_alphabetic) && view.joined(end) {
                end += 1;
            }
            if end - i > 1 {
                findings.extend(operator(analysis, view, &edits, i..end));
            }
            i = end;
        }
    }
    for finding in findings {
        report.rewrite(finding);
    }
}

/// The command setting `range`'s letters as an operator, if the document defines one and the letters were typed, not passed as an argument.
fn operator(analysis: &Analysis, view: &View, edits: &Edits, range: std::ops::Range<usize>) -> Option<Rewrite> {
    let word = view.slice(range.clone());
    let (first, _) = view.literal(range.clone())?;
    if in_argument(edits, first) || !sets_letters(analysis, word) {
        return None;
    }
    let name = format!("\\{word}");
    let word = view.shown(range.clone());
    let message = format!(
        "operator name in math italic: `{word}` is a product of {} variables, where `\\{word}` sets one upright operator",
        range.len()
    );
    Some(Rewrite::new(range, "operator", message, name))
}

/// Whether the letters at `span` are a command's argument (`\DeclareMathOperator{\argmin}{arg\,min}`,
/// `\frac{ab}{c}`): the innermost open brace follows a name or another argument. The command sets them, not the document.
fn in_argument(edits: &Edits, span: Span) -> bool {
    let Some((_, text)) = edits.text(span.file) else { return false };
    let line = text.columns(span.line);
    let mut depth = 0usize;
    for i in (0..(span.col as usize).saturating_sub(1).min(line.len())).rev() {
        match line[i] {
            '}' => depth += 1,
            '{' if depth > 0 => depth -= 1,
            // `x_{sin}`: a script's group sets what it holds
            '{' if i > 0 && matches!(line[i - 1], '_' | '^') => return false,
            // A brace right before the letters is passed on as it was.
            '{' => {
                return i + 2 == span.col as usize
                    || i > 0 && (line[i - 1].is_alphabetic() || matches!(line[i - 1], '}' | ']' | '*'));
            }
            '$' if depth == 0 => return false,
            _ => {}
        }
    }
    false
}

/// Whether `\word` is defined here and its body sets exactly those letters, following the name `\protect` guards in
/// it (source2e, ltdefns.dtx).
fn sets_letters(analysis: &Analysis, word: &str) -> bool {
    let body = |name: &str| meaning_of(analysis, name).as_macro().filter(|m| m.arity() == 0).cloned();
    let Some(mac) = body(word) else { return false };
    let guarded = format!("{word} ");
    let guards = mac.replacement_text.iter().filter_map(Token::cs).any(|s| analysis.interner.name(s) == guarded);
    let sets = |mac: &crate::engine::tex::MacroDef| {
        body_sets(&mac.replacement_text, word) && reaches_mathop(analysis, &mac.replacement_text)
    };
    sets(&mac) || guards && body(&guarded).is_some_and(|m| sets(&m))
}

/// Whether a replacement text reaches `\mathop` (The TeXbook, chapter 17) through the macros it names.
/// `\log` does, `\section` does not although its body holds the word `section`. A body that also reaches
/// `\mathaccent` is an accent (`\vec` is `\mathaccentV{vec}17E`), not an operator.
fn reaches_mathop(analysis: &Analysis, body: &[Token]) -> bool {
    use crate::engine::builtins::Syntax;
    let accents: Vec<Sym> = ["mathaccent", "Umathaccent"].iter().filter_map(|n| analysis.interner.lookup(n)).collect();
    let mut operator = false;
    let accent = crate::linter::shared::reaches(analysis, body, &mut |sym, meaning| {
        operator |= meaning.prim() == Some(Primitive::Command(Syntax::MathComp(1)));
        accents.contains(&sym).then_some(true)
    });
    operator && !accent
}

/// Whether a replacement text holds `word` as one run of character tokens.
fn body_sets(body: &[Token], word: &str) -> bool {
    let mut run = String::new();
    for token in body {
        match token.tok {
            Tok::Chr(c, Catcode::Letter | Catcode::Other) => run.push(c),
            _ if run == word => return true,
            _ => run.clear(),
        }
    }
    run == word
}

// chktex warning 11: `You should use '%s' to achieve an ellipsis.`

fn ellipsis_dots(report: &mut Report) {
    let analysis = report.analysis();
    let view = report.text();
    let plain = match analysis.defined("dots") {
        true => "\\dots",
        false => "\\ldots",
    };
    let centered = analysis.defined("cdots").then_some("\\cdots");
    let mut findings = Vec::new();
    let mut done = 0;
    for (i, _) in view.find(|c| c == '.') {
        let dots = || (i + 1..i + 3).all(|j| view.char_at(j) == Some('.') && view.joined(j));
        if i < done || !dots() || !view.is_prose_or_formula(i) {
            continue;
        }
        let want = match view.math(i) {
            false => Some(plain),
            true => centered.filter(|_| beside_operator(view, i, &analysis.settings.lints.ellipsis_dots.center)),
        };
        findings.push((i..i + 3, want));
        done = i + 3;
    }
    for (range, want) in findings {
        let finding = match want {
            Some(want) => {
                let message = format!("three periods, not an ellipsis: `{want}` sets one");
                Rewrite::new(range, "ellipsis", message, want).fix(format!("write `{want}`"))
            }
            None => Rewrite::told(
                range,
                "ellipsis",
                "three periods set three periods, where an ellipsis belongs".to_string(),
                "write `\\cdots` between operators, `\\ldots` between terms",
            ),
        };
        report.rewrite(finding);
    }
}

/// The slip of two marks set side by side, `None` if none: the second of two equal ones or after `?` and `!`, else the first.
fn extra_mark(a: char, b: char) -> Option<usize> {
    match (a, b) {
        ('.', '.') | (',', ',') | (';', ';') | ('?' | '!', '.') => Some(1),
        (',' | ';' | ':', '.') => Some(0),
        _ => None,
    }
}

fn doubled_punctuation(report: &mut Report) {
    let view = report.text();
    let mut findings = Vec::new();
    for (i, a) in view.find(|c| crate::linter::text::PUNCTUATION.contains(c)) {
        let Some(b) = view.char_at(i + 1) else { continue };
        let Some(extra) = extra_mark(a, b) else { continue };
        // Three or more periods are an ellipsis, left to `ellipsis-dots`.
        let (left, right) = (view.left(i, 1), view.right(i + 2));
        if a == '.' && (left == Some('.') || right == Some('.')) {
            continue;
        }
        // `1..n` and `a..z` are ranges.
        let alnum = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
        if a == '.' && alnum(left) && alnum(right) {
            continue;
        }
        // T1 joins `,,` into `„`, which is right only where a word starts
        let joins = view.in_ligature(i);
        let opens = !alnum(left) && right.is_some_and(|c| !c.is_whitespace());
        if !view.beside(i + 1) || !view.is_word_prose(i) || !view.is_word_prose(i + 1) || joins && opens {
            continue;
        }
        findings.push((i + extra, format!("{a}{b}"), joins));
    }
    for (at, pair, joins) in findings {
        let sets = match joins {
            true => "becomes an opening quotation mark in this font",
            false => "sets two marks in a row",
        };
        let message = format!("doubled punctuation: `{pair}` {sets}, where one mark belongs");
        let gone = view.char_at(at).unwrap_or_default();
        report.rewrite(Rewrite::new(at..at + 1, "doubled", message, "").fix(format!("delete the extra `{gone}`")));
    }
}

/// Whether a chktex `CenterDots` character stands beside the dots.
fn beside_operator(view: &View, at: usize, center: &str) -> bool {
    let sides = [view.before(at), view.after(at + 3)];
    sides.into_iter().flatten().any(|(_, c)| center.contains(c))
}

// chktex warning 29: `$\times$ may look prettier here.`

fn dimension_times(report: &mut Report) {
    let view = report.text();
    let mut findings = Vec::new();
    for (i, _) in view.find(|c| c == 'x') {
        if i == 0 || i + 1 >= view.len() || !view.is_prose_or_formula(i) {
            continue;
        }
        let Some(dimension) = between_numbers(view, i).or_else(|| factor(view, i)) else { continue };
        findings.push((
            i,
            match view.math(i) {
                true => "\\times",
                false => "$\\times$",
            },
            dimension,
        ));
    }
    for (at, want, dimension) in findings {
        let message = format!(
            "x instead of a times sign: `{dimension}` sets the letter x, where `{want}` sets a multiplication sign"
        );
        report.rewrite(Rewrite::new(at..at + 1, "times", message, want));
    }
}

/// The first character set after a display, skipping the spaces and equation number the class adds.
fn following(view: &View, from: usize, after: usize) -> Option<(usize, char)> {
    let at = (from..view.len().min(from + after))
        .find(|i| view.char_at(*i).is_some_and(|c| c != ' ') && view.is_ours(*i))?;
    Some((at, view.char_at(at)?))
}

/// `2x` as a word of its own: a factor, which `2\times` says. Not `0x`, which starts a hexadecimal number.
fn factor(view: &View, at: usize) -> Option<String> {
    let start = view.word_range_before(at).start;
    let number = view.slice(start..at);
    let digits = number.starts_with(|c: char| c.is_ascii_digit())
        && number.chars().all(|c| c.is_ascii_digit() || matches!(c, '.' | ','));
    let ends = view.char_at(at + 1).is_none_or(|c| matches!(c, ' ' | '~' | ')' | ',' | ';'));
    let whole = digits && number != "0" && ends && !view.math(at) && (start + 1..=at).all(|i| view.joined(i));
    whole.then(|| view.shown(start..at + 1))
}

/// The number, the x and the number, when digits stand on both sides of `at` and TeX sets them as one run.
fn between_numbers(view: &View, at: usize) -> Option<String> {
    let (left, _) = view.before(at).filter(|(_, c)| c.is_ascii_digit())?;
    let (right, _) = view.after(at + 1).filter(|(_, c)| c.is_ascii_digit())?;
    if !(left + 1..=right).all(|i| view.joined(i)) {
        return None;
    }
    let start = left + 1 - view.word_before(left + 1).chars().count();
    // `0x41` is a hexadecimal number.
    if view.slice(start..at) == "0" {
        return None;
    }
    // A letter before the digits makes one identifier (`w120x5`), not a dimension.
    if view.char_at(start).is_some_and(char::is_alphabetic) {
        return None;
    }
    let end = right + view.word_after(right).chars().count();
    Some(view.shown(start..end))
}

// chktex warning 40: `You should put punctuation outside inner/inside
// display math mode.`

fn math_punctuation(report: &mut Report) {
    let view = report.text();
    let after = report.analysis().settings.conventions.math.after;
    let mut findings = Vec::new();
    for region in regions(view) {
        let last = region.end - 1;
        match region.mode {
            Modes::MATH => {
                // A `!` in math is a factorial (`$n!$`).
                let Some(c) = view.char_at(last).filter(|c| *c != '!' && PUNCTUATION.contains(*c)) else { continue };
                // A `.` or `?` followed by lowercase text ends no sentence: it belongs to the formula (`$use?$`).
                let goes_on =
                    following(view, region.end, after).is_some_and(|(i, next)| next.is_lowercase() && !view.math(i));
                if matches!(c, '.' | '?') && goes_on {
                    let range = view.word_range_before(last);
                    if range.len() > 1 {
                        findings.push((last, c, false, Some(format!("{}{c}", view.shown(range)))));
                    }
                    continue;
                }
                findings.push((last, c, false, None));
            }
            Modes::DISPLAY_MATH => {
                let outside =
                    following(view, region.end, after).filter(|(i, c)| PUNCTUATION.contains(*c) && !view.math(*i));
                findings.extend(outside.map(|(i, c)| (i, c, true, None)));
            }
            _ => {}
        }
    }
    let sources = report.edits().sources;
    for (at, c, display, name) in findings {
        let Some(span) = view.span(at) else { continue };
        // The mark must be the author's, written before the closing `$` or `\)`: siunitx's `group-separator={,}` is not.
        let written = || {
            let text = sources.get(report.analysis.file_name(span.file))?;
            let rest = text.body().get(text.offset(crate::linter::fix::Pos::new(span.line, span.col))?..)?;
            let after = rest.strip_prefix(c)?;
            Some(after.starts_with('$') || after.starts_with("\\)"))
        };
        if !display && written() != Some(true) {
            continue;
        }
        if let Some(name) = name {
            report.add(
                span,
                "name",
                format!("name set as a product: `{name}` is a name, yet math sets its letters as variables and `{c}` as a mark"),
                Some(format!("set it as one name: `\\mathit{{{name}}}`, or a command of your own such as `\\newcommand\\edge[1]{{\\mathit{{#1}}}}`")),
            );
            continue;
        }
        let (is, belongs) = match display {
            true => ("after the display", "inside it"),
            false => ("inside the formula", "after the closing delimiter"),
        };
        report.add(
            span,
            match display {
                true => "display",
                false => "inline",
            },
            format!("`{c}` is set {is}, where it belongs {belongs}"),
            Some(format!("move the `{c}` {belongs}")),
        );
    }
}
