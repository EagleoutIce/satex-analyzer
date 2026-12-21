//! Code actions that read the file's outline: a section one place up or down among the sections of its level (its
//! subsections with it, the blank lines between sections kept where they stand), and an `\input` file inlined (its
//! last line end, and a `%` that kept it from being a space, dropped). `\include` and `\subfile` are not offered: they set page breaks and a preamble. The playground's moves across files are
//! doc/site/refactor.ts.
use super::{Cx, put, rewrite};
use crate::engine::{builtins::LoadKind, tex::Span};
use crate::text::Pos;
use lsp_types::CodeAction;
use crate::fixed::HashSet;
use std::path::Path;

const LEVELS: [&str; 7] = ["part", "chapter", "section", "subsection", "subsubsection", "paragraph", "subparagraph"];
/// What ends every section: the appendix, the bibliography, the back matter, the index.
const STOPS: [&str; 5] = ["appendix", "backmatter", "bibliography", "printbibliography", "printindex"];

/// The level of the call written at the start of `call`: a heading's, -1 for one that ends every section
/// (also `\end{document}`, `\begin{thebibliography}`).
fn level(call: &str) -> Option<i32> {
    let rest = call.strip_prefix('\\')?;
    let name = &rest[..rest.find(|c: char| !c.is_ascii_alphabetic()).unwrap_or(rest.len())];
    let argument = || rest[name.len()..].trim_start().strip_prefix('{').map(|r| r.trim_start());
    match name {
        _ if STOPS.contains(&name) => Some(-1),
        "end" if argument()?.starts_with("document") => Some(-1),
        "begin" if argument()?.starts_with("thebibliography") => Some(-1),
        _ => LEVELS.iter().position(|l| *l == name).map(|l| l as i32),
    }
}

/// The headings and section ends the run called in this file, `(byte, level)` in order: where they stand in a line,
/// not only at its start; a commented or skipped one never ran.
fn heads(text: &str, ran: &HashSet<usize>) -> Vec<(usize, i32)> {
    let mut out: Vec<(usize, i32)> = ran.iter().filter_map(|&at| Some((at, level(text.get(at..)?)?))).collect();
    out.sort();
    out
}

/// The moves of the section whose heading is the first in the line `line`: `(title, from, to, text)`, Move up and
/// Move down where a section of its level stands before or after it.
fn moves(text: &str, line: std::ops::Range<usize>, ran: &HashSet<usize>) -> Vec<(String, usize, usize, String)> {
    let hs = heads(text, ran);
    let Some(i) = hs.iter().position(|h| line.contains(&h.0)).filter(|&i| hs[i].1 >= 0) else { return Vec::new() };
    let lvl = hs[i].1;
    let end = |i: usize| hs[i + 1..].iter().find(|h| h.1 <= lvl).map_or(text.len(), |h| h.0);
    let next = |i: usize| hs[i + 1..].iter().position(|h| h.1 <= lvl).map(|k| i + 1 + k);
    // sections `a` and `b` (adjacent) swapped, the blank lines after each kept where they were
    let swap = |a: usize, b: usize| {
        let (from, mid, to) = (hs[a].0, hs[b].0, end(b));
        let (a, b) = (&text[from..mid], &text[mid..to]);
        let ((ta, wa), (tb, wb)) = (a.split_at(a.trim_end().len()), b.split_at(b.trim_end().len()));
        (from, to, format!("{tb}{wa}{ta}{wb}"))
    };
    let name = LEVELS[lvl as usize];
    let mut out = Vec::new();
    if let Some(k) = hs[..i].iter().rposition(|h| h.1 <= lvl).filter(|&k| hs[k].1 == lvl) {
        let (from, to, now) = swap(k, i);
        out.push((format!("Move {name} up"), from, to, now));
    }
    if let Some(j) = next(i).filter(|&j| hs[j].1 == lvl) {
        let (from, to, now) = swap(i, j);
        out.push((format!("Move {name} down"), from, to, now));
    }
    out
}

/// `body` written in place of the call that reads it: its last line end dropped, with `mid` (the call's line goes on
/// after it) a `%` before that too.
pub(super) fn inlined(body: &str, mid: bool) -> &str {
    let body = body.strip_suffix('\n').unwrap_or(body);
    match body.strip_suffix('%') {
        Some(rest) if mid && !rest.ends_with('\\') => rest,
        _ => body,
    }
}

pub(super) fn actions(cx: &Cx) -> Vec<CodeAction> {
    let body = cx.doc.body();
    let Some(start) = cx.doc.offset(Pos::new(cx.pos.line, 1)) else { return Vec::new() };
    let line = start..start + cx.doc.line(cx.pos.line).len();
    let Some(file) = super::super::type_at::file_of(cx.analysis, cx.path) else { return Vec::new() };
    let ran = super::super::type_at::ran(cx.analysis, cx.doc, file);
    let mut out: Vec<CodeAction> = moves(body, line.clone(), &ran)
        .into_iter()
        .map(|(title, from, to, now)| rewrite(cx, title, vec![put(cx.doc, from, to, now)]))
        .collect();
    // an \input the run read on this line, and the file it read for it
    let offset = |s: &Span| (s.file == file).then(|| cx.doc.offset(Pos::new(s.line, s.col))).flatten();
    for l in cx.analysis.facts.loads.iter().filter(|l| l.kind == LoadKind::Input) {
        let Some(at) = l.call.as_ref().and_then(offset).or_else(|| offset(&l.span)).filter(|at| line.contains(at))
        else {
            continue;
        };
        let Some((_, close)) =
            body[at..].starts_with("\\input").then(|| crate::linter::bibdb::argument(body, at + 6)).flatten()
        else {
            continue;
        };
        let Some((file, text)) = l
            .path
            .as_deref()
            .and_then(|f| Some((Path::new(f), crate::project::overlay::read_to_string(Path::new(f)).ok()?)))
        else {
            continue;
        };
        // the call's line goes on after it with more than a comment
        let after = body.get(close + 1..line.end).unwrap_or_default().trim();
        let mid = !after.is_empty() && !after.starts_with('%');
        let name = file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        out.push(rewrite(cx, format!("Inline {name}"), vec![put(cx.doc, at, close + 1, inlined(&text, mid))]));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The calls of `t` a run would have made: every `\\` outside a comment.
    fn calls(t: &str) -> HashSet<usize> {
        let (mut out, mut at) = (HashSet::default(), 0);
        for l in t.split_inclusive('\n') {
            out.extend(l.split('%').next().unwrap_or_default().match_indices('\\').map(|(i, _)| at + i));
            at += l.len();
        }
        out
    }

    /// The moves offered at `heading`'s line.
    fn at(t: &str, heading: &str, ran: &HashSet<usize>) -> Vec<(String, usize, usize, String)> {
        let b = t.find(heading).unwrap();
        let start = t[..b].rfind('\n').map_or(0, |n| n + 1);
        moves(t, start..start + t[start..].find('\n').unwrap_or(t.len() - start), ran)
    }

    /// Intuition: Move up swaps a section with the one before it of its level, its subsection with it, and the blank
    /// line after each stays where it stood, so Move down gives the text back. Pins a subsection left behind.
    #[test]
    fn moves_swap_sections_and_keep_blank_lines() {
        let t = "\\begin{document}\n\\section{A}\nA.\n\n\\section{B}\nB.\n\\subsection{B1}\nB1.\n\n\\end{document}\n";
        let m = at(t, "\\section{B}", &calls(t));
        assert_eq!(m.iter().map(|m| m.0.as_str()).collect::<Vec<_>>(), ["Move section up"]);
        let (_, from, to, now) = &m[0];
        let up = format!("{}{now}{}", &t[..*from], &t[*to..]);
        assert_eq!(
            up,
            "\\begin{document}\n\\section{B}\nB.\n\\subsection{B1}\nB1.\n\n\\section{A}\nA.\n\n\\end{document}\n"
        );
        let down = at(&up, "\\section{B}", &calls(&up));
        let (_, from, to, now) = down.iter().find(|m| m.0 == "Move section down").unwrap();
        assert_eq!(format!("{}{now}{}", &up[..*from], &up[*to..]), t);
        // a commented heading never ran; a subsection has no sibling here
        assert!(at(t, "\\subsection", &calls(t)).is_empty());
        assert!(heads("% \\section{x}\n", &calls("% \\section{x}\n")).is_empty());
        // the run skipped section B: A has no section to change places with
        let skipped: HashSet<usize> = calls(t).into_iter().filter(|&i| i != t.find("\\section{B}").unwrap()).collect();
        assert!(at(t, "\\section{A}", &skipped).is_empty());
    }

    /// Intuition: a heading or a section end is where the run called it, anywhere in its line. The same outline is
    /// written with each boundary at a line start and after other code on its line (`\\clearpage\\section`,
    /// `\\newpage\\appendix`): Move gives the same order both ways. Pins Move up of C carrying B along (C, A, B), and
    /// a move across a mid-line `\\appendix`.
    #[test]
    fn a_heading_mid_line_is_a_boundary() {
        for lead in ["", "\\clearpage", "{}\\newpage "] {
            let t = format!(
                "\\section{{A}}\nA.\n{lead}\\section{{B}}\nB.\n\\section{{C}}\nC.\n{lead}\\appendix\n\\section{{D}}\nD.\n"
            );
            let m = at(&t, "\\section{C}", &calls(&t));
            let (_, from, to, now) = m.iter().find(|m| m.0 == "Move section up").unwrap();
            let up = format!("{}{now}{}", &t[..*from], &t[*to..]);
            let order: Vec<usize> = ["{A}", "{B}", "{C}"].iter().map(|h| up.find(h).unwrap()).collect();
            assert!(order[0] < order[2] && order[2] < order[1], "{lead:?}: {up}");
            // C may not move down across the appendix
            assert!(!m.iter().any(|m| m.0 == "Move section down"), "{lead:?}");
        }
    }

    /// Intuition: what "Move to a new file" wrote comes back as it was: the `%` it added before the file's last line
    /// end (the call went on in its line) goes with that line end. Pins an inline that left a stray `%`.
    #[test]
    fn inlined_drops_the_last_line_end() {
        assert_eq!(inlined("Text.\n", false), "Text.");
        assert_eq!(inlined("word%\n", true), "word");
        assert_eq!(inlined("50\\%\n", true), "50\\%");
        assert_eq!(inlined("a\n\nb\n", false), "a\n\nb");
    }
}
