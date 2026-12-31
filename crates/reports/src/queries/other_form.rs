//! `satex/otherForm`: how the text of a call's argument is set once it is longer than a line, or fits on one. TeX code that
//! measures its argument in a box sets the two apart (latex.ltx `\\@makecaption`), and the run saw one of them only: the
//! paragraph runs again with its last word repeated, or without all but its first.

use crate::analysis::machine::{Analysis, Checkpoints};
use crate::queries::query::{self, Record};
use crate::text::{Pos, Text};
use serde_json::Value as Json;
use std::path::Path;

/// The row at `at` of `file` as set on several lines, or on one for a row of `many`. None where the text stands in no
/// argument, or no state of the last run leads there.
pub fn other_form(
    checkpoints: &Checkpoints<'_>,
    analysis: &Analysis,
    source: &str,
    file: &Path,
    at: impl FnOnce(&Text) -> Pos,
    many: bool,
) -> Option<Record> {
    let read = Text::new(crate::project::overlay::read_to_string(file).ok()?);
    let (at, text) = (at(&read), read.body());
    let name = |p: &str| p == file.to_string_lossy() || crate::analysis::machine::same_file(Path::new(p), file);
    let (row, sites) = row_of(analysis, &name, |sites| sites.iter().filter(|&&s| s <= at).max().copied())?;
    let (first, last) = (*sites.first()?, words(&read, &sites).last()?);
    let from = read.offset(first)?;
    if !in_argument(&text[..from]) {
        return None;
    }
    let edited = if many {
        let head = words(&read, &sites).next()?.1;
        let rest = text.get(head..last.1).filter(|t| !t.is_empty() && balanced(t))?;
        format!("{}{}", &text[..head], &text[head + rest.len()..])
    } else {
        // wide enough for a second line in any text font: a letter is wider than two points
        let width = row.get("shape")?.get("width")?.as_f64()?;
        let word = &text[last.0..last.1];
        let more = format!(" {word}").repeat((width / 2.0) as usize / word.chars().count() + 1);
        format!("{}{more}{}", &text[..last.1], &text[last.1..])
    };
    let run = checkpoints.paragraph_as(source, file, &edited, first.line)?;
    let (mut row, _) = row_of(&run, &name, |sites| sites.contains(&first).then_some(first))?;
    row.retain(|k, _| matches!(k.as_str(), "shape" | "align" | "detail" | "indent"));
    Some(row)
}

/// The last row whose places in the file `rank` highest.
fn row_of(
    analysis: &Analysis,
    file: &dyn Fn(&str) -> bool,
    rank: impl Fn(&[Pos]) -> Option<Pos>,
) -> Option<(Record, Vec<Pos>)> {
    let mut best: Option<(Pos, Record, Vec<Pos>)> = None;
    query::typeset_each(analysis, &mut |row| {
        if !row.contains_key("shape") || !row.get("path").and_then(Json::as_str).is_some_and(file) {
            return;
        }
        let own = |s: &&Json| s.get("same").is_none() && s.get("path").is_none();
        let place = |s: &Json| Some(Pos::new(s.get("line")?.as_u64()? as u32, s.get("col")?.as_u64()? as u32));
        let sites = row.get("sites").and_then(Json::as_array).into_iter().flatten();
        let mut sites: Vec<Pos> = sites.filter(own).filter_map(place).collect();
        sites.sort_unstable();
        if let Some(at) = rank(&sites).filter(|at| best.as_ref().is_none_or(|b| b.0 <= *at)) {
            best = Some((at, row, sites));
        }
    });
    best.map(|(_, row, sites)| (row, sites))
}

/// The words of letters the places stand in, as byte ranges.
fn words<'a>(read: &'a Text, sites: &'a [Pos]) -> impl DoubleEndedIterator<Item = (usize, usize)> + 'a {
    let text = read.body();
    sites.iter().filter_map(move |&s| {
        let at = read.offset(s)?;
        let head = text[..at].trim_end_matches(char::is_alphabetic).len();
        let tail = text[at..].trim_start_matches(char::is_alphabetic);
        let end = text.len() - tail.len();
        (end > at && !text[..head].ends_with('\\')).then_some((head, end))
    })
}

/// Braces `text` opens less those it closes, and the fewest at any place.
fn depth(text: &str) -> (i32, i32) {
    let (mut open, mut least, mut chars) = (0, 0, text.chars());
    while let Some(c) = chars.next() {
        match c {
            '\\' => drop(chars.next()),
            '{' => open += 1,
            '}' => open -= 1,
            _ => {}
        }
        least = least.min(open);
    }
    (open, least)
}

fn balanced(text: &str) -> bool {
    depth(text) == (0, 0)
}

/// Whether the paragraph's text up to a place leaves a brace open.
fn in_argument(before: &str) -> bool {
    let (open, least) = depth(before.rsplit("\n\n").next().unwrap_or_default());
    open > least
}
