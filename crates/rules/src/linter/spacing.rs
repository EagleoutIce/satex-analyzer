//! Spacing: what the run turned into glue, and what it swallowed. Rules read
//! `facts.spaces` and the document's characters, so a space that never reached
//! the page is never reported.

use crate::analysis::facts::Code;
use crate::fixed::{HashMap, HashSet};
use std::rc::Rc;

use crate::analysis::machine::Analysis;
use crate::engine::builtins::OccKind;
use crate::engine::mode::Modes;
use crate::engine::tex::{Span, Sym};
use crate::linter::fix::{Applicability, Edit, Fix, Pos, Text};
use crate::linter::text::{PUNCTUATION, Rewrite, View};
use crate::linter::{Category, Ref, Report, Rule, Severity, Source};

pub static RULES: &[Rule] = &[
    Rule {
        code: Code::CommandTerminatedSpace,
        since: "0.2.0",
        category: Category::Style,
        severity: Severity::Warning,
        summary: "space eaten after a command",
        explanation: "\
TeX reads a control word and then discards the spaces after it (The TeXbook,
chapter 3), so `\\TeX ok` sets `TEXok`.

A space the source has after a control word and the run never turned into
glue is one TeX swallowed.  The rule reports it only where the command put a
character on the page and the next word starts against it, so `\\rm text` and
`\\noindent text` stay silent.  So do a letter command (`\\O rsta` for Ørsta) and an
opening quotation mark (`\\glqq Wort`), which belong against the letters after them.

An active character keeps the space after it, unless what it runs reads the
space as the gap before an argument.  ngerman's shorthand `\"` does, so
`\"Haus\" und` sets `Hausünd`.  The rule reports such a space too.

Fix by writing `\\TeX{} ok`, or `\\TeX\\ ok` where a space belongs.  Where the
joined word is meant (`\\TeX book` for TeXbook), write `\\TeX{}book`: no space
is swallowed there, so the rule stays silent and the intent shows.",
        references: &[Ref { source: Source::Chktex, at: "1" }, Ref { source: Source::TeXbook, at: "chapter 3" }],
        fixes: &[Applicability::Unsafe],
        engines: &[],
        run: command_terminated_space,
    },
    Rule {
        code: Code::MissingNonbreakingSpace,
        since: "0.2.0",
        category: Category::Style,
        severity: Severity::Warning,
        summary: "missing tie before a reference",
        explanation: "\
A reference should not begin a line on its own, so a tie belongs in front of
it.  `~` is an interword space TeX may not break at (The TeXbook, chapter 14).

The rule reads the reference and citation sites the run recorded, so it
follows a `\\ref` inside a macro of yours without a list of names, and it
reports only where the space really became glue (tex.web § 1043).

Fix by writing `Figure~\\ref{fig:one}`.",
        references: &[
            Ref { source: Source::Chktex, at: "2" },
            Ref { source: Source::TeXbook, at: "chapter 14" },
            Ref { source: Source::TeXWeb, at: "1043" },
        ],
        fixes: &[Applicability::Unsafe],
        engines: &[],
        run: missing_nonbreaking_space,
    },
    Rule {
        code: Code::SentenceSpacing,
        since: "0.2.0",
        category: Category::Style,
        severity: Severity::Warning,
        summary: "wrong space after a period",
        explanation: "\
How wide a space TeX sets follows the space factor of the character before
it (tex.web § 1034).  A period raises it to 3000, which asks for the wider
space between sentences, but a period after an uppercase letter leaves it at
1000.  Only a factor of 2000 or more widens the space, so text set under
`\\frenchspacing` is not reported.

So `etc. and` gets a sentence space and `the ABC. Next` a word space, both
the wrong way round.  The rule reads the characters the run set and reports
only where a real space token became glue.  A lowercase word counts as the
sentence running on only when the source writes it right after the space,
in the same line and group, unless the word before the period is a listed
abbreviation.

Fix by writing `etc.\\ and`, or `the ABC\\@. Next`.",
        references: &[
            Ref { source: Source::Chktex, at: "12" },
            Ref { source: Source::Chktex, at: "13" },
            Ref { source: Source::TeXWeb, at: "1034" },
        ],
        fixes: &[Applicability::Unsafe],
        engines: &[],
        run: sentence_spacing,
    },
    Rule {
        code: Code::SentenceCapital,
        since: "0.2.4",
        category: Category::Style,
        severity: Severity::Warning,
        summary: "sentence starts lowercase",
        explanation: "\
In the languages of `lints.sentence-capital.languages` (by `\\languagename`), a
sentence starts with a capital.  A finding needs `.`, `!` or `?`, a space,
then a lowercase word.  No sentence ends after a number, an ellipsis or an
abbreviation: three letters or less (`etc.`), a period inside (`e.g.`), or
listed in `conventions.ties.abbreviations` or `lints.sentence-capital.exceptions`
(those go to `sentence-spacing`).  A listed word (`iPhone`) or one with a
capital inside may start a sentence.

Fix by writing the capital, or `\\Cref` for a `\\cref`.",
        references: &[],
        fixes: &[Applicability::Unsafe],
        engines: &[],
        run: sentence_capital,
    },
    Rule {
        code: Code::SpaceBeforeCommand,
        since: "0.2.0",
        category: Category::Style,
        severity: Severity::Warning,
        summary: "line may break before a mark",
        explanation: "\
`\\label` records the page its own position falls on, and `\\index` and
`\\footnote` mark the word they stand after (source2e, ltxref.dtx).  A space
in front of one is glue TeX may break the line at, so the mark can land on
the next line.

The rule finds the label sites the run recorded, so a `\\label` your own macro
calls counts too, and reports the space only where the run turned it into
glue.

Fix by deleting the space, so the command touches the word.",
        references: &[
            Ref { source: Source::Chktex, at: "24" },
            Ref { source: Source::Chktex, at: "42" },
            Ref { source: Source::Source2e, at: "ltxref.dtx" },
        ],
        fixes: &[Applicability::Unsafe],
        engines: &[],
        run: space_before_command,
    },
    Rule {
        code: Code::SpaceBeforePunctuation,
        since: "0.2.0",
        category: Category::Style,
        severity: Severity::Warning,
        summary: "space before punctuation",
        explanation: "\
Punctuation belongs against the word it follows.  A space in front of a comma
or a period is glue, and the reader sees it on the page.

The rule reports only a real space token that became glue in horizontal mode
(tex.web § 1043).  A thin space a language package inserts before `:` comes
from that package's own code, which the run keeps out of the text, so French
typography is not reported.

A mark the font joins with another one is none: under T1 `,,` sets `„` and
`` !` `` sets `¡`.

Fix by deleting the space.",
        references: &[Ref { source: Source::Chktex, at: "26" }, Ref { source: Source::TeXWeb, at: "1043" }],
        fixes: &[Applicability::Unsafe],
        engines: &[],
        run: space_before_punctuation,
    },
    Rule {
        code: Code::DoubleSpace,
        since: "0.2.0",
        category: Category::Style,
        severity: Severity::Warning,
        summary: "double space",
        explanation: "\
TeX reads a run of spaces as one space token (The TeXbook, chapter 8), so two spaces
in the source set one on the page.  satex reports only the spaces that really
reached it.

Two do when a tie stands beside an ordinary space, as in `Dr.~ Smith`, and
when the run appended two glues in a row, as in `a {} b`.  That second case is
chktex's warning 30, off by default, so it comes as a note.

Fix by deleting the ordinary space.",
        references: &[
            Ref { source: Source::Chktex, at: "39" },
            Ref { source: Source::Chktex, at: "30" },
            Ref { source: Source::TeXbook, at: "chapter 8" },
        ],
        fixes: &[Applicability::Safe, Applicability::Unsafe],
        engines: &[],
        run: double_space,
    },
    Rule {
        code: Code::AbbreviationSpace,
        since: "0.2.11",
        category: Category::Style,
        severity: Severity::Info,
        summary: "abbreviation of two words without a space",
        explanation: "\
German writes `z. B.`, `d. h.` and `u. a.` with a space between the words (DIN 5008),
and typesetters take a thin one, which does not break: `z.\\,B.`.  `z.B.` sets none.

The rule reads letters the run set, in the languages of
`lints.abbreviation-space.languages`.  It asks for a lowercase first letter, so
initials (`J.S. Bach`) are left alone.

Fix by writing `\\,` after the first period.",
        references: &[],
        fixes: &[Applicability::Unsafe],
        engines: &[],
        run: abbreviation_space,
    },
    Rule {
        code: Code::ParenthesisSpacing,
        since: "0.2.0",
        category: Category::Style,
        severity: Severity::Warning,
        summary: "parenthesis takes the wrong space",
        explanation: "\
A parenthesis takes the space of the text around it, never of the text
inside it: `text (inside) text`, not `text( inside )text`.

The rule reads the characters the run set, skips math, where `f(x)` is
right, and reports a space inside the parentheses only where a real space
token became glue.  A missing space is the noisier half, because `word(s)` is
ordinary English, so those findings come as notes.

Code shown as text is not prose.  Every prose rule skips text in math, in
verbatim and in the typewriter family (`\\ttdefault`, as `\\texttt` and
`\\url` set), and this one applies to a call too: a `(` right after a name, around a
list of single words or nothing, as in `plot(x, y)` or `c(1, 2, 3)`.  What an
undefined command or environment leaves behind is unknown code as well, so
every prose rule skips it: the command's arguments and the rest of its
statement or line, an environment's body up to its `\\end`.  So is text that
only a path the analysis could not decide sets: it may be code whose reading
the analysis lost, as TikZ path text in a macro body.

Fix by moving the space to the other side of the parenthesis.",
        references: &[Ref { source: Source::Chktex, at: "36" }, Ref { source: Source::Chktex, at: "37" }],
        fixes: &[Applicability::Unsafe],
        engines: &[],
        run: parenthesis_spacing,
    },
    Rule {
        code: Code::CommentEatsSpace,
        since: "0.2.11",
        category: Category::Style,
        severity: Severity::Warning,
        summary: "line end lost to a comment",
        explanation: "\
A line end is a space, but a `%` drops the rest of its line, the end
included (The TeXbook, chapter 8).  With `sentence.% a note` the next line
begins right against the period.

The rule reports it where the run set two pieces of prose against each other
across the comment: a word and a word when the comment holds text, a mark
(`.`, `,`, `;`, `!`, `?`) and a word also when it is empty.  An empty `%`
between letters joins one word on purpose and is left alone.

Fix by putting a space before the `%`.",
        references: &[Ref { source: Source::TeXbook, at: "chapter 8" }],
        fixes: &[Applicability::Unsafe],
        engines: &[],
        run: comment_eats_space,
    },
    Rule {
        code: Code::FootnoteBeforePunctuation,
        since: "0.2.11",
        category: Category::Style,
        severity: Severity::Info,
        summary: "footnote mark before a punctuation mark",
        explanation: "\
In English a footnote's mark stands after the punctuation (The Chicago Manual
of Style, 17th ed., 14.26): `word.\\footnote{…}`, not `word\\footnote{…}.`, which leaves a
gap below the raised mark.

The rule follows the commands of `conventions.ties.footnote` and your own
macros around one, in the languages of
`lints.footnote-before-punctuation.languages` (by `\\languagename`).  Others have
rules of their own: French sets the mark first, German by what the note is
about.

Fix by moving the punctuation in front of the command.",
        references: &[],
        fixes: &[Applicability::Unsafe],
        engines: &[],
        run: footnote_before_punctuation,
    },
];

/// The `)` of a call `name(a, b)` whose `(` stands at `open`: right after a name, around a list of
/// single words or none, on one line. Prose sets a space before a parenthesis, so a parenthetical is no list.
fn call(view: &View, open: usize) -> Option<usize> {
    let name = |c: char| c.is_alphanumeric() || c == '_' || c == '.';
    if view.char_at(open)? != '(' || !open.checked_sub(1).and_then(|k| view.char_at(k)).is_some_and(name) {
        return None;
    }
    // bounds the scan each `(` costs
    const CALL_CHARS: usize = 64;
    let close = (open + 1..open + CALL_CHARS).find(|&k| matches!(view.char_at(k), Some(')' | '(' | '\n') | None))?;
    let args = view.slice(open + 1..close);
    let list = view.char_at(close) == Some(')') && args.split(',').all(|a| !a.trim().contains(char::is_whitespace));
    (list && (args.contains(',') || !args.contains(char::is_whitespace))).then_some(close)
}

/// tex.web § 1043: a space becomes glue only in horizontal mode.
fn glue(modes: Modes) -> bool {
    !modes.is_empty() && modes.within(Modes::ANY_HORIZONTAL)
}

/// The space token right before `span`: the run of spaces in front of it, or the end of the line
/// above, with the modes it was read in and how many columns it covers.
fn space_before(analysis: &Analysis, source: &Text, span: Span) -> Option<(Span, u32, Modes)> {
    let line = source.columns(span.line);
    let mut start = span.col;
    while start > 1 && line.get(start as usize - 2) == Some(&' ') {
        start -= 1;
    }
    if start > 1 {
        let at = Span { file: span.file, line: span.line, col: start };
        let found = analysis.facts.spaces.get(&at);
        return found.filter(|_| start < span.col).map(|modes| (at, span.col - start, *modes));
    }
    // tex.web § 348: leading spaces give no token, so the line end above is the space.
    let above = span.line.checked_sub(1).filter(|line| *line > 0)?;
    let at = Span { file: span.file, line: above, col: source.columns(above).len() as u32 + 1 };
    analysis.facts.spaces.get(&at).map(|modes| (at, 1, *modes))
}

/// [`space_before`] `span` where it became glue in prose, with the file path and text it stands in.
fn glue_before(report: &Report, span: Span) -> Option<(String, Rc<Text>, Span, u32)> {
    let (path, source) = report.edits().text(span.file)?;
    let (at, width, modes) = space_before(report.analysis, &source, span)?;
    (glue(modes) && report.text().prose_at(at)).then_some((path, source, at, width))
}

fn write_over(path: &str, at: Span, width: u32, with: &str) -> Vec<Edit> {
    vec![Edit {
        path: path.to_string(),
        start: Pos::new(at.line, at.col),
        end: Pos::new(at.line, at.col + width),
        replacement: with.to_string(),
    }]
}

/// The column after the control word at `col`, or after the one active character there (`~`).
fn command_end(line: &[char], col: u32) -> u32 {
    let mut end = col as usize;
    let word = end.checked_sub(1).and_then(|at| line.get(at)) == Some(&'\\');
    while word && line.get(end).is_some_and(|c| c.is_alphabetic()) {
        end += 1;
    }
    end as u32 + 1
}

/// Whether `name` is a macro with parameters: what follows its space is its argument.
fn takes_arguments(analysis: &crate::analysis::machine::Analysis, name: crate::engine::tex::Sym) -> bool {
    analysis.env.meaning(name).as_macro().is_some_and(|m| m.parameter_text.arity > 0)
}

/// Whether the character at `index` is the first of a word on purpose: a letter no key types (`\O rsta`), or a
/// bracket or quotation mark where one opens (`\glqq Wort`). The same mark behind a word closes.
fn opens_word(view: &View, index: usize) -> bool {
    const MARKS: &str = "([{¿¡`„‚“‘”’«»‹›";
    let shown = |i: usize| view.shown(i..i + 1).chars().next();
    let before = index.checked_sub(1).filter(|_| view.beside(index)).and_then(shown);
    shown(index).is_some_and(|c| match MARKS.contains(c) {
        true => before.is_none_or(|b| b.is_whitespace() || MARKS.contains(b)),
        false => c.is_alphabetic() && !c.is_ascii() && !before.is_some_and(char::is_alphanumeric),
    })
}

fn command_terminated_space(report: &mut Report) {
    let analysis = report.analysis;
    let view = report.text();
    let edits = report.edits();
    let mut findings = Vec::new();
    let eaten = view.eaten();
    for expansion in &analysis.facts.expansions {
        let span = expansion.span;
        if expansion.package.is_some() || span.col == 0 || !view.document(span.file) {
            continue;
        }
        // An active character (a babel shorthand) keeps the space after it, unless what it runs
        // skipped it on the way to an argument: `"Haus" und` sets `Hausünd` under ngerman.
        if analysis.interner.name(expansion.name).starts_with(crate::engine::tex::ACTIVE) {
            let at = Span { col: span.col + 1, ..span };
            // it stopped the run with an error of its own (a byte that is no UTF-8): that is the finding
            if report.index().error_spans().contains_key(&span) {
                continue;
            }
            let Some(&before) = eaten.get(&at).filter(|_| !analysis.facts.spaces.contains_key(&at)) else { continue };
            // a letter `\accent` builds is measured in a box first, which never reaches the page
            let Some(i) = (before..view.len()).find(|j| view.on_page(*j)) else { continue };
            let joins = |j: usize| view.char_at(j).is_some_and(|c| c != ' ');
            if before == 0 || !joins(before - 1) || !joins(i) || !view.is_word_prose(before - 1) {
                continue;
            }
            // what the character set first may be a mark of its own, not a letter: the word follows it
            let word = (i..view.len()).find(|j| !joins(*j) || view.char_at(*j).is_some_and(char::is_alphanumeric));
            let mut set = view.shown(view.word_range_before(before));
            set += &view.shown(i..view.word_range_after(word.unwrap_or(i)).end);
            findings.push((at, String::new(), analysis.interner.cs(expansion.name), set, String::new(), true));
            continue;
        }
        // a macro that took arguments read the letters after the space as one: `\two abc` is `\two{a}bc`
        if takes_arguments(analysis, expansion.name) {
            continue;
        }
        let Some((path, source)) = edits.text(span.file) else { continue };
        let line = source.columns(span.line);
        // A command that continues a word is not a word of its own: in the source (`Stra\ss e`), or
        // in the typeset text (`Gr\"u{}\ss e`), below.
        if line.get(span.col as usize - 1) != Some(&'\\')
            || span.col >= 2 && line.get(span.col as usize - 2).is_some_and(|c| c.is_alphanumeric())
        {
            continue;
        }
        let end = command_end(&line, span.col);
        if end <= span.col + 1 || line.get(end as usize - 1) != Some(&' ') {
            continue;
        }
        let eaten = Span { file: span.file, line: span.line, col: end };
        if analysis.facts.spaces.contains_key(&eaten) {
            continue;
        }
        let mut next = end as usize - 1;
        while line.get(next) == Some(&' ') {
            next += 1;
        }
        let after = Span { file: span.file, line: span.line, col: next as u32 + 1 };
        let Some(i) = view.at_span(after) else { continue };
        if !view.char_at(i).is_some_and(char::is_alphanumeric) || i == 0 || !view.is_word_prose(i) {
            continue;
        }
        // Anything set in a box of its own stands apart from the word: both sides in one
        // horizontal list (a paragraph, or an `\hbox` such as a TikZ node's text) or no finding.
        let one_list = |m: Modes| m == Modes::HORIZONTAL || m == Modes::RESTRICTED_HORIZONTAL;
        if view.char_at(i - 1) == Some(' ')
            || !one_list(view.modes(i - 1))
            || view.modes(i) != view.modes(i - 1)
            || !view.beside(i)
        {
            continue;
        }
        // the word the command's letters end holds one the document typed before the command on its
        // line: a word never spans a line end, and a macro's text stands where it was defined
        let typed = |j: usize| {
            view.spot(j).is_some_and(|s| (s.span.file, s.span.line) == (span.file, span.line) && s.span.col < span.col)
        };
        let mut j = i - 1;
        while !typed(j) && j > 0 && view.beside(j) && view.char_at(j - 1).is_some_and(char::is_alphabetic) {
            j -= 1;
        }
        if typed(j) && view.char_at(j).is_some_and(char::is_alphabetic) || opens_word(view, i - 1) {
            continue;
        }
        let name = analysis.interner.cs(expansion.name);
        let set = view.shown(view.word_range_before(i).start..view.word_range_after(i).end);
        findings.push((eaten, path, name, set, view.shown(view.word_range_after(i)), false));
    }
    for (at, path, name, set, next, active) in findings {
        if active {
            let message = format!(
                "space eaten after the active character `{name}`: what it runs read the next word's first token as its argument, and the run set `{set}`"
            );
            report.add(
                at,
                "swallowed",
                message,
                Some(format!("write what `{name}` should set here as a command, not as the active character")),
            );
            continue;
        }
        let edits = write_over(&path, at, 1, "{} ");
        report.add_fix(
            at,
            "swallowed",
            format!("space eaten after {name}: the run set `{set}`. If `{set}` is meant, write `{name}{{}}{next}`"),
            Fix::new(format!("write `{name}{{}}` so the space survives"), Applicability::Unsafe, Some(edits)),
        );
    }
}

/// Whether the text of `name` is one command and its bracketed arguments.
fn only_calls(analysis: &Analysis, name: Sym) -> bool {
    use crate::engine::tex::{Catcode, Tok};
    let meaning = analysis.env.meaning(name);
    let Some(m) = meaning.as_macro() else { return false };
    let body = &m.replacement_text;
    let mut at = 1;
    while let Some(t) = body.get(at) {
        let end = match t.tok {
            Tok::Chr(_, Catcode::Begin) => crate::engine::tex::group_end(body, at + 1),
            Tok::Chr('[', _) => (at..body.len()).find(|&k| matches!(body[k].tok, Tok::Chr(']', _))),
            _ => None,
        };
        let Some(end) = end else { return false };
        at = end + 1;
    }
    !body.is_empty()
}

/// The sites whose preceding space a rule checks, with the word their message uses and the command they run.
fn sites(
    analysis: &Analysis,
    view: &View,
    kinds: &[OccKind],
    names: &[&[String]],
    wrappers: bool,
) -> Vec<(Span, String, String)> {
    let mut seen: HashSet<Span> = HashSet::default();
    let mut out = Vec::new();
    // A wrapper stands where the word before the number does; one whose body opens with the listed
    // command sets the number first.
    let opens = |d: &crate::analysis::facts::Definition| {
        let first = d.mac.as_ref().and_then(|m| m.replacement_text.first()).and_then(|t| t.cs());
        first.map(|cs| analysis.interner.cs(cs)).filter(|name| names.iter().any(|group| group.contains(name)))
    };
    let mut own: HashSet<Sym> = HashSet::default();
    let mut called: HashMap<Span, Sym> = HashMap::default();
    // Listed commands also match where their body opens with one (`\secref` around `\ref`, robust
    // `\ref`'s inner `\ref `). `ties.before: []` asks for no tie at all.
    let documents = analysis.facts.defs.iter().filter(|d| view.document(d.span.file));
    let openers: HashMap<Sym, String> = documents.filter_map(|d| Some((d.name, opens(d)?))).collect();
    let listed: HashSet<Span> = (analysis.facts.expansions.iter())
        .filter(|e| {
            openers.contains_key(&e.name) || names.iter().any(|group| group.contains(&analysis.interner.cs(e.name)))
        })
        .map(|e| e.span)
        .collect();
    if !wrappers {
        own.extend(
            analysis.facts.defs.iter().filter(|d| view.document(d.span.file) && opens(d).is_none()).map(|d| d.name),
        );
        called.extend(analysis.facts.expansions.iter().map(|e| (e.span, e.name)));
    }
    for occurrence in &analysis.facts.occurrences {
        if !kinds.contains(&occurrence.kind) || !view.document(occurrence.span.file) {
            continue;
        }
        if occurrence.kind == OccKind::Label && !crate::linter::shared::referable(occurrence) {
            continue;
        }
        if !wrappers
            && called.get(&occurrence.span).is_none_or(|name| own.contains(name) || !listed.contains(&occurrence.span))
        {
            continue;
        }
        let what = match occurrence.kind {
            OccKind::Cite => "the citation",
            OccKind::Label => "the label",
            _ => "the reference",
        };
        if seen.insert(occurrence.span) {
            out.push((occurrence.span, what.to_string(), what.to_string()));
        }
    }
    for expansion in &analysis.facts.expansions {
        if expansion.package.is_some() || !view.document(expansion.span.file) {
            continue;
        }
        let name = analysis.interner.cs(expansion.name);
        // A listed name the document defines itself is what its calls do: only an occurrence makes it a site.
        let listed = names.iter().any(|group| group.contains(&name)) && !own.contains(&expansion.name);
        // `\newcommand\aside[1]{\footnote{#1}}`: a call stands where the mark does, unless the macro sets more
        let runs = match openers.get(&expansion.name).filter(|_| wrappers && only_calls(analysis, expansion.name)) {
            Some(first) => first.clone(),
            None if listed => name.clone(),
            None => continue,
        };
        if seen.insert(expansion.span) {
            out.push((expansion.span, name, runs));
        }
    }
    out
}

fn missing_nonbreaking_space(report: &mut Report) {
    let analysis = report.analysis;
    let ties = &analysis.settings.conventions.ties;
    let sites = sites(analysis, report.text(), &[OccKind::Ref, OccKind::Cite], &[&ties.before], false);
    if sites.is_empty() {
        return;
    }
    let naming: HashSet<Span> = analysis
        .facts
        .expansions
        .iter()
        .filter(|e| ties.naming.contains(&analysis.interner.cs(e.name)))
        .map(|e| e.span)
        .collect();
    let tie = tie_holds(analysis);
    for (span, what, _) in sites {
        if naming.contains(&span) {
            continue;
        }
        let Some((path, source, at, width)) = glue_before(report, span) else { continue };
        // A tie only helps where a word stands in front of the space.
        let line = source.columns(at.line);
        let word = at.col.checked_sub(2).and_then(|k| line.get(k as usize)).copied();
        if !word.is_some_and(char::is_alphanumeric) {
            continue;
        }
        let fix = (at.line == span.line && tie).then(|| write_over(&path, at, width, "~"));
        report.add_fix(
            at,
            "tie",
            format!("missing tie before {what}: an ordinary space lets the line break there"),
            Fix::new("write a tie, `~`, instead of the space", Applicability::Unsafe, fix),
        );
    }
}

/// Whether `~` is the format's tie wherever the document reads it: active at the end, not defined or
/// recategorized by the document, and in a verbatim reader (which also makes `\\` no escape). Else `~` may print a tilde.
fn tie_holds(analysis: &Analysis) -> bool {
    let own = |s: Span| analysis.project_file(s.file);
    let occurrences = || analysis.facts.occurrences.iter().filter(|o| o.kind == OccKind::Catcode && own(o.span));
    let readers: HashSet<Span> =
        occurrences().filter(|o| crate::linter::verbatim::verbatim_reader(o)).map(|o| o.span).collect();
    let changed =
        occurrences().any(|o| o.key == "~" && o.detail.as_deref() != Some("13") && !readers.contains(&o.span));
    let active = analysis.interner.lookup(&format!("{}~", crate::engine::tex::ACTIVE));
    let defined = active.is_some_and(|s| analysis.facts.defs.iter().any(|d| d.name == s && own(d.span)));
    analysis.catcodes.get('~') == crate::engine::tex::Catcode::Active && !changed && !defined
}

/// The abbreviation ending at the period at `index`, dots and all.
fn abbreviation(view: &View, index: usize) -> std::ops::Range<usize> {
    // after a group's end or a command (`\\emph{done}.`) the period follows the word set before it
    if !view.joined(index) && view.beside(index) {
        return view.word_range_before(index).start..index + 1;
    }
    let mut start = index;
    while start > 0 && view.joined(start) && view.char_at(start - 1).is_some_and(|c| c.is_alphanumeric() || c == '.') {
        start -= 1;
    }
    start..index + 1
}

/// Whether the character at `index` is a space the run turned into glue in author text.
fn plain_space(report: &Report, index: usize) -> bool {
    let view = report.text();
    let Some(span) = view.span(index) else { return false };
    view.char_at(index) == Some(' ')
        && view.is_word_prose(index)
        && report.analysis.facts.spaces.contains_key(&span)
        && glue(view.modes(index))
}

fn sentence_spacing(report: &mut Report) {
    let view = report.text();
    let held = &report.analysis.facts.text.held;
    let mut findings = Vec::new();
    for (byte, _) in view.chars().match_indices('.') {
        let i = view.at(byte);
        if !view.is_word_prose(i) || view.font(i).is_some_and(|f| f.french) || !plain_space(report, i + 1) {
            continue;
        }
        let before = i.checked_sub(1).and_then(|k| view.text_char(k));
        // Text after a box (an `\item` label) or paragraph is not the rest of this sentence.
        let next = view.text_char(i + 2).filter(|_| view.beside(i + 1) && view.beside(i + 2));
        let (Some(before), Some(after)) = (before, next) else { continue };
        // tex.web § 1034: two capitals keep the space factor below 1000, so the space stays a word space. Where the
        // period is not typed right behind them (`\org.`), the run has to have seen it (`\org\@.`).
        let capitals = before.is_uppercase()
            && i >= 2
            && view.char_at(i - 2).is_some_and(char::is_uppercase)
            && view.joined(i - 1)
            && (view.joined(i) || held.binary_search(&(i as u32 + 1)).is_ok());
        let word = view.shown(view.word_range_before(i));
        let range = abbreviation(view, i);
        let listed =
            report.analysis.settings.conventions.ties.abbreviations.iter().any(|a| a == view.slice(range.clone()));
        let spelled = view.shown(range);
        // A lowercase word continues the sentence only if it follows the space on the same line and in the
        // same group: after a line break or a brace (`\textcolor{…}{henlo}`) it does not.
        let runs_on = (before.is_lowercase() || before.is_numeric())
            && after.is_lowercase()
            && view.joined(i + 2)
            && !ends_sentence(report, i);
        if capitals && after.is_uppercase() && !listed {
            let message = format!("wrong space after the period: `{word}.` set a word space, where a sentence ends");
            let rewrite = Rewrite::new(i..i + 1, "intersentence", message, r"\@.");
            findings.push(rewrite.fix(r"write `\@.`"));
        } else if listed || runs_on {
            let message =
                format!("wrong space after the period: `{spelled}` set a sentence space, where the sentence runs on");
            // `\ ` is a control space: the fix names it with its period, as a lone backslash reads as a typo.
            let fix = format!(r"write `{spelled}\ ` (a control space), so the space stays a word space");
            findings.push(Rewrite::new(i + 1..i + 2, "interword", message, r"\ ").fix(fix));
        }
    }
    for finding in findings {
        report.rewrite(finding);
    }
}

/// `z.B.`: single letters, each with its period, and nothing between them.
fn abbreviation_space(report: &mut Report) {
    let view = report.text();
    let languages = &report.analysis.settings.lints.abbreviation_space.languages;
    let mut findings = Vec::new();
    let mut done = 0;
    for (byte, _) in view.chars().match_indices('.') {
        let i = view.at(byte);
        let Some(first) = i.checked_sub(1).filter(|_| i >= done) else { continue };
        let starts =
            first.checked_sub(1).and_then(|k| view.char_at(k)).is_none_or(|c| !c.is_alphanumeric() && c != '.');
        let letter = |k: usize| view.text_char(k).is_some_and(char::is_alphabetic);
        let pair = |k: usize| letter(k) && view.char_at(k + 1) == Some('.') && view.joined(k) && view.joined(k + 1);
        if !starts || !view.char_at(first).is_some_and(char::is_lowercase) || !view.joined(i) || !pair(i + 1) {
            continue;
        }
        let language = view.font(i).map(|f| f.language.trim());
        if !view.is_word_prose(i) || !language.is_some_and(|l| languages.iter().any(|c| c.eq_ignore_ascii_case(l))) {
            continue;
        }
        let mut end = i + 3;
        while pair(end) {
            end += 2;
        }
        // `z.B.x`: a name, a file or an address.
        done = end;
        if view.char_at(end).is_some_and(char::is_alphanumeric) || !view.is_ours(i) {
            continue;
        }
        let spelled = view.shown(first..end);
        let message = format!("`{spelled}` has no space between its words, where a thin one belongs");
        let want = spelled.trim_end_matches('.').replace('.', ".\\,") + ".";
        findings.push(Rewrite::new(i..i + 1, "abbreviation", message, ".\\,").fix(format!("write `{want}`")));
    }
    for finding in findings {
        report.rewrite(finding);
    }
}

/// What closes a word's bracket or quotation before a sentence's mark.
const CLOSERS: &str = ")]'\"’”»›";

/// Whether the period at `index` ends a sentence although a lowercase word follows (`sentence-capital`):
/// not an abbreviation, in a capitalizing language, after a word of four or more letters with no period and in no list.
fn ends_sentence(report: &Report, index: usize) -> bool {
    let (analysis, view) = (report.analysis, report.text());
    let spelled = view.slice(abbreviation(view, index)).to_string();
    let listed = |list: &[String]| list.contains(&spelled);
    // an abbreviation's period follows its letters, not a closing bracket or quote (`[1].`)
    let closed = index.checked_sub(1).and_then(|k| view.char_at(k)).is_some_and(|c| CLOSERS.contains(c));
    let word = spelled.chars().filter(|c| c.is_alphabetic()).count() > 3
        && !spelled[..spelled.len() - 1].contains('.')
        && !spelled.chars().any(|c| c.is_numeric())
        && !listed(&analysis.settings.conventions.ties.abbreviations)
        && !listed(&analysis.settings.lints.sentence_capital.exceptions);
    capitalizes(report, index) && view.char_at(index) == Some('.') && (closed || word)
}

/// Whether the language at `index` (`\languagename` then) starts sentences with a capital.
fn capitalizes(report: &Report, index: usize) -> bool {
    let languages = &report.analysis.settings.lints.sentence_capital.languages;
    let language = report.text().font(index).map(|f| f.language.trim());
    language.is_some_and(|l| languages.iter().any(|c| c.eq_ignore_ascii_case(l)))
}

fn sentence_capital(report: &mut Report) {
    let view = report.text();
    let edits = report.edits();
    let exceptions = &report.analysis.settings.lints.sentence_capital.exceptions;
    let mut findings = Vec::new();
    for (byte, mark) in view.chars().match_indices(['.', '!', '?']) {
        let i = view.at(byte);
        // `$x$` or `\texttt{x}` after `?` is no word, so no sentence start.
        let Some(next) = view.text_char(i + 2).filter(|c| c.is_lowercase()) else { continue };
        if !capitalizes(report, i)
            || !view.is_word_prose(i)
            || !plain_space(report, i + 1)
            || !view.beside(i + 1)
            || !view.beside(i + 2)
        {
            continue;
        }
        // A mark with no word before it ends no sentence: `\enquote{! object not found}` opens with it.
        let closes = |c: char| c.is_alphanumeric() || CLOSERS.contains(c);
        if !view.char_at(i.wrapping_sub(1)).is_some_and(closes) {
            continue;
        }
        if mark == "." && (view.char_at(i.wrapping_sub(1)) == Some('.') || !ends_sentence(report, i)) {
            continue;
        }
        let mut end = i + 2;
        while view.char_at(end).is_some_and(char::is_alphanumeric) {
            end += 1;
        }
        let word = view.slice(i + 2..end);
        if exceptions.iter().any(|e| e == word) || word.chars().skip(1).any(char::is_uppercase) {
            continue;
        }
        findings.push((i + 2, next, view.shown(i + 2..end)));
    }
    for (at, next, word) in findings {
        let message = format!("the sentence starts with lowercase `{word}`");
        if view.is_ours(at) {
            let capital: String = next.to_uppercase().collect();
            report.rewrite(Rewrite::new(at..at + 1, "lowercase", message, capital));
            continue;
        }
        // A library set the word: a `\cref` typed after the space sets its name in lowercase.
        let Some(space) = view.span(at - 1) else { continue };
        let Some((path, text)) = edits.text(space.file) else { continue };
        let typed: String = text.columns(space.line).iter().skip(space.col as usize).take(5).collect();
        if typed == r"\cref" {
            let c = Pos::new(space.line, space.col + 2);
            let edit = Edit { path, start: c, end: Pos::new(space.line, space.col + 3), replacement: "C".into() };
            let fix = Fix::new("write `\\Cref`", Applicability::Unsafe, Some(vec![edit]));
            report.add_fix(Span { col: space.col + 1, ..space }, "lowercase", message, fix);
        }
    }
}

fn space_before_command(report: &mut Report) {
    let analysis = report.analysis;
    let ties = &analysis.settings.conventions.ties;
    let names = [&ties.unspaced[..], &ties.footnote[..]];
    // calls whose code ends a paragraph (`\begin{lstlisting}`): it takes the glue before them off (tex.web § 816)
    let enders = &analysis.facts.paragraph_enders;
    let ends: HashSet<Span> =
        analysis.facts.expansions.iter().filter(|e| enders.contains(&e.name)).map(|e| e.span).collect();
    for (span, what, runs) in sites(analysis, report.text(), &[OccKind::Label], &names, true) {
        let Some((path, _, at, width)) = glue_before(report, span) else { continue };
        if ends.contains(&span) && !analysis.facts.kept_spaces.contains_key(&at) {
            continue;
        }
        let footnote = ties.footnote.contains(&runs);
        let cost = match footnote {
            true => "so the mark can be set away from the word it belongs to",
            false => "so the mark can move to the next line, and `\\pageref` can then name the next page",
        };
        let fix = (at.line == span.line).then(|| write_over(&path, at, width, ""));
        report.add_fix(
            at,
            if footnote { "footnote" } else { "pagereference" },
            format!("line may break before {what}: a space stands in front of it, {cost}"),
            Fix::new("delete the space", Applicability::Unsafe, fix),
        );
    }
}

fn space_before_punctuation(report: &mut Report) {
    let (view, facts) = (report.text(), &report.analysis.facts);
    // the spaces the document's own macros hold, each with its macro
    let own = facts.defs.iter().filter(|d| view.document(d.span.file));
    let bodies = own.filter_map(|d| Some((d.name, d.mac.as_ref()?)));
    let held: HashMap<Span, Sym> = bodies
        .flat_map(|(name, m)| m.replacement_text.iter().filter(|t| t.is_space()).map(move |t| (t.span, name)))
        .collect();
    let taken: HashSet<u32> = facts.text.taken().into_iter().collect();
    let mut findings = Vec::new();
    for (at, mark) in view.find(|c| PUNCTUATION.contains(c)) {
        let Some(i) = at.checked_sub(1).filter(|i| *i > 0) else { continue };
        // The mark must follow the space directly: a command between them changes the page. A macro's own space
        // stands elsewhere in the source, so the run says whether it stayed.
        let ends = || {
            let span = view.span(i).filter(|s| facts.kept_spaces.contains_key(s))?;
            held.get(&span).filter(|_| view.beside(i + 1) && !taken.contains(&(i as u32)))
        };
        let ends = if view.joined(i + 1) { None } else { ends() };
        if view.char_at(i - 1) == Some(' ') || !view.joined(i + 1) && ends.is_none() {
            continue;
        }
        // `x :: T` and `x := 1` are operators, not a colon.
        if mark == ':' && matches!(view.char_at(i + 2), Some(':' | '=')) {
            continue;
        }
        if !plain_space(report, i) || !view.is_word_prose(i + 1) || view.in_ligature(i + 1) {
            continue;
        }
        if let Some(name) = ends {
            let name = report.cs(*name);
            let message = format!("space before `{mark}`: the text of `{name}` ends with one");
            let fix = format!("end the text of `{name}` without a space: a line end there needs a `%`");
            findings.push(Rewrite::told(i + 1..i + 2, "punctuation", message, fix));
            continue;
        }
        let message = format!("space before `{mark}`: it stands between the word and the mark");
        findings.push(Rewrite::new(i..i + 1, "punctuation", message, "").fix("delete the space"));
    }
    for finding in findings {
        report.rewrite(finding);
    }
}

fn double_space(report: &mut Report) {
    let analysis = report.analysis;
    let view = report.text();
    let edits = report.edits();
    let mut ties = Vec::new();
    for expansion in &analysis.facts.expansions {
        let span = expansion.span;
        if expansion.package.is_some() || span.col == 0 || !view.document(span.file) {
            continue;
        }
        if !analysis.settings.conventions.ties.hard.contains(&analysis.interner.cs(expansion.name))
            || !view.prose_at(span)
        {
            continue;
        }
        let Some((path, source)) = edits.text(span.file) else { continue };
        let line = source.columns(span.line);
        let before = space_before(analysis, &source, span).filter(|(_, _, modes)| glue(*modes));
        // the space with what stands between it and the tie: more of them, or a line end and the indent behind it
        let found = before.map(|(at, ..)| (at, Pos::of(span))).or_else(|| {
            let col = command_end(&line, span.col);
            let at = Span { file: span.file, line: span.line, col };
            let blanks = line.iter().skip(col as usize - 1).take_while(|c| **c == ' ').count() as u32;
            let read = analysis.facts.spaces.get(&at).is_some_and(|modes| glue(*modes));
            (read && blanks > 0).then(|| (at, Pos::new(at.line, col + blanks)))
        });
        if let Some((at, end)) = found.filter(|(at, _)| view.prose_at(*at)) {
            ties.push((at, Edit { path, start: Pos::of(at), end, replacement: String::new() }));
        }
    }
    for (at, edit) in ties {
        report.add_fix(
            at,
            "tie",
            "a tie and an ordinary space stand next to each other, so two interword spaces reached the page".into(),
            Fix::new("delete the ordinary space", Applicability::Safe, Some(vec![edit])),
        );
    }
    // Two glues in a row with nothing between them: chktex's warning 30, off by default there.
    let mut pairs = Vec::new();
    for (i, _) in view.find(|c| c == ' ') {
        if i == 0 || view.char_at(i - 1) != Some(' ') || !plain_space(report, i) || !plain_space(report, i - 1) {
            continue;
        }
        let (Some(first), Some(second)) = (view.span(i - 1), view.span(i)) else { continue };
        let Some((_, source)) = edits.text(first.file) else { continue };
        let line = source.columns(first.line);
        // Only a group between them: a tie is the other rule's, and \unskip may have taken the glue back.
        let between = line.get(first.col as usize..second.col as usize - 1);
        if first.line != second.line || !between.is_some_and(|gap| gap.iter().all(|c| matches!(c, '{' | '}'))) {
            continue;
        }
        pairs.push(i);
    }
    for i in pairs {
        let message = "the run appended two interword spaces in a row, so both reached the page".to_string();
        report.rewrite(Rewrite::new(i..i + 1, "twice", message, "").fix("delete one of the spaces").at(Severity::Info));
    }
}

fn parenthesis_spacing(report: &mut Report) {
    let view = report.text();
    let mut code = HashSet::default();
    let mut findings = Vec::new();
    for (i, paren) in view.find(|c| matches!(c, '(' | ')')) {
        // Code shown as text: a call ([`View::is_word_prose`] leaves the typewriter family out).
        if !view.is_word_prose(i) || code.contains(&i) {
            continue;
        }
        if let Some(close) = call(view, i) {
            code.insert(close);
            continue;
        }
        let open = paren == '(';
        let inside = match open {
            true => Some(i + 1),
            false => i.checked_sub(1),
        };
        // Characters set in another box may stand elsewhere on the page.
        let near = |k: usize| view.beside(k.max(i));
        if inside.is_some_and(|k| plain_space(report, k) && near(k)) {
            let side = if open { "after" } else { "in front of" };
            let message = format!("space {side} the `{paren}`, inside the parentheses");
            let at = inside.unwrap_or(i);
            findings.push(Rewrite::new(at..at + 1, "parenthesis", message, "").fix("delete the space"));
            continue;
        }
        let outside = match open {
            true => i.checked_sub(1),
            false => Some(i + 1),
        };
        // A word with a parenthesized part (`file(s)`, `f(x)`, `(re)executed`) is one word. A one-letter prefix is a label (`(c)three`).
        let partner = |k: usize| match view.char_at(k) {
            Some(')') if open => Some(true),
            Some('(') if !open => Some(i - k > 2),
            Some(c) if c.is_whitespace() => Some(false),
            Some(_) => None,
            None => Some(false),
        };
        // bounds the scan each parenthesis costs
        const WORD_CHARS: usize = 32;
        let one_word = match open {
            true => (i + 1..i + WORD_CHARS).find_map(partner),
            false => (i.saturating_sub(WORD_CHARS)..i).rev().find_map(partner),
        }
        .unwrap_or(false);
        if !one_word && outside.filter(|&k| near(k)).and_then(|k| view.text_char(k)).is_some_and(char::is_alphabetic) {
            let side = if open { "in front of" } else { "after" };
            let message = format!("missing space {side} the `{paren}`: it is set against the word");
            let want = if open { format!(" {paren}") } else { format!("{paren} ") };
            let fix = "put a space on the other side";
            findings.push(Rewrite::new(i..i + 1, "parenthesis", message, want).fix(fix).at(Severity::Info));
        }
    }
    for finding in findings {
        report.rewrite(finding);
    }
}

/// Where the comment starts that alone stands between the characters at `from` and `to`, a later line's, and
/// whether it holds text. Closing braces may stand before it, and commands' opening ones before `to`.
fn comment_between(source: &Text, from: Span, to: Span) -> Option<(u32, bool)> {
    let line = source.columns(from.line);
    let at = (from.col as usize..line.len()).find(|&c| line[c] != '}')?;
    let comment = |l: &[char]| l.iter().find(|c| !c.is_whitespace()) == Some(&'%');
    if line[at] != '%' || !(from.line + 1..to.line).all(|l| comment(&source.columns(l))) {
        return None;
    }
    let ahead: String = source.columns(to.line).iter().take(to.col as usize - 1).collect();
    // `\emph{\textbf{`: each command opens the group the character stands in
    let opens = |call: &str| call.strip_prefix('\\').is_some_and(|n| n.chars().all(char::is_alphabetic));
    let calls = ahead.trim_start();
    let only_opens = calls.is_empty() || calls.strip_suffix('{').is_some_and(|c| c.split('{').all(opens));
    only_opens.then(|| (at as u32 + 1, line[at + 1..].iter().any(|c| c.is_alphanumeric())))
}

fn comment_eats_space(report: &mut Report) {
    let view = report.text();
    let mut findings = Vec::new();
    for i in 1..view.len() {
        let (Some(from), Some(to)) = (view.span(i - 1), view.span(i)) else { continue };
        if from.file != to.file || to.line <= from.line || !view.beside(i) {
            continue;
        }
        let (Some(last), Some(next)) = (view.text_char(i - 1), view.text_char(i)) else { continue };
        if !next.is_alphabetic() || !view.is_word_prose(i - 1) || !view.is_word_prose(i) {
            continue;
        }
        let Some((path, source)) = report.edits().text(from.file) else { continue };
        let Some((at, text)) = comment_between(&source, from, to) else { continue };
        // an empty comment joins what belongs together: a word, a file name, initials
        let ends = match last {
            '.' => next.is_uppercase() && view.word_before(i - 1).chars().count() > 1,
            c => ",;!?".contains(c),
        };
        let apart = last.is_alphabetic() || PUNCTUATION.contains(last) || CLOSERS.contains(last);
        if !(ends || text && apart) {
            continue;
        }
        let word = view.word_range_before(if last.is_alphanumeric() { i } else { i - 1 });
        let set = view.shown(word.start..view.word_range_after(i).end);
        findings.push((Span { col: at, ..from }, path, set));
    }
    for (at, path, set) in findings {
        report.add_fix(
            at,
            "comment",
            format!("the comment takes the line end with it: the run set `{set}` without a space"),
            Fix::new("put a space before the `%`", Applicability::Unsafe, Some(write_over(&path, at, 0, " "))),
        );
    }
}

fn footnote_before_punctuation(report: &mut Report) {
    use crate::engine::tex::{Catcode, Tok};
    let (analysis, view) = (report.analysis, report.text());
    let languages = &analysis.settings.lints.footnote_before_punctuation.languages;
    let mut findings = Vec::new();
    // a listed command the document defines anew is what its own text does
    let anew: HashSet<String> = (analysis.facts.defs.iter())
        .filter(|d| view.document(d.span.file))
        .map(|d| analysis.interner.cs(d.name))
        .collect();
    for (span, name, runs) in sites(analysis, view, &[], &[&analysis.settings.conventions.ties.footnote], true) {
        if name == runs && anew.contains(&name) {
            continue;
        }
        let Some((path, source, mut scan, call)) = report.edits().command(span) else { continue };
        // the arguments touch the command and each other
        let mut end = call.end;
        while let Some(next) = scan.peek().filter(|l| l.start == end) {
            let argument = match next.tok {
                Tok::Chr(_, Catcode::Begin) => scan.group(),
                Tok::Chr('[', _) => scan.optional(),
                _ => break,
            };
            let Some(argument) = argument else { break };
            end = argument.end;
        }
        let line = source.columns(end.line);
        let char = |line: &[char], col: u32| line.get((col as usize).wrapping_sub(1)).copied();
        let Some(mark) = char(&line, end.col).filter(|c| PUNCTUATION.contains(*c)) else { continue };
        // `.5`, `...` and `.''` are more than a mark that ends a clause
        if char(&line, end.col + 1).is_some_and(|c| !c.is_whitespace() && !matches!(c, '%' | '~' | '}' | '\\')) {
            continue;
        }
        // a word or what closes one touches the command
        let before = char(&source.columns(span.line), span.col.wrapping_sub(1));
        if !before.is_some_and(|c| c.is_alphanumeric() || CLOSERS.contains(c) || matches!(c, '}' | '$')) {
            continue;
        }
        let at = Span { file: span.file, line: end.line, col: end.col };
        let Some(i) = view.at_span(at).filter(|i| view.is_word_prose(*i)) else { continue };
        let language = view.font(i).map(|f| f.language.trim());
        if language.is_some_and(|l| languages.iter().any(|c| c.eq_ignore_ascii_case(l))) {
            findings.push((span, at, path, name, mark));
        }
    }
    for (span, at, path, name, mark) in findings {
        let moved = write_over(&path, span, 0, &mark.to_string()).into_iter().chain(write_over(&path, at, 1, ""));
        report.add_fix(
            span,
            "footnote",
            format!("the mark of `{name}` stands before the `{mark}`: English sets it after the punctuation"),
            Fix::new(format!("write the `{mark}` in front of `{name}`"), Applicability::Unsafe, Some(moved.collect())),
        );
    }
}
