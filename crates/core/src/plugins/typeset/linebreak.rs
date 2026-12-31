//! `satex/break`: the run's line breaker ([`crate::engine::linebreak::line_break`]) applied to a request's words, with
//! fonts and parameters from the paragraph at the given line.

use super::Facts;
use crate::analysis::facts::Text;
use crate::analysis::machine::Analysis;
use crate::engine::builtins::CodeTable;
use crate::engine::linebreak::{Kind, Kp, Params, Tables, line_break, set_letters};
use crate::engine::value::{Glue, Scaled, Stretch};
use serde_json::{Value as Json, json};

#[derive(Clone, Copy, PartialEq, Debug, serde::Serialize)]
pub struct Line {
    pub word: usize,
    pub at: usize,
    pub hyphen: bool,
    pub ratio: f64,
    pub order: u8,
}

pub fn lines(
    facts: &mut Facts,
    path: &str,
    line: Option<u32>,
    words: &[Word],
    indent: Scaled,
) -> Option<(Vec<Line>, Vec<Scaled>)> {
    let text = &facts.analysis.facts.text;
    let par = line.and_then(|l| paragraph(facts, path, l));
    let olds = par.map(|(from, to)| old_words(text, facts, from, to)).unwrap_or_default();
    let fallback = || {
        let mut count = std::collections::HashMap::<u16, usize>::new();
        for spot in &text.at {
            *count.entry(spot.font_state).or_default() += 1;
        }
        let state =
            count.into_iter().filter(|&(s, _)| s != 0).max_by_key(|&(s, n)| (n, std::cmp::Reverse(s))).map(|(s, _)| s);
        state.and_then(|s| font_of(facts.analysis, s)).filter(|&f| f != 0)
    };
    let last = par.and_then(|(from, to)| {
        let upto = text.breaks.partition_point(|&(at, _)| at as usize <= to);
        text.breaks[..upto].last().filter(|&&(at, _)| at as usize > from)
    });
    let params = match last {
        // the lines of a hanging paragraph are not all as wide
        Some((_, p)) if p.hang.0 != 0 => return None,
        Some(&(_, p)) => p,
        None => {
            let width = facts.dimen("hsize")?;
            let emergency = facts.dimen("emergencystretch");
            Params::read(width, emergency, facts, |f, n| f.int(n), |f, n| f.glue(n))?
        }
    };
    let [space_skip, xspace_skip] =
        ["spaceskip", "xspaceskip"].map(|n| facts.glue(n).filter(|g| *g != Glue::default()));
    let mut items = Vec::new();
    let mut origin = Vec::new();
    let mut widths: Vec<Scaled> = Vec::new();
    if indent != 0 {
        items.push(Kp::Box { w: indent, h: 0, d: 0, chr: None, lig: 0, line: None, kind: Kind::Any });
        origin.push((0, 0));
    }
    let (mut cursor, mut font, mut sf) = (0, olds.first().map(|o| o.1).or_else(fallback)?, 1000);
    for (k, Word { text: word, width }) in words.iter().enumerate() {
        let found = olds[cursor.min(olds.len())..].iter().position(|o| o.0 == *word).map(|i| cursor + i);
        let (f, space) = found.map_or((font, font), |i| (olds[i].1, olds[i].2));
        cursor = found.map_or(cursor, |i| i + 1);
        if k > 0 {
            let normal = match space_skip {
                Some(g) => g,
                None => {
                    let [w, st, sh] = [2, 3, 4].map(|p| facts.font_dimen(font, p));
                    Glue {
                        width: w?,
                        stretch: Stretch { amount: st?, order: 0 },
                        shrink: Stretch { amount: sh?, order: 0 },
                    }
                }
            };
            let extra = facts.font_dimen(font, 7)?;
            items.push(Kp::glue(crate::engine::mode::interword(normal, xspace_skip, extra, sf)));
            origin.push((k, 0));
        }
        let first = items.len();
        match width.filter(|_| found.is_none()) {
            Some(w) => {
                items.push(Kp::Box { w, h: 0, d: 0, chr: None, lig: 0, line: None, kind: Kind::Any });
                origin.push((k, 0));
            }
            None => push_letters(facts, f, word, k, &mut items, &mut origin)?,
        }
        widths.push(items[first..].iter().map(|k| k.width()).sum());
        for c in word.chars() {
            sf = crate::engine::mode::adjust_space_factor(facts.code(CodeTable::Space, c)?, Some(sf))?;
        }
        font = space;
    }
    let broken = line_break(items, 0, crate::engine::linebreak::DECENT, true, &params, None, facts)?;
    let mut out = Vec::new();
    for b in &broken.lines {
        let glues = broken.items[..b.at].iter().filter(|k| matches!(k, Kp::Glue { .. })).count();
        let (word, at, hyphen) = match broken.items.get(b.at) {
            None => (words.len(), 0, false),
            Some(Kp::Glue { .. }) => (glues + 1, 0, false),
            Some(Kp::Disc(..)) => {
                let at = match broken.points.iter().find(|p| p.0 == b.at) {
                    Some(&(_, s, j)) => origin[s].1 + j,
                    None => broken.items[..b.at]
                        .iter()
                        .rev()
                        .take_while(|k| !matches!(k, Kp::Glue { .. }))
                        .map(|k| match *k {
                            Kp::Box { chr: Some((_, c)), lig, .. } => letters(c, lig),
                            _ => 0,
                        })
                        .sum(),
                };
                (glues, at, true)
            }
            _ => return None,
        };
        out.push(Line { word, at, hyphen, ratio: b.set.0, order: b.set.1 });
    }
    Some((out, widths))
}

/// tex.web §§ 1034-1040
fn push_letters(
    facts: &mut Facts,
    f: u32,
    word: &str,
    k: usize,
    items: &mut Vec<Kp>,
    origin: &mut Vec<(usize, usize)>,
) -> Option<()> {
    let (m, z) = facts.metrics(f)?;
    if m.boundary_char().is_some() {
        return None;
    }
    let codes: Vec<u32> = word.chars().flat_map(source).map(|c| c as u32).collect();
    if codes.iter().any(|&c| !m.has_char(c)) || m.left_boundary(*codes.first()?, z).is_some() {
        return None;
    }
    let (set, _) = set_letters(&crate::engine::linebreak::Shapes::Tfm(m, z), f, &codes)?;
    let hyphen = facts.hyphen_char(f)?;
    let mut at = 0;
    for item in set {
        items.push(item);
        origin.push((k, at));
        if let Kp::Box { chr: Some((_, c)), lig, .. } = item {
            at += letters(c, lig);
            // tex.web § 1039
            if i64::from(c) == hyphen {
                items.push(Kp::Disc(None, 0, None));
                origin.push((k, at));
            }
        }
    }
    Some(())
}

#[derive(Clone, Debug, PartialEq)]
pub struct Word {
    pub text: String,
    pub width: Option<Scaled>,
}

impl Word {
    fn of(json: &Json) -> Option<Word> {
        match json {
            Json::String(t) => Some(Word { text: t.clone(), width: None }),
            Json::Array(a) => {
                Some(Word { text: a.first()?.as_str()?.to_string(), width: a.get(1).and_then(Json::as_i64) })
            }
            _ => None,
        }
    }
}

pub fn answer(facts: &mut Facts, path: &str, params: &Json) -> Json {
    let words: Option<Vec<Word>> = params["words"].as_array().and_then(|ws| ws.iter().map(Word::of).collect());
    let Some(words) = words else { return Json::Null };
    let line = params["line"].as_u64().and_then(|l| u32::try_from(l).ok());
    let indent = match &params["indent"] {
        Json::Bool(true) => facts.dimen("parindent"),
        v => Some(v.as_i64().unwrap_or(0)),
    };
    let Some(indent) = indent else { return Json::Null };
    let named = params["path"].as_str().map(crate::util::url::path_of);
    let path = named.as_deref().and_then(std::path::Path::to_str).unwrap_or(path);
    match lines(facts, path, line, &words, indent) {
        Some((lines, widths)) => json!({ "lines": lines, "widths": widths }),
        None => Json::Null,
    }
}

fn letters(c: u32, lig: u32) -> usize {
    crate::engine::linebreak::letters(c, lig).map_or(1, |l| l.len())
}

fn source(c: char) -> Vec<char> {
    let s = match c {
        '“' => "``",
        '”' => "''",
        '‘' => "`",
        '’' => "'",
        '–' => "--",
        '—' => "---",
        '¡' => "!`",
        '¿' => "?`",
        c => return vec![c],
    };
    s.chars().collect()
}

fn paragraph(facts: &Facts, path: &str, line: u32) -> Option<(usize, usize)> {
    let a = facts.analysis;
    let text = &a.facts.text;
    let same =
        |f| a.file_name(f) == path || std::path::Path::new(path).ends_with(a.file_name(f).trim_start_matches("./"));
    let files: Vec<_> =
        (0..a.files.len()).filter_map(|f| crate::engine::tex::FileId::try_from(f).ok()).filter(|&f| same(f)).collect();
    let i = text.site.iter().position(|s| s.line == line + 1 && files.contains(&s.file))?;
    let next = text.pars.partition_point(|&p| p as usize <= i);
    let from = next.checked_sub(1).map_or(0, |k| text.pars[k] as usize);
    let to = text.pars.get(next).map_or(text.at.len(), |&p| p as usize);
    Some((from, to))
}

fn font_of(analysis: &Analysis, state: u16) -> Option<u32> {
    analysis.font_states.get(usize::from(state)).map(|s| u32::from(s.font))
}

fn old_words(text: &Text, facts: &Facts, from: usize, to: usize) -> Vec<(String, u32, u32)> {
    let font = |i: usize| font_of(facts.analysis, text.at[i].font_state).unwrap_or(0);
    let mut out: Vec<(String, u32, u32)> = Vec::new();
    let mut open = false;
    for (i, c) in text.chars.chars().enumerate().skip(from).take(to - from) {
        match (c, open) {
            (' ', _) => {
                if let Some(last) = out.last_mut().filter(|_| open) {
                    last.2 = font(i);
                }
                open = false;
            }
            (c, true) => out.last_mut().expect("open").0.push(c),
            (c, false) => {
                out.push((c.to_string(), font(i), font(i)));
                open = true;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const PT: Scaled = 1 << 16;

    fn words(widths: &[Scaled]) -> Vec<Kp> {
        let mut out = Vec::new();
        for (i, &w) in widths.iter().enumerate() {
            if i > 0 {
                out.push(Kp::Glue { w: 4 * PT, st: 6 * PT, sto: 0, sh: 2 * PT, sho: 0 });
            }
            out.push(Kp::Box {
                w: w * PT,
                h: 0,
                d: 0,
                chr: Some((1, u32::from(b'a'))),
                lig: 0,
                line: None,
                kind: Kind::Any,
            });
        }
        out
    }

    struct NoTables;
    impl Tables for NoTables {
        fn lower(&mut self, _: u32) -> Option<i64> {
            None
        }
        fn hyphen_char(&mut self, _: u32) -> Option<i64> {
            None
        }
        fn shapes(&mut self, _: u32) -> Option<crate::engine::linebreak::Shapes> {
            None
        }
        fn patterns(&mut self) -> Option<crate::engine::hyph::HyphTables> {
            None
        }
        fn mins(&mut self) -> Option<(usize, usize)> {
            Some((2, 3))
        }
    }

    fn params(width: Scaled) -> Params {
        let fill = Glue { width: 0, stretch: Stretch { amount: 1 << 16, order: 1 }, shrink: Stretch::default() };
        Params {
            width,
            dem: [10, 10000, 10000, 5000, 50, 50],
            tolerance: 200,
            pretolerance: 200,
            fill,
            ..Params::default()
        }
    }

    #[test]
    fn total_fit_breaks_a_list() {
        let list = words(&[30, 30, 30, 30, 30, 20, 30]);
        let b = line_break(list, 0, crate::engine::linebreak::DECENT, true, &params(100 * PT), None, &mut NoTables)
            .expect("a fit without hyphenation");
        let ends: Vec<usize> = b.lines.iter().map(|l| l.at).collect();
        assert_eq!(*ends.last().unwrap(), b.items.len());
        assert!(ends.iter().all(|&e| e == b.items.len() || matches!(b.items[e], Kp::Glue { .. })));
        let last = b.lines.last().unwrap();
        assert_eq!(last.set.1, 1, "the last line stretches by fil");
        // tex.web § 108
        for l in &b.lines[..b.lines.len() - 1] {
            assert!(l.set.0 >= -1.0 && 100.0 * l.set.0.abs().powi(3) <= 200.5, "{l:?}");
        }
        assert!(b.lines.len() >= 2);
    }

    #[test]
    fn unknown_hyphenation_is_no_answer() {
        let list = words(&[150, 10]);
        let p = Params { pretolerance: 100, ..params(100 * PT) };
        assert!(line_break(list, 0, crate::engine::linebreak::DECENT, true, &p, None, &mut NoTables).is_none());
    }

    #[test]
    fn source_letters_of_shown_glyphs() {
        assert_eq!(source('“'), vec!['`', '`']);
        assert_eq!(source('—'), vec!['-', '-', '-']);
        assert_eq!(source('a'), vec!['a']);
    }
}
