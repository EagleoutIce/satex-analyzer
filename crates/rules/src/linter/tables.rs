//! Tables: how their numbers line up and how they are ruled, read from the
//! source of each `tabular` the run entered, cell by cell as the column
//! specification and `&`, `\\` divide it.

use crate::analysis::facts::Code;
use crate::engine::builtins::OccKind;
use crate::engine::tex::{Catcode, CatcodeTable, Span, Tok};
use crate::linter::fix::{Pos, Scan, Text};
use crate::linter::text::View;
use crate::linter::{Category, Ref, Report, Rule, Severity, Source};
use crate::plugins::augment::{Draft, Subject};

pub static RULES: &[Rule] = &[
    Rule {
        code: Code::NumbersNotAligned,
        since: "0.2.0",
        category: Category::Style,
        severity: Severity::Info,
        summary: "numbers not aligned",
        explanation: "\
A column of numbers is read by comparing them, which works when each digit
stands under the digit of the same place: the units under the units, the
decimal marks under each other.  An `l` or `c` column sets numbers of
different lengths ragged, and an `r` column lines up only numbers with as many
decimals.  [siunitx](https://ctan.org/pkg/siunitx)'s `S` column aligns them at
the decimal mark (siunitx § 4.13). Its header, not a number, goes in
braces: `{Time}`.

The rule reads the table's source: a column whose cells below the header are
all numbers, as many as `conventions.tables.numbers` says or more, set in a
column that does not align them.",
        references: &[Ref { source: Source::Siunitx, at: "4.13" }],
        fixes: &[],
        engines: &[],
        run: numbers_not_aligned,
    },
    Rule {
        code: Code::InconsistentPrecision,
        since: "0.2.0",
        category: Category::Style,
        severity: Severity::Info,
        summary: "different decimals in a column",
        explanation: "\
`1.5`, `2.25` and `3` in one column claim three different precisions, and do
not line up even at their decimal mark.  Give them one precision.  An `S`
column of [siunitx](https://ctan.org/pkg/siunitx) rounds them with
`round-mode = places, round-precision = …`.",
        references: &[Ref { source: Source::Siunitx, at: "4.6" }],
        fixes: &[],
        engines: &[],
        run: inconsistent_precision,
    },
    Rule {
        code: Code::UnitInCells,
        since: "0.2.0",
        category: Category::Style,
        severity: Severity::Info,
        summary: "unit repeated in every cell",
        explanation: "\
A unit repeated in every cell of a column says the same thing on each line
and pushes the numbers out of alignment.  The
[SI brochure](https://www.bipm.org/en/publications/si-brochure) (9th ed.,
§ 5.4.1) heads such a column with the quantity and its unit, as
`Time / ms`. With [siunitx](https://ctan.org/pkg/siunitx), `{Time / \\unit{ms}}`
over an `S` column of bare numbers.",
        references: &[Ref { source: Source::SiBrochure, at: "5.4.1" }, Ref { source: Source::Siunitx, at: "\\unit" }],
        fixes: &[],
        engines: &[],
        run: unit_in_cells,
    },
    Rule {
        code: Code::TableRules,
        since: "0.2.0",
        category: Category::Style,
        severity: Severity::Info,
        summary: "vertical rules or hline in a table",
        explanation: "\
[booktabs](https://ctan.org/pkg/booktabs) gives a table three rules of
different weights, `\\toprule`, `\\midrule` and `\\bottomrule`, with space
around them, and asks for no vertical rules at all (§ 2 of its manual): the
columns are separated by their space, and `\\hline` sets every rule alike and
too close to the text.  A table of fewer rows than `lints.table-rules.rows`
(3) is left alone.",
        references: &[Ref { source: Source::Booktabs, at: "2" }],
        fixes: &[],
        engines: &[],
        run: table_rules,
    },
];

/// One table as its source has it.
struct Table {
    begin: Span,
    /// The column types as written, a package's with its `[…]` options.
    columns: Vec<String>,
    vertical: bool,
    hline: bool,
    /// The rows that are cells only, each cell's text and where it starts.
    rows: Vec<Vec<(String, Pos)>>,
    /// Every row with text, spanning cells or not.
    lines: usize,
}

/// A number as a table cell spells it.
#[derive(Debug, PartialEq)]
struct Number {
    digits: usize,
    decimals: Option<usize>,
    unit: Option<String>,
}

/// Shared by the rules on them ([`crate::linter::shared::Index::derived`]).
fn tables(report: &Report) -> std::rc::Rc<Vec<Table>> {
    report.index().derived("", || read_tables(report))
}

fn read_tables(report: &Report) -> Vec<Table> {
    let analysis = report.analysis();
    analysis.timings.made("tables");
    let view = report.text();
    let (mut out, mut seen) = (Vec::new(), crate::fixed::HashSet::default());
    // Where the run set a rule across, and which of those commands come down to a plain one.
    let across = |r: &&(u32, crate::analysis::facts::Rule, Span, u32)| r.1 == crate::analysis::facts::Rule::Horizontal;
    let across: crate::fixed::HashSet<Span> = analysis.facts.text.rules.iter().filter(across).map(|r| r.2).collect();
    let kin = report.index().kin(&analysis.settings.conventions.tables.plain_rules);
    let rule = |at: Span| across.contains(&at).then(|| view.commands_at(at).iter().any(|c| kin.has(analysis, *c)));
    for occurrence in &analysis.facts.occurrences {
        if occurrence.kind != OccKind::BeginEnvironment || !occurrence.certain {
            continue;
        }
        let Some(skip) = analysis.settings.conventions.tables.environments.get(&occurrence.key) else { continue };
        let found = report.index().stands(occurrence).find_map(|at| {
            let (_, text) = report.edits().text(at.file)?;
            read(&text, view, at, *skip, &rule)
        });
        // the text of a macro or a loop runs again
        out.extend(found.filter(|table| seen.insert(table.begin)));
    }
    out
}

/// The table at `begin`, if its source reads as one. Cell ends and commands count as the run read them
/// ([`View::read_as_lexed`]). `rule` says whether the command at a place set a rule across, and if a plain one.
fn read(text: &Text, view: &View, begin: Span, skip: usize, rule: &dyn Fn(Span) -> Option<bool>) -> Option<Table> {
    let mut scan = Scan::at(text, Pos::new(begin.line, begin.col), CatcodeTable::latex())?;
    let head = scan.advance()?;
    if scan.name(&head)? != "begin" {
        return None;
    }
    scan.group()?;
    for _ in 0..skip {
        scan.group()?;
    }
    scan.optional();
    let spec = scan.group()?;
    let (columns, vertical) = columns(text.slice(spec.inner_start, spec.inner_end)?, 0)?;
    let mut table = Table { begin, columns, vertical, hline: false, rows: Vec::new(), lines: 0 };
    let (mut row, mut cell, mut depth, mut spans) = (Vec::new(), None::<Pos>, 0usize, false);
    let at = |pos: Pos| Span::new(begin.file, pos.line, pos.col);
    // Environments a cell holds, whose `\end` ends no table.
    let mut nested = 0usize;
    while let Some(lexeme) = scan.advance() {
        let structure = match lexeme.tok {
            Tok::Chr(_, Catcode::Tab | Catcode::Begin | Catcode::End) => Some(None),
            Tok::Cs(_) => Some(scan.name(&lexeme)),
            _ => None,
        };
        // Not read as spelled (`\verb|&|`, `\end@x`) is cell text.
        if structure.is_some_and(|name| !view.read_as_lexed(begin.file, lexeme.start, name)) {
            cell.get_or_insert(lexeme.start);
            continue;
        }
        match lexeme.tok {
            Tok::Chr(_, Catcode::Begin) => depth += 1,
            Tok::Chr(_, Catcode::End) if depth == 0 => break,
            Tok::Chr(_, Catcode::End) => depth -= 1,
            Tok::Chr(_, Catcode::Tab) if depth == 0 => {
                row.push(cell_text(text, cell.take(), lexeme.start));
                continue;
            }
            Tok::Cs(_) if depth == 0 => match scan.name(&lexeme)? {
                "begin" => nested += 1,
                "end" if nested > 0 => nested -= 1,
                "end" => {
                    row.push(cell_text(text, cell.take(), lexeme.start));
                    push_row(&mut table, std::mem::take(&mut row), spans);
                    return Some(table);
                }
                "\\" | "tabularnewline" => {
                    row.push(cell_text(text, cell.take(), lexeme.start));
                    push_row(&mut table, std::mem::take(&mut row), std::mem::take(&mut spans));
                    scan.optional();
                    continue;
                }
                // Rules stand between rows, and are no cell's text, nor are the arguments read with them:
                // what follows in `(…)`, `[…]` or `{…}` and set no character at its own place.
                _ if let Some(plain) = rule(at(lexeme.start)).filter(|_| cell.is_none()) => {
                    table.hline |= plain;
                    while let Some(arg) = scan.delimited('(', ')').or_else(|| scan.optional()).or_else(|| scan.group())
                    {
                        if arg.inner.iter().any(|l| view.at_span(at(l.start)).is_some()) {
                            cell = Some(arg.start);
                            break;
                        }
                    }
                    continue;
                }
                "multicolumn" | "multirow" | "input" | "include" => spans = true,
                _ => {}
            },
            Tok::Chr(_, Catcode::Space) if cell.is_none() => continue,
            _ => {}
        }
        cell.get_or_insert(lexeme.start);
    }
    None
}

fn cell_text(text: &Text, start: Option<Pos>, end: Pos) -> (String, Pos) {
    let start = start.unwrap_or(end);
    (text.slice(start, end).unwrap_or_default().trim().to_string(), start)
}

/// A row whose cells line up with the columns: none spans several, and an empty last line is no row.
fn push_row(table: &mut Table, row: Vec<(String, Pos)>, spans: bool) {
    let empty = row.iter().all(|(text, _)| text.is_empty());
    table.lines += usize::from(!empty);
    if !spans && !empty && row.len() <= table.columns.len() {
        table.rows.push(row);
    }
}

/// Most levels of nested `*{n}{…}` read, and most columns they expand to: past either the table is not read.
const MAX_STAR_DEPTH: usize = 4;
const MAX_COLUMNS: usize = 1024;

/// The column types of a specification and whether it has a vertical rule. `None`: not read, as what it is cannot be told.
fn columns(spec: &str, depth: usize) -> Option<(Vec<String>, bool)> {
    let mut chars = spec.chars().peekable();
    let (mut out, mut vertical) = (Vec::new(), false);
    // `{…}` after the type letter, balanced.
    let group = |chars: &mut std::iter::Peekable<std::str::Chars>| -> Option<String> {
        while chars.peek().is_some_and(|c| c.is_whitespace()) {
            chars.next();
        }
        if chars.next()? != '{' {
            return None;
        }
        let (mut text, mut depth) = (String::new(), 1);
        for c in chars.by_ref() {
            match c {
                '{' => depth += 1,
                '}' => depth -= 1,
                _ => {}
            }
            if depth == 0 {
                return Some(text);
            }
            text.push(c);
        }
        None
    };
    while let Some(c) = chars.next() {
        match c {
            c if c.is_whitespace() => {}
            '|' => vertical = true,
            '@' | '!' | '>' | '<' => {
                group(&mut chars)?;
            }
            '*' => {
                if depth >= MAX_STAR_DEPTH {
                    return None;
                }
                let times: usize = group(&mut chars)?.trim().parse().ok()?;
                let (inner, rule) = columns(&group(&mut chars)?, depth + 1)?;
                vertical |= rule;
                if inner.len().saturating_mul(times).saturating_add(out.len()) > MAX_COLUMNS {
                    return None;
                }
                for _ in 0..times {
                    out.extend(inner.iter().cloned());
                }
            }
            // `l`, a package's type with its `[…]` options, or one `\newcolumntype` made.
            // `p`, `m`, `b` take a width and dcolumn's `D` three arguments.
            _ => {
                let args = if c == 'D' { 3 } else { usize::from(matches!(c, 'p' | 'm' | 'b')) };
                for _ in 0..args {
                    group(&mut chars)?;
                }
                let mut kind = if matches!(c, 'm' | 'b') { 'p' } else { c }.to_string();
                if chars.peek() == Some(&'[') {
                    kind.extend(chars.by_ref().take_while(|c| *c != ']'));
                    kind.push(']');
                }
                out.push(kind);
            }
        }
    }
    Some((out, vertical))
}

/// A cell that is a number: digits, a decimal mark and more digits, a sign,
/// a unit after it; `$…$` around it as math.
fn number(cell: &str, unit_length: usize) -> Option<Number> {
    let shell = |open: &str, close: &str| cell.strip_prefix(open).and_then(|c| c.strip_suffix(close));
    let cell = shell("$", "$").or_else(|| shell("\\num{", "}")).unwrap_or(cell).trim();
    let cell = cell.strip_prefix(['-', '+', '\u{2212}']).unwrap_or(cell);
    let digits = cell.chars().take_while(char::is_ascii_digit).count();
    if digits == 0 {
        return None;
    }
    let mut rest = &cell[digits..];
    let mut decimals = None;
    if let Some(after) = rest.strip_prefix(['.', ',']) {
        let n = after.chars().take_while(char::is_ascii_digit).count();
        if n > 0 {
            decimals = Some(n);
            rest = &after[n..];
        }
    }
    let rest = rest.trim_start_matches([' ', '~']).trim_start_matches("\\,").trim_start_matches("\\ ").trim();
    let unit = (!rest.is_empty()).then(|| rest.replace("\\%", "%"));
    let unit_like =
        |u: &str| u.chars().all(|c| c.is_alphabetic() || "%°/^\u{b5}".contains(c)) && u.chars().count() <= unit_length;
    match &unit {
        Some(u) if !unit_like(u) => None,
        _ => Some(Number { digits, decimals, unit }),
    }
}

/// Each column of numbers: its number, type, numbers with their positions, and header.
/// A column counts when every filled cell below its header is a number, two or more.
fn number_columns(
    table: &Table,
    conv: &crate::project::config::Tables,
) -> Vec<(usize, String, Vec<Number>, Pos, String)> {
    let number = |text: &str| number(text, conv.unit_length);
    let mut out = Vec::new();
    for (j, kind) in table.columns.iter().enumerate() {
        let cells: Vec<&(String, Pos)> = table.rows.iter().filter_map(|row| row.get(j)).collect();
        let first = cells.iter().position(|(text, _)| number(text).is_some());
        let Some(first) = first else { continue };
        let numbers: Option<Vec<Number>> =
            cells[first..].iter().filter(|(text, _)| !text.is_empty()).map(|(text, _)| number(text)).collect();
        if let Some(numbers) = numbers.filter(|n| n.len() >= conv.numbers) {
            let header = cells[..first].iter().rev().find(|(text, _)| !text.is_empty());
            let header = header.map_or("Header", |(text, _)| text.as_str()).to_string();
            out.push((j + 1, kind.clone(), numbers, cells[first].1, header));
        }
    }
    out
}

fn span_at(table: &Table, at: Pos) -> Span {
    Span::new(table.begin.file, at.line, at.col)
}

fn all_equal<T: PartialEq>(mut values: impl Iterator<Item = T>) -> bool {
    let Some(first) = values.next() else { return true };
    values.all(|v| v == first)
}

fn numbers_not_aligned(report: &mut Report) {
    for table in tables(report).iter() {
        for (column, kind, numbers, at, header) in number_columns(table, &report.analysis().settings.conventions.tables)
        {
            if !matches!(kind.as_str(), "l" | "c" | "r" | "p" | "X") {
                continue;
            }
            let same_decimals = all_equal(numbers.iter().map(|n| n.decimals.unwrap_or(0)));
            let same_digits = all_equal(numbers.iter().map(|n| n.digits));
            if same_decimals && (kind == "r" || same_digits) {
                continue;
            }
            let decimals = numbers.iter().any(|n| n.decimals.is_some());
            let (message, fix) = match kind == "r" {
                true => (format!("numeric column {column} is right-aligned, not on the decimal separator"), None),
                false => (
                    format!("numeric column {column} is set `{kind}`: right-align it with `r`"),
                    Some(format!("set column {column} as `r` in the column specification")),
                ),
            };
            let subject = Subject::Alignment { kind: &kind, column, header: &header, decimals };
            report.add_reviewed(span_at(table, at), "tabular", Draft { subject, message, fix, keep: true });
        }
    }
}

fn inconsistent_precision(report: &mut Report) {
    for table in tables(report).iter() {
        for (column, kind, numbers, at, _) in number_columns(table, &report.analysis().settings.conventions.tables) {
            let places = numbers.iter().map(|n| n.decimals.unwrap_or(0));
            let (low, high) = (places.clone().min().unwrap_or(0), places.max().unwrap_or(0));
            if low == high {
                continue;
            }
            let message = format!(
                "numeric column {column} mixes {low} to {high} decimal places: give every number one precision"
            );
            // Unknown types may round: only known ones keep the finding.
            let keep = matches!(kind.as_str(), "l" | "c" | "r" | "p" | "X" | "D");
            let subject = Subject::Precision { kind: &kind, column, low, high };
            let fix = Some("round them by hand".to_string());
            report.add_reviewed(span_at(table, at), "tabular", Draft { subject, message, fix, keep });
        }
    }
}

/// LaTeX's spellings of unit signs, as the characters they print.
const SIGNS: [(&str, &str); 24] = [
    (r"$^\circ$", "°"),
    (r"^{\circ}", "°"),
    (r"^\circ", "°"),
    (r"\textdegree{}", "°"),
    (r"\textdegree", "°"),
    (r"\degree", "°"),
    (r"\%", "%"),
    (r"\Omega", "Ω"),
    (r"\textohm", "Ω"),
    (r"\textmu", "µ"),
    (r"\mu", "µ"),
    (r"\mathrm", ""),
    (r"\text", ""),
    (r"\cdot", "·"),
    (r"\pm", "±"),
    (r"^{-1}", "⁻¹"),
    (r"^{2}", "²"),
    (r"^2", "²"),
    (r"^3", "³"),
    (r"\,", " "),
    (r"\ ", " "),
    ("~", " "),
    ("$", ""),
    ("{}", ""),
];

/// A cell of a unit: whether a number stands before it, a range or `±` among them, and the unit.
fn quantity_cell(cell: &str) -> (bool, String) {
    let plain = SIGNS.iter().fold(cell.to_string(), |cell, (from, to)| cell.replace(from, to)).replace(['{', '}'], "");
    let mut rest = plain.trim().trim_start_matches(['-', '+', '−']);
    let digit = |c: char| c.is_ascii_digit();
    let number = rest.starts_with(digit);
    while rest.starts_with(digit) {
        rest = rest.trim_start_matches(|c: char| digit(c) || matches!(c, '.' | ',')).trim_start();
        // the other end of a range, or the error
        for between in ["±", "--", "–"] {
            if let Some(next) = rest.strip_prefix(between) {
                rest = next.trim_start();
            }
        }
    }
    (number, rest.replace(' ', ""))
}

fn unit_in_cells(report: &mut Report) {
    let analysis = report.analysis();
    let conv = &analysis.settings.conventions;
    let siunitx = analysis.defined(&conv.units.quantity) || analysis.defined(&conv.units.legacy);
    let known = |unit: &str| {
        crate::linter::units::unit(&conv.units, unit).is_some()
            || crate::engine::value::UNITS.iter().any(|(name, ..)| *name == unit)
    };
    for table in tables(report).iter() {
        let mut numbers_before = false;
        for j in 0..table.columns.len() {
            let cells: Vec<_> = table.rows.iter().filter_map(|row| row.get(j)).collect();
            // after the header: a number with a unit, or the unit alone beside a column of numbers
            let fits = |(number, unit): &(bool, String)| known(unit) && (*number || numbers_before);
            let counts = |text: &str| {
                let end = text.find(|c: char| !c.is_ascii_digit()).unwrap_or(text.len());
                end > 0 && crate::linter::units::counts(&conv.units, &text[..end], &text[end..])
            };
            let first = cells.iter().position(|(text, _)| fits(&quantity_cell(text)) && !counts(text.trim()));
            let body = &cells[first.unwrap_or(cells.len())..];
            let found: Vec<_> = body.iter().filter(|(t, _)| !t.is_empty()).map(|(t, _)| quantity_cell(t)).collect();
            let numbers = found.iter().filter(|(number, _)| *number).count();
            let repeated = found.len() >= conv.tables.numbers
                && found.first().is_some_and(fits)
                && (numbers == 0 || numbers == found.len())
                && all_equal(found.iter().map(|(_, unit)| unit));
            if repeated {
                let (column, unit) = (j + 1, &found[0].1);
                let header = cells[..cells.len() - body.len()].iter().rev().find(|(text, _)| !text.is_empty());
                let header = header.map_or("Header", |(text, _)| text.as_str());
                let message = match numbers {
                    0 => format!("column {column} holds only the unit `{unit}`: name it once in the header"),
                    _ => {
                        format!("every number in column {column} repeats the unit `{unit}`: name it once in the header")
                    }
                };
                let head = match quantity_cell(header).1.contains(unit.as_str()) {
                    true => format!("keep the header `{header}`, which names the unit"),
                    false => format!("head the column `{header} / {unit}`"),
                };
                let cells = match siunitx {
                    true => "set the bare numbers in an `S` column, the header in braces",
                    false => "leave bare numbers in the cells",
                };
                report.add(span_at(table, body[0].1), "tabular", message, Some(format!("{head} and {cells}")));
            }
            numbers_before = cells.iter().filter(|(text, _)| quantity_cell(text).0).count() >= conv.tables.numbers;
        }
    }
}

fn table_rules(report: &mut Report) {
    let analysis = report.analysis();
    let rows = analysis.settings.lints.table_rules.rows;
    // the rules are there once anything defines them: booktabs, or a class with its own (memoir)
    let defined = analysis.interner.lookup("toprule").is_some_and(|s| analysis.env.is_defined(s));
    let load = if defined { "" } else { "add `\\usepackage{booktabs}`, " };
    for table in tables(report).iter().filter(|t| t.lines >= rows) {
        let how = match (table.vertical, table.hline) {
            (true, true) => "vertical rules and `\\hline`",
            (true, false) => "vertical rules",
            (false, true) => "`\\hline`",
            (false, false) => continue,
        };
        let drop = if table.vertical { "drop the `|` and " } else { "" };
        report.add(
            table.begin,
            "tabular",
            format!("{how} instead of booktabs rules: {drop}use `\\toprule`, `\\midrule`, `\\bottomrule`"),
            Some(format!("{load}put `\\toprule` above the header, `\\midrule` below it and `\\bottomrule` at the end")),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cell_is_a_number_with_its_decimals_and_unit() {
        let n = |d, decimals, unit: Option<&str>| Some(Number { digits: d, decimals, unit: unit.map(str::to_string) });
        let number = |cell| number(cell, crate::project::config::Tables::default().unit_length);
        assert_eq!(number("12.5"), n(2, Some(1), None));
        assert_eq!(number("$-3,25$"), n(1, Some(2), None));
        assert_eq!(number("\\num{2.25}"), n(1, Some(2), None));
        assert_eq!(number("4 ms"), n(1, None, Some("ms")));
        assert_eq!(number("7\\,\\%"), n(1, None, Some("%")));
        assert_eq!(number("80%"), n(2, None, Some("%")));
        assert_eq!(number("Mean"), None);
        assert_eq!(number("3 apples and more"), None);
    }

    #[test]
    fn a_specification_gives_its_columns() {
        let kinds = |spec| columns(spec, 0).map(|(kinds, rule)| (kinds.join(" "), rule));
        assert_eq!(kinds("|l|c|r|"), Some(("l c r".into(), true)));
        assert_eq!(kinds("@{}lp{3cm}S@{}"), Some(("l p S".into(), false)));
        assert_eq!(
            kinds("S[round-mode=places]S[table-format=1.2]r"),
            Some(("S[round-mode=places] S[table-format=1.2] r".into(), false))
        );
        assert_eq!(kinds("*{3}{c}>{\\bfseries}l"), Some(("c c c l".into(), false)));
        assert_eq!(kinds("lY"), Some(("l Y".into(), false)));
    }

    /// `*{n}{…}` stands for its columns n times (array.sty `\@xexnoop`), so a count cut short puts the later columns' cells
    /// past the table. Faults pinned: at most 64 repetitions, and a `*` nested deeper than read was a column type.
    #[test]
    fn a_star_repeats_as_often_as_it_says_or_nothing_is_read() {
        let count = |spec: &str| columns(spec, 0).map(|(kinds, _)| (kinds.len(), kinds.iter().all(|k| k == "r")));
        let nested = |levels: usize| (0..levels).fold("r".to_string(), |inner, _| format!("*{{2}}{{{inner}}}"));
        assert_eq!(count("*{70}{r}"), Some((70, true)));
        assert_eq!(count(&nested(MAX_STAR_DEPTH)), Some((1 << MAX_STAR_DEPTH, true)));
        assert_eq!(count(&nested(MAX_STAR_DEPTH + 1)), None);
        assert_eq!(count(&format!("*{{{}}}{{r}}", MAX_COLUMNS + 1)), None);
    }
}

#[cfg(test)]
mod broken_input {
    use super::*;

    /// A column specification or a cell of any spelling is read or passed over.
    #[test]
    fn no_table_text_is_too_broken() {
        const OWN: [&str; 21] = [
            "l", "c", "r", "p", "m", "b", "|", "@", "!", ">", "<", "*", "S", "X", "D", "$", "\\num{", ",", "\\,", "~",
            "µ",
        ];
        for text in crate::util::broken(&OWN, 14, 20_000) {
            columns(&text, 0);
            number(&text, 3);
        }
    }
}
