//! Hyphen, en-dash and em-dash, read off the characters the run set, not the
//! source: a dash a macro produced is checked like any other.

use crate::analysis::machine::Analysis;
use crate::engine::tex::Span;
use crate::fixed::HashSet;

use crate::linter::fix::Applicability;
use crate::linter::text::{Rewrite, View};
use crate::linter::{Category, Ref, Report, Rule, Severity, Source};
use crate::plugins::augment::{Draft, Subject};
use crate::project::config::Engine;

pub static RULES: &[Rule] = &[Rule {
    code: "wrong-dash",
    since: "0.2.0",
    category: Category::Style,
    severity: Severity::Warning,
    summary: "wrong dash length",
    explanation: "\
TeX's text fonts turn `-` into a hyphen, `--` into an en-dash and `---` into
an em-dash (The TeXbook, chapter 2).

The rule reads the characters the document set, following chktex's counts:
one or three hyphens between letters, two between digits, three between
spaces.  Two capitalized words also take an en-dash, as in the route
`Berlin--Hamburg`.  `lints.wrong-dash` in `satex.yaml` changes the counts and
its `except` list names spellings to leave alone.  A source scan misses that `-{}-` sets
two hyphens, the group having broken the ligature, and that every `-` in
math is a minus sign.  In text a `-` never is: `cooled to -40 degrees` sets a
hyphen, `$-40$` the sign.

Fix by writing the run of hyphens the surrounding text calls for.",
    references: &[Ref { source: Source::Chktex, at: "8" }, Ref { source: Source::TeXbook, at: "chapter 2" }],
    fixes: &[Applicability::Unsafe],
    engines: &[],
    run: wrong_dash,
}];

/// What stands on both sides of a run of hyphens, which decides how long
/// the dash should be.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Between {
    Letters,
    Digits,
    Spaces,
    Other,
}

impl Between {
    fn of(left: Option<char>, right: Option<char>) -> Between {
        match (left, right) {
            (Some(l), Some(r)) if l.is_alphabetic() && r.is_alphabetic() => Between::Letters,
            (Some(l), Some(r)) if l.is_numeric() && r.is_numeric() => Between::Digits,
            (Some(' '), Some(' ')) => Between::Spaces,
            _ => Between::Other,
        }
    }

    fn what(self) -> &'static str {
        match self {
            Between::Letters => "between letters",
            Between::Digits => "between numbers",
            Between::Spaces => "between words",
            Between::Other => "here",
        }
    }
}

/// `one hyphen`, `2 hyphens`.
fn hyphens(n: usize) -> String {
    match n {
        1 => "one hyphen".to_string(),
        _ => format!("{n} hyphens"),
    }
}

fn dash(n: usize) -> &'static str {
    match n {
        1 => "a hyphen",
        2 => "an en-dash",
        3 => "an em-dash",
        _ => "a row of hyphens",
    }
}

fn wrong_dash(report: &mut Report) {
    let analysis = report.analysis;
    let engine = analysis.plugins.engine;
    let unicode = matches!(engine, Engine::XeTeX | Engine::LuaTeX) || engine.has_ptex();
    let view = report.text();
    // Where a number with a unit stands, so a lone hyphen beside one can
    // be named for what it is.
    let quantities: HashSet<Span> = analysis.facts.quantities.iter().map(|q| q.span).collect();
    let mut findings = Vec::new();
    let mut done = 0;
    for (i, c) in view.find(|c| matches!(c, '-' | '\u{2013}' | '\u{2014}')) {
        // A hyphen in code, a key or a URL is no dash.
        if i < done || !view.is_prose_or_formula(i) {
            continue;
        }
        match c {
            '-' => {
                done = view.run_of(i, '-');
                findings.extend(run(analysis, view, &quantities, i, done));
            }
            _ if !unicode && !among_kanji(view, i, c) => {
                let spelling = match c {
                    '\u{2013}' => "--",
                    _ => "---",
                };
                let message = format!(
                    "dash from its own character: {} is set from the character itself, which only some encodings carry",
                    dash(spelling.len())
                );
                findings.push(Rewrite::new(i..i + 1, "unicode", message, spelling));
            }
            _ => {}
        }
    }
    for finding in findings {
        report.rewrite(finding);
    }
}

/// Whether the dash, a pair of them in Chinese (GB/T 15834 § 4.11), stands beside a kanji: its font sets both.
fn among_kanji(view: &View, at: usize, dash: char) -> bool {
    let kanji = |c: char| matches!(u32::from(c), 0x2E80..=0xFFEF | 0x20000..=0x3FFFF);
    let next = |step: fn(usize) -> Option<usize>| {
        let mut i = step(at)?;
        while view.text_char(i) == Some(dash) {
            i = step(i)?;
        }
        view.text_char(i)
    };
    next(|i| i.checked_sub(1)).is_some_and(kanji) || next(|i| i.checked_add(1)).is_some_and(kanji)
}

/// Whether a number stands on either side of the run, so the hyphen is a
/// minus rather than a dash.
fn numeric_around(view: &View, start: usize, end: usize) -> bool {
    let numeric = |word: &str| word.chars().any(char::is_numeric);
    let left = view.before(start).map(|(i, _)| view.word_before(i + 1)).unwrap_or_default();
    let right = view.after(end).map(|(i, _)| view.word_after(i)).unwrap_or_default();
    numeric(left) && numeric(right)
}

/// Whether the run really has a quantity on both sides.
fn quantity_around(view: &View, quantities: &HashSet<Span>, start: usize, end: usize) -> bool {
    let holds = |range: std::ops::Range<usize>| range.filter_map(|i| view.span(i)).any(|s| quantities.contains(&s));
    let left = view.before(start).is_some_and(|(i, _)| {
        let word = view.word_before(i + 1);
        holds(i + 1 - word.chars().count()..i + 1)
    });
    let right = view.after(end).is_some_and(|(i, _)| {
        let word = view.word_after(i);
        holds(i..i + word.chars().count())
    });
    left && right
}

/// The finding a run of hyphens from `start` to `end` deserves, if any.
fn run(analysis: &Analysis, view: &View, quantities: &HashSet<Span>, start: usize, end: usize) -> Option<Rewrite> {
    let settings = &analysis.settings.lints.wrong_dash;
    let n = end - start;
    // A formula or code beside the hyphens is no word they join.
    let left = start.checked_sub(1).and_then(|i| view.text_char(i));
    let right = view.text_char(end);
    // Every `-` in math mode is a minus sign, and no ligature joins two.
    if view.math(start) {
        let message = format!("{} in math mode set {n} minus signs, not {}", hyphens(n), dash(n));
        return (n > 1).then(|| Rewrite::new(start..end, "math", message, "-".to_string()));
    }
    // Bringhurst's spaced en-dash: `A\,--\,B`, a kern or glue on both sides.
    if n == 2 && !view.joined(start) && !view.joined(end) {
        return None;
    }
    let between = Between::of(left, right);
    // `2ms - 3s` reads as a subtraction, and a minus sign is a math
    // character (tex.web § 1046), not an em-dash.
    if between == Between::Spaces && n == 1 && numeric_around(view, start, end) {
        let message = "a hyphen between numbers is read as a minus sign, which is set in math mode".to_string();
        let mut draft = Draft { subject: Subject::QuantityRange, message, fix: None, keep: true };
        if quantity_around(view, quantities, start, end) {
            crate::plugins::augment::review(analysis, &mut draft);
        }
        return Some(Rewrite::new(start..end, "minus", draft.message, "\\(-\\)"));
    }
    // Digits joined by more than one run of hyphens, or with letters or
    // slashes in the same word, are an identifier (an ISBN, a DOI, an ISO
    // date), whose hyphens are part of it: a range has one dash.
    if between == Between::Digits && identifier(view, start, end) {
        return None;
    }
    let allowed: &[usize] = match between {
        Between::Letters if names(view, start, end) => &settings.names,
        Between::Letters => &settings.letters,
        Between::Digits => &settings.digits,
        Between::Spaces => &settings.words,
        // `cooled to -40 degrees`: a sign before a whole number.
        Between::Other if n == 1 && signed(view, start, end) => {
            let message = "a hyphen before a number stands for a minus sign, which is set in math mode".to_string();
            return Some(Rewrite::new(start..end, "minus", message, "\\(-\\)"));
        }
        Between::Other => return None,
    };
    if allowed.contains(&n) {
        return None;
    }
    if settings.except.iter().any(|keep| spelled_at(view, start, n, keep)) {
        return None;
    }
    let want = "-".repeat(*allowed.first()?);
    let message = format!(
        "{} {} {} {}, where {} belongs",
        hyphens(n),
        if n == 1 { "sets" } else { "set" },
        dash(n),
        between.what(),
        dash(want.len())
    );
    Some(Rewrite::new(start..end, between.what(), message, want))
}

/// Whether the words on both sides start with a capital (`Berlin--Hamburg`): a route or a pair of names.
fn names(view: &View, start: usize, end: usize) -> bool {
    [view.word_range_before(start).start, end].iter().all(|&i| view.char_at(i).is_some_and(char::is_uppercase))
}

/// Whether the hyphen starts a number of its own: a space or `(` before it, digits alone behind it.
fn signed(view: &View, start: usize, end: usize) -> bool {
    let opens = start.checked_sub(1).and_then(|i| view.char_at(i)).is_some_and(|c| matches!(c, ' ' | '~' | '('));
    let digits = view.word_after(end);
    let more = view.char_at(end + digits.chars().count()).is_some_and(|c| matches!(c, '-' | '/'));
    opens && view.joined(end) && !more && !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit())
}

/// Whether `keep`, which may hold further hyphens (`Birch--Swinnerton-Dyer`), stands as a whole word with its run of
/// `n` hyphens at `start`.
fn spelled_at(view: &View, start: usize, n: usize, keep: &str) -> bool {
    let chars: Vec<char> = keep.chars().collect();
    let runs = |p: usize| chars[p..].iter().take_while(|&&c| c == '-').count() == n && (p == 0 || chars[p - 1] != '-');
    (0..chars.len()).filter(|&p| runs(p)).any(|p| {
        let Some(from) = start.checked_sub(p) else { return false };
        let outside = |i: Option<usize>| !i.and_then(|i| view.char_at(i)).is_some_and(char::is_alphanumeric);
        chars.iter().enumerate().all(|(k, &c)| view.char_at(from + k) == Some(c))
            && outside(from.checked_sub(1))
            && outside(Some(from + chars.len()))
    })
}

/// Whether the word around the hyphens `start..end` is an identifier:
/// another run of hyphens, a letter or a `/` stands in it.
fn identifier(view: &View, start: usize, end: usize) -> bool {
    let part = |c: char| !c.is_whitespace() && !matches!(c, ',' | ';' | '(' | ')' | '[' | ']');
    let odd = |c: char| c == '-' || c == '/' || c.is_alphabetic();
    let mut i = start;
    while let Some(c) = i.checked_sub(1).and_then(|j| view.char_at(j)).filter(|&c| part(c)) {
        if odd(c) {
            return true;
        }
        i -= 1;
    }
    let mut i = end;
    while let Some(c) = view.char_at(i).filter(|&c| part(c)) {
        if odd(c) {
            return true;
        }
        i += 1;
    }
    false
}
