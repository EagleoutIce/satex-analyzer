//! Quotation marks, read off the characters the run set rather than off the
//! source: which mark opens, which closes, whether the two agree, and what
//! the encoding and the document language make of them.

use crate::linter::fix::{Applicability, Fix};
use crate::linter::shared::loaded;
use crate::linter::text::{PUNCTUATION, Rewrite, View};
use crate::linter::{Category, Ref, Report, Rule, Severity, Source};

pub static RULES: &[Rule] = &[
    Rule {
        code: "wrong-quote-character",
        since: "0.2.0",
        category: Category::Style,
        severity: Severity::Warning,
        summary: "wrong character used as a quote",
        explanation: "\
TeX sets a quotation from two backticks and two apostrophes, which the
font's ligature program pairs into the marks (The TeXbook, chapter 2).

What a straight `\"` sets depends on the encoding it is set in: OT1 has a
right double quote there, T1 and TU the typewriter one.  `´` is an acute
accent, not the apostrophe `'`.  A prime in math is never reported, and these
checks are silent where the text is set under a `\\languagename` that is not
English.  There a shorthand `\"` that eats the space after it is reported as
command-terminated-space.

German and some other languages (`conventions.quotes.low`) open a quotation with
„ and close it with the mark that opens an English one.  There the two backticks at
the start of a word are reported.

Fix by opening with two backticks and closing with two apostrophes, or with
`\\enquote{…}` from csquotes.",
        references: &[
            Ref { source: Source::Chktex, at: "18" },
            Ref { source: Source::Chktex, at: "19" },
            Ref { source: Source::TeXbook, at: "chapter 2" },
        ],
        fixes: &[Applicability::Unsafe],
        engines: &[],
        run: wrong_quote_character,
    },
    Rule {
        code: "quote-direction",
        since: "0.2.0",
        category: Category::Style,
        severity: Severity::Warning,
        summary: "quotation mark points the wrong way",
        explanation: "\
A backtick opens a quotation and an apostrophe closes it (The TeXbook, chapter 2).
A mark the other way round sets the wrong glyph, and `` `' `` sets an empty
quotation.

satex reads the direction from the characters around the mark in the typeset
text.  An apostrophe inside a word, an elision such as `'90s`, and a prime in
math are left alone, and `` `{}` `` counts as two marks because the group
stops the ligature.

Fix by turning the mark the right way round.",
        references: &[
            Ref { source: Source::Chktex, at: "32" },
            Ref { source: Source::Chktex, at: "33" },
            Ref { source: Source::Chktex, at: "34" },
            Ref { source: Source::TeXbook, at: "chapter 2" },
        ],
        fixes: &[Applicability::Unsafe],
        engines: &[],
        run: quote_direction,
    },
    Rule {
        code: "quote-ligature",
        since: "0.2.0",
        category: Category::Style,
        severity: Severity::Info,
        summary: "quotes run together",
        explanation: "\
Three backticks in a row set a left double quote followed by a left single
quote, glued together (The TeXbook, chapter 2).  The reader cannot tell which
quotation is the outer one.

satex counts only marks TeX really joined, so a group between two of them
already keeps them apart and the rule says nothing.

Fix by putting a thin space `\\,` between the double mark and the single one,
with the double mark on the outside.",
        references: &[Ref { source: Source::Chktex, at: "23" }, Ref { source: Source::TeXbook, at: "chapter 2" }],
        fixes: &[Applicability::Unsafe],
        engines: &[],
        run: quote_ligature,
    },
    Rule {
        code: "quote-punctuation",
        since: "0.2.0",
        category: Category::Style,
        severity: Severity::Info,
        summary: "punctuation inside the quote",
        explanation: "\
Under the logical convention the closing mark comes directly after the
quoted words, and punctuation that belongs to the sentence stands outside
it.  A full stop written before the closing mark puts it inside the
quotation, which claims the stop was part of what was quoted.  American practice is the other way round,
which is why chktex has this check off by default and satex reports it as a
suggestion.

Fix by moving the punctuation after the closing mark.",
        references: &[Ref { source: Source::Chktex, at: "38" }],
        fixes: &[Applicability::Unsafe],
        engines: &[],
        run: quote_punctuation,
    },
    Rule {
        code: "csquotes-available",
        since: "0.2.0",
        category: Category::Style,
        severity: Severity::Info,
        summary: "hand-set quotes, csquotes not loaded",
        explanation: "\
`\\enquote{…}` sets the marks the current language wants, nests an inner
quotation inside an outer one, and keeps one spelling for the whole document
([csquotes](https://ctan.org/pkg/csquotes) § 3.1).

The rule fires where the run set quotation marks itself and csquotes is not
loaded.  Apostrophes inside a word and primes in math do not count.

Fix by loading `\\usepackage{csquotes}` and writing `\\enquote{…}`.",
        references: &[Ref { source: Source::Chktex, at: "18" }, Ref { source: Source::Csquotes, at: "3.1" }],
        fixes: &[Applicability::Unsafe],
        engines: &[],
        run: csquotes_available,
    },
];

/// Which quotation character a mark is made of.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Left,
    Right,
    /// A run holding both.
    Mixed,
    /// `„`, which the font makes of `,,`: German opens with it and closes with ``` `` ```.
    Low,
    Straight,
    /// An acute accent, U+00B4.
    Acute,
}

/// Where the mark stands in the sentence, decided by its neighbors.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Side {
    Open,
    Close,
    /// Neither: an apostrophe, an elision, a mark the run cannot place.
    Inside,
}

struct Mark {
    start: usize,
    end: usize,
    kind: Kind,
    side: Side,
    /// The width of the opening run this mark closes, when one is open.
    closes: Option<usize>,
}

impl Mark {
    fn len(&self) -> usize {
        self.end - self.start
    }
}

/// Marks set in English: by the `\languagename` each character was set in, or `english` if unknown.
fn english_marks(report: &Report) -> Vec<Mark> {
    let (view, english) = (report.text(), &report.analysis.settings.conventions.quotes.english);
    let in_english = |m: &Mark| match view.font(m.start).map(|f| f.language.trim()).filter(|l| !l.is_empty()) {
        Some(name) => english.iter().any(|dialect| dialect.eq_ignore_ascii_case(name)),
        None => true,
    };
    marks(report).into_iter().filter(in_english).collect()
}

/// The opening ``` `` ``` set in a language that opens with `„` (`conventions.quotes.low`).
fn english_in_german(report: &Report) -> Vec<Rewrite> {
    let (view, low) = (report.text(), &report.analysis.settings.conventions.quotes.low);
    let enquote = loaded(report.analysis, "csquotes");
    let opened = marks(report).into_iter().filter(|m| (m.kind, m.side, m.len()) == (Kind::Left, Side::Open, 2));
    let told = |m: Mark| {
        let language = view.font(m.start).map(|f| f.language.trim().to_string())?;
        low.iter().any(|l| l.eq_ignore_ascii_case(&language)).then_some(())?;
        let message = format!("an English quotation mark opens a quotation, where {language} opens with „");
        let fix = match enquote {
            true => "write `\\enquote{…}`, which knows the language",
            false => "write `\\enquote{…}` from csquotes, which knows the language",
        };
        Some(Rewrite::told(m.start..m.end, "language", message, fix))
    };
    opened.filter_map(told).collect()
}

/// `'90s` and `rock 'n' roll`: an elision, not the start of a quotation.
fn elision(view: &View, start: usize, end: usize) -> bool {
    if end - start != 1 || view.char_at(start) != Some('\'') {
        return false;
    }
    match view.char_at(end) {
        Some(c) if c.is_numeric() => true,
        _ => {
            let word = view.word_after(end).chars().count();
            (1..=2).contains(&word) && view.char_at(end + word) == Some('\'')
        }
    }
}

/// A mark right after a command's `}` (`\citeauthor{key}'s`), where the text
/// before it is not adjacent in the output.
fn after_command(report: &Report, start: usize) -> bool {
    let view = report.text();
    let (Some(at), Some(before)) = (view.span(start), start.checked_sub(1).and_then(|i| view.span(i))) else {
        return false;
    };
    if (before.file, before.line, before.col + 1) == (at.file, at.line, at.col) {
        return false;
    }
    let text = report.edits().sources.get(report.analysis.file_name(at.file));
    text.is_some_and(|t| (at.col as usize).checked_sub(2).and_then(|i| t.columns(at.line).get(i).copied()) == Some('}'))
}

fn side(report: &Report, start: usize, end: usize) -> Side {
    let view = report.text();
    if elision(view, start, end) || after_command(report, start) {
        return Side::Inside;
    }
    let left = start.checked_sub(1).and_then(|i| view.char_at(i));
    let right = view.char_at(end);
    let after_gap = left.is_none_or(|c| c.is_whitespace() || "([{~".contains(c));
    let before_gap = right.is_none_or(|c| c.is_whitespace() || ")]}~".contains(c) || PUNCTUATION.contains(c));
    match (after_gap, before_gap) {
        (true, false) if right.is_some_and(char::is_alphanumeric) => Side::Open,
        (false, true) if left.is_some_and(|c| c.is_alphanumeric() || PUNCTUATION.contains(c)) => Side::Close,
        _ => Side::Inside,
    }
}

/// The width of an open `„`, no run's.
const LOW: usize = usize::MAX;

/// `the boys' toys` closes nothing: a `'` closes only a `` ` `` run of its width
/// still open. `open` holds the unmatched widths.
fn pair(open: &mut Vec<usize>, mark: &mut Mark) {
    match (mark.kind, mark.side) {
        (Kind::Low, Side::Open) => open.push(LOW),
        (Kind::Left, Side::Close) if open.last() == Some(&LOW) => {
            open.pop();
            mark.side = Side::Inside;
        }
        (Kind::Left, Side::Open) => open.push(mark.len()),
        // The quotation it closes says how wide the mark should have been.
        (Kind::Left, Side::Close) => mark.closes = open.pop(),
        (Kind::Right, Side::Close) => match open.iter().rposition(|width| *width == mark.len()) {
            Some(at) => open.truncate(at),
            None => mark.side = Side::Inside,
        },
        _ => {}
    }
}

/// Every quotation character the run set, in order, runs of `` ` `` and `'`
/// gathered into one mark when TeX joined them.
fn marks(report: &Report) -> Vec<Mark> {
    let view = report.text();
    let mut out = Vec::new();
    let (mut open, mut closers): (Vec<usize>, Vec<usize>) = (Vec::new(), Vec::new());
    let mut done = 0;
    for (i, c) in view.find(|c| matches!(c, '`' | '\'' | '"' | '\u{b4}' | ',')) {
        // A quotation character in code or typewriter text is no quotation.
        if i < done || !view.text_mode(i) || !view.is_text(i) {
            continue;
        }
        let kind = match c {
            '`' | '\'' => {
                let (mut left, mut right) = (c == '`', c == '\'');
                let mut end = i + 1;
                while end < view.len() && view.joined(end) && view.text_mode(end) && view.is_text(end) {
                    match view.char_at(end) {
                        Some('`') => left = true,
                        Some('\'') => right = true,
                        _ => break,
                    }
                    end += 1;
                }
                let kind = match (left, right) {
                    (true, true) => Kind::Mixed,
                    (true, false) => Kind::Left,
                    _ => Kind::Right,
                };
                let mut mark = Mark { start: i, end, kind, side: side(report, i, end), closes: None };
                if (kind, mark.side) == (Kind::Right, Side::Close) {
                    closers.push(out.len());
                }
                pair(&mut open, &mut mark);
                out.push(mark);
                done = end;
                continue;
            }
            ',' if view.char_at(i + 1) != Some(',') || !view.in_ligature(i + 1) => continue,
            ',' => {
                let side = if side(report, i, i + 2) == Side::Open { Side::Open } else { Side::Inside };
                let mut mark = Mark { start: i, end: i + 2, kind: Kind::Low, side, closes: None };
                pair(&mut open, &mut mark);
                out.push(mark);
                done = i + 2;
                continue;
            }
            '"' => Kind::Straight,
            _ => Kind::Acute,
        };
        out.push(Mark { start: i, end: i + 1, kind, side: side(report, i, i + 1), closes: None });
    }
    apostrophes(view, &report.analysis.facts.text.pars, &mut out, &closers);
    out
}

/// `'twas`, `'em`: a `'` opens a quotation only if a `'` of its width closes it
/// later in the same paragraph and sentence. Otherwise it is an apostrophe.
fn apostrophes(view: &View, pars: &[u32], marks: &mut [Mark], closers: &[usize]) {
    let par = |i: usize| pars.partition_point(|&p| p as usize <= i);
    let ends = |a: usize, b: usize| {
        (a..b).any(|k| {
            matches!(view.char_at(k), Some('.' | '?' | '!')) && view.char_at(k + 1).is_some_and(char::is_whitespace)
        })
    };
    for i in 0..marks.len() {
        let m = &marks[i];
        if (m.kind, m.side) != (Kind::Right, Side::Open) {
            continue;
        }
        let close = closers.iter().map(|&j| &marks[j]).find(|c| c.start >= m.end && c.len() == m.len());
        if !close.is_some_and(|c| par(c.start) == par(m.start) && !ends(m.end, c.start)) {
            marks[i].side = Side::Inside;
        }
    }
}

fn emit(report: &mut Report, findings: Vec<Rewrite>) {
    let view = report.text();
    for finding in findings {
        if view.is_ours(finding.range.start) {
            report.rewrite(finding);
        }
    }
}

/// Wrap a replacement in backticks, unless it already holds some.
fn shown(want: &str) -> String {
    match want.contains('`') {
        true => want.to_string(),
        false => format!("`{want}`"),
    }
}

/// How the document should spell the mark instead, given what it loaded.
fn advice(enquote: bool, want: &str) -> String {
    match enquote {
        true => format!("write {}, or `\\enquote{{…}}` from csquotes", shown(want)),
        false => format!("write {}", shown(want)),
    }
}

/// A finding on the mark at `range`: rewritten to `want`, only told where its side is unknown.
fn mark_finding(
    range: std::ops::Range<usize>,
    name: &'static str,
    message: String,
    want: Option<String>,
    enquote: bool,
) -> Rewrite {
    let advice = advice(enquote, want.as_deref().unwrap_or("`` … ''"));
    match want {
        Some(want) => Rewrite::new(range, name, message, want).fix(advice),
        None => Rewrite::told(range, name, message, advice),
    }
}

/// What a run of `n` marks of `kind` is, in words.
fn named(kind: Kind, n: usize) -> String {
    let which = match kind {
        Kind::Left => "opening",
        _ => "closing",
    };
    match n {
        1 => format!("a single {which} quote"),
        2 => format!("a double {which} quote"),
        _ => format!("{n} {which} quotes in a row"),
    }
}

fn wrong_quote_character(report: &mut Report) {
    let analysis = report.analysis;
    let enquote = loaded(analysis, "csquotes");
    let mut findings = Vec::new();
    for mark in english_marks(report) {
        let finding = match mark.kind {
            Kind::Straight => {
                // OT1 has a right double quote at `"`, T1 and TU the typewriter one (fntguide § 5).
                let ot1 = report.text().font(mark.start).is_some_and(|f| &*f.encoding == "OT1");
                let sets = match ot1 {
                    true => "a straight \" sets a right double quote in OT1",
                    false => "a straight \" sets the typewriter double quote, not a quotation mark",
                };
                let (what, want) = match mark.side {
                    Side::Open => (", and this one opens a quotation", Some("``")),
                    Side::Close => (", and this one closes a quotation", Some("''")),
                    Side::Inside => ("", None),
                };
                let message = format!("{sets}{what}");
                mark_finding(mark.start..mark.end, "straight", message, want.map(String::from), enquote)
            }
            // chktex 19 is off by default: an acute accent for an apostrophe.
            Kind::Acute => Rewrite::new(
                mark.start..mark.end,
                "acute",
                "´ is an acute accent (U+00B4) standing in for the apostrophe ' (ASCII 39)".into(),
                "'",
            )
            .fix("write `'`")
            .at(Severity::Info),
            _ => continue,
        };
        findings.push(finding);
    }
    findings.extend(english_in_german(report));
    emit(report, findings);
}

fn quote_direction(report: &mut Report) {
    let analysis = report.analysis;
    let enquote = loaded(analysis, "csquotes");
    let mut findings = Vec::new();
    for mark in english_marks(report) {
        let n = mark.len();
        let finding = match (mark.kind, mark.side) {
            (Kind::Right, Side::Open) => {
                let want = "`".repeat(n);
                let message =
                    format!("{} opens a quotation, where {} belongs", named(Kind::Right, n), named(Kind::Left, n));
                let advice = advice(enquote, &want);
                Rewrite::new(mark.start..mark.end, "opening", message, want).fix(advice)
            }
            (Kind::Left, Side::Close) => {
                let width = mark.closes.unwrap_or(n);
                let want = "'".repeat(width);
                let message =
                    format!("{} closes a quotation, where {} belongs", named(Kind::Left, n), named(Kind::Right, width));
                let advice = advice(enquote, &want);
                Rewrite::new(mark.start..mark.end, "closing", message, want).fix(advice)
            }
            (Kind::Mixed, side) => {
                let want = match side {
                    Side::Open => Some("`".repeat(n)),
                    Side::Close => Some("'".repeat(n)),
                    Side::Inside => None,
                };
                let message =
                    format!("{n} marks in a row mix the opening and the closing quote, which sets an empty quotation");
                mark_finding(mark.start..mark.end, "mixed", message, want, enquote)
            }
            _ => continue,
        };
        findings.push(finding);
    }
    emit(report, findings);
}

fn quote_ligature(report: &mut Report) {
    let analysis = report.analysis;
    let mut findings = Vec::new();
    for mark in english_marks(report) {
        let n = mark.len();
        if n < analysis.settings.conventions.quotes.ligature {
            continue;
        }
        // The double quotation is the outer one: the thin space goes after the
        // two opening marks, before the two closing ones.
        let want = match mark.kind {
            Kind::Left => format!("``\\,{}", "`".repeat(n - 2)),
            Kind::Right => format!("{}\\,''", "'".repeat(n - 2)),
            _ => continue,
        };
        let message = format!(
            "quotes run together: {} set a double and a single quotation mark with nothing between them",
            named(mark.kind, n)
        );
        let advice = advice(false, &want);
        findings.push(Rewrite::new(mark.start..mark.end, "ligature", message, want).fix(advice));
    }
    emit(report, findings);
}

fn quote_punctuation(report: &mut Report) {
    let view = report.text();
    let mut findings = Vec::new();
    for mark in english_marks(report) {
        if mark.kind != Kind::Right || mark.side != Side::Close {
            continue;
        }
        let Some(at) = mark.start.checked_sub(1) else { continue };
        let Some(punctuation) = view.char_at(at).filter(|c| PUNCTUATION.contains(*c)) else { continue };
        let closing = "'".repeat(mark.len());
        let want = format!("{closing}{punctuation}");
        let message = format!("punctuation inside the quote: `{punctuation}` belongs to the sentence outside it");
        let advice = advice(false, &want);
        findings.push(Rewrite::new(at..mark.end, "punctuation", message, want).fix(advice));
    }
    emit(report, findings);
}

fn csquotes_available(report: &mut Report) {
    let analysis = report.analysis;
    if loaded(analysis, "csquotes") {
        return;
    }
    let view = report.text();
    let quotations = marks(report)
        .into_iter()
        .filter(|mark| mark.kind != Kind::Acute && mark.side != Side::Inside)
        .filter(|mark| view.is_ours(mark.start));
    let mut count = 0;
    let mut first = None;
    for mark in quotations {
        count += 1;
        first = first.or_else(|| view.span(mark.start));
    }
    let Some(span) = first else { return };
    let language = analysis.settings.conventions.quotes.languages.iter().find(|name| loaded(analysis, name));
    let follows = match language {
        Some(package) => format!(", and `\\enquote` sets the marks {package} asks for in the language in force"),
        None => String::new(),
    };
    let marks = if count == 1 { "mark" } else { "marks" };
    let message =
        format!("hand-set quotes, csquotes not loaded: the document sets {count} quotation {marks} by hand{follows}");
    // a limit that cut a paragraph hides no load, an end the run missed may
    if let Some(note) = report.unloaded("loaded") {
        return report.add_imprecision(span, "csquotes", format!("{message}{note}"));
    }
    let edits = report.edits().ensure_package("csquotes");
    report.add_fix(span, "csquotes", message, Fix::new("load `\\usepackage{csquotes}`", Applicability::Unsafe, edits));
}
