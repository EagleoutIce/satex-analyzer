//! Code actions that read the file's outline: a section one place up or down among the sections of its level (its
//! subsections with it, the blank lines between sections kept where they stand), and an `\input` file inlined (its
//! last line end, and a `%` that kept it from being a space, dropped). `\include` and `\subfile` are not offered: they set page breaks and a preamble. The playground's moves across files are
//! doc/site/refactor.ts.
use super::{Cx, put, rewrite};
use crate::engine::{builtins::LoadKind, tex::Span};
use crate::text::Pos;
use lsp_types::CodeAction;
use regex::Regex;
use std::path::Path;
use std::sync::LazyLock;

static HEAD: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?m)^[ \t]*\\(part|chapter|section|subsection|subsubsection|paragraph|subparagraph)\*?\s*(?:\[[^\]]*\])?\s*\{").unwrap()
});
/// What ends every section: the document's end, the appendix, the bibliography, the back matter.
static STOP: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?m)^[ \t]*\\(?:end\s*\{document\}|appendix\b|backmatter\b|bibliography\s*\{|printbibliography\b|begin\s*\{thebibliography\}|printindex\b)").unwrap()
});
static CALL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\\(input)\s*\{([^{}]*)\}").unwrap());

/// `text` with each comment blanked, same length.
fn blank(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        let mut slashes = 0;
        let cut = line.char_indices().find(|&(_, c)| {
            let hit = c == '%' && slashes % 2 == 0;
            slashes = if c == '\\' { slashes + 1 } else { 0 };
            hit
        });
        match cut {
            Some((i, _)) => {
                out.push_str(&line[..i]);
                // a space per byte: a wide character blanked keeps the offsets after it
                out.extend(line[i..].bytes().map(|b| if b == b'\n' { '\n' } else { ' ' }));
            }
            None => out.push_str(line),
        }
    }
    out
}

/// The headings at line starts whose command (at the given byte) `ran`, `(line start, level)`; level -1 ends every section.
fn heads(code: &str, ran: &dyn Fn(usize) -> bool) -> Vec<(usize, i32)> {
    let here = |m: regex::Match| m.as_str().find('\\').is_some_and(|k| ran(m.start() + k)).then_some(m.start());
    let level = |cmd: &str| {
        ["part", "chapter", "section", "subsection", "subsubsection", "paragraph", "subparagraph"]
            .iter()
            .position(|l| *l == cmd)
            .map_or(-1, |l| l as i32)
    };
    let mut out: Vec<(usize, i32)> =
        HEAD.captures_iter(code).filter_map(|c| Some((here(c.get(0)?)?, level(&c[1])))).collect();
    out.extend(STOP.find_iter(code).filter_map(|m| Some((here(m)?, -1))));
    out.sort();
    out
}

/// The moves of the section whose heading starts the line at `at`: `(title, from, to, text)`, Move up and Move down
/// where a section of its level stands before or after it.
fn moves(text: &str, at: usize, ran: &dyn Fn(usize) -> bool) -> Vec<(String, usize, usize, String)> {
    let hs = heads(&blank(text), ran);
    let Some(i) = hs.iter().position(|h| h.0 == at && h.1 >= 0) else { return Vec::new() };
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
    let name = ["part", "chapter", "section", "subsection", "subsubsection", "paragraph", "subparagraph"][lvl as usize];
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
    let line = cx.doc.line(cx.pos.line);
    let Some(file) = super::super::type_at::file_of(cx.analysis, cx.path) else { return Vec::new() };
    let ran = super::super::type_at::ran(cx.analysis, cx.doc, file);
    let mut out: Vec<CodeAction> = moves(body, start, &|at| ran.contains(&at))
        .into_iter()
        .map(|(title, from, to, now)| rewrite(cx, title, vec![put(cx.doc, from, to, now)]))
        .collect();
    // an \input on this line: the file the run read for it
    let code = blank(line);
    for c in CALL.captures_iter(&code) {
        let whole = c.get(0).expect("match");
        let here = |s: &Span| s.file == file && cx.doc.offset(Pos::new(s.line, s.col)) == Some(start + whole.start());
        let read = (cx.analysis.facts.loads.iter().filter(|l| l.kind == LoadKind::Input))
            .find(|l| here(&l.span) || l.call.as_ref().is_some_and(here))
            .and_then(|l| l.path.as_deref());
        let Some((file, text)) =
            read.and_then(|f| Some((Path::new(f), crate::project::overlay::read_to_string(Path::new(f)).ok()?)))
        else {
            continue;
        };
        let mid = !code[whole.end()..].trim().is_empty();
        let name = file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        out.push(rewrite(
            cx,
            format!("Inline {name}"),
            vec![put(cx.doc, start + whole.start(), start + whole.end(), inlined(&text, mid))],
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Intuition: Move up swaps a section with the one before it of its level, its subsection with it, and the blank
    /// line after each stays where it stood, so Move down gives the text back. Pins a subsection left behind.
    #[test]
    fn moves_swap_sections_and_keep_blank_lines() {
        let t = "\\begin{document}\n\\section{A}\nA.\n\n\\section{B}\nB.\n\\subsection{B1}\nB1.\n\n\\end{document}\n";
        let b = t.find("\\section{B}").unwrap();
        let m = moves(t, b, &|_| true);
        assert_eq!(m.iter().map(|m| m.0.as_str()).collect::<Vec<_>>(), ["Move section up"]);
        let (_, from, to, now) = &m[0];
        let up = format!("{}{now}{}", &t[..*from], &t[*to..]);
        assert_eq!(
            up,
            "\\begin{document}\n\\section{B}\nB.\n\\subsection{B1}\nB1.\n\n\\section{A}\nA.\n\n\\end{document}\n"
        );
        let down = moves(&up, up.find("\\section{B}").unwrap(), &|_| true);
        let (_, from, to, now) = down.iter().find(|m| m.0 == "Move section down").unwrap();
        assert_eq!(format!("{}{now}{}", &up[..*from], &up[*to..]), t);
        // a commented heading is none; a subsection has no sibling here
        assert!(moves(t, t.find("\\subsection").unwrap(), &|_| true).is_empty());
        assert!(heads(&blank("% \\section{x}\n"), &|_| true).is_empty());
        // the run skipped section B: A has no section to change places with
        assert!(moves(t, t.find("\\section{A}").unwrap(), &|at| at != b).is_empty());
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
