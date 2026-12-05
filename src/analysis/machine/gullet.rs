//! The fast concrete path: what TeX's gullet does where nothing is unknown and nobody observes.
//!
//! A handler peeks at the tokens it needs in the list on top, checks that all of them are
//! concrete, and only then commits. Declining changes nothing: the full machine takes the same
//! token, so every hand-over is a token boundary. A fast region is exact TeX (tex.web
//! §§ 389-399): the full machine's termination heuristics do not run in it, budgets and
//! [`Machine::fast_loop`] bound it instead. `fast: false` turns it off.

use super::{Frame, Machine, Runaway, SHARED_ARGUMENT};
use crate::engine::env::NodeId;
use crate::engine::tex::{Catcode, MacroDef, ParamItem, Span, Sym, Tok, Token};
use std::rc::Rc;

impl Machine<'_> {
    /// Expands the macro `m`, called as `sym` at `span` with the call vertex `node`, if its
    /// arguments lie whole and concrete in the token list on top. `false`: nothing was read.
    pub(super) fn expand_concrete(&mut self, sym: Sym, m: &Rc<MacroDef>, span: Span, node: NodeId) -> bool {
        let text = &m.parameter_text;
        let observed =
            self.cfg.trace || self.cfg.record_arguments || self.probe.is_some() || self.out.timings.is_enabled();
        let cut =
            self.halted || self.scan_stop.is_some() || self.scan_cut || self.guard_seen.cut || self.loop_cut.is_some();
        if observed || cut || self.approximated || self.runaway != Runaway::No {
            return false;
        }
        if m.arg_spec.is_some() || text.brace_end || self.cell_base.is_some() || !self.cds.is_empty() {
            return false;
        }
        // `\@ifl@aded` and `\@expandtwoargs` are noted by name ([`Machine::note_repeated_load`]),
        // an argument between `<` and `>` is typed ([`crate::analysis::observe::between_angles`]).
        let angle = |i: &ParamItem| matches!(i, ParamItem::Lit(Tok::Chr('<', Catcode::Other)));
        if text.items.iter().any(angle) || matches!(self.name(sym), "@ifl@aded" | "@expandtwoargs") {
            return false;
        }
        self.end_used_up_lists();
        // A record that ends here ends before the arguments are read ([`Machine::take_token`]).
        if self.call_rec_ends() {
            return false;
        }
        let depth = self.open_depth(sym);
        let Some(Frame::Tokens { toks, pos, expanding, .. }) = self.input.last() else { return false };
        let (toks, from, expanding) = (toks.clone(), *pos, *expanding);
        let rest = &toks[from..];
        let Some((arguments, read)) = matched(text.items.as_slice(), rest) else { return false };
        // tex.web §§ 336, 392: an `\outer` macro and, in a call that is not `\long`, `\par`
        // end the scan. Text satex made itself stands for more than its token.
        let concrete = |t: &Token| match t.tok {
            Tok::Cs(s) => {
                let outer = matches!(self.env.peek(s.0).map(|b| &b.meaning), Some(crate::engine::tex::Meaning::Macro(d)) if d.outer);
                !self.out.interner.own(s) && !outer && (m.long || s != self.par)
            }
            Tok::Chr(c, _) => !crate::engine::tex::is_unknown_char(c),
            Tok::Param(_) => true,
        };
        if depth >= self.limits.expansion_depth || !rest[..read].iter().all(concrete) {
            return false;
        }
        let shared = arguments.iter().any(|a| a.len() >= SHARED_ARGUMENT);
        let piece = |t: &Token| match t.tok {
            Tok::Param(n) => arguments.get(n as usize - 1).map_or(1, |a| a.len()),
            _ => 1,
        };
        let params = m.replacement_text.iter().filter(|t| matches!(t.tok, Tok::Param(_))).count();
        let len: usize = m.replacement_text.iter().map(piece).sum();
        let handed = arguments.iter().map(|a| a.len()).max().unwrap_or(0);
        if shared || len > self.cfg.limits.expansion_tokens.saturating_add(handed.saturating_mul(params)) {
            return false;
        }
        // The same body with nothing read and nothing assigned, again and again: TeX would
        // go on for ever. The full machine takes it and cuts it.
        let round = (Rc::as_ptr(&m.replacement_text).cast::<u8>() as usize, self.env.assignments);
        self.fast_loop = match self.fast_loop {
            (body, at, rounds) if (body, at) == round && read == 0 => (body, at, rounds + 1),
            _ => (round.0, round.1, 0),
        };
        if self.fast_loop.2 > self.limits.site_expansions {
            return false;
        }
        let body: Rc<[Token]> = match params {
            0 => m.replacement_text.clone(),
            _ => {
                let mut body = Vec::with_capacity(len);
                for t in m.replacement_text.iter() {
                    match t.tok {
                        Tok::Param(n) if (n as usize) <= arguments.len() => {
                            body.extend_from_slice(arguments[n as usize - 1])
                        }
                        _ => body.push(*t),
                    }
                }
                body.into()
            }
        };
        // Committed: what reading the arguments token by token leaves ([`Machine::read`]).
        if let Some(Frame::Tokens { pos, .. }) = self.input.last_mut() {
            *pos += read;
        }
        self.out.steps += read as u64;
        self.read += read as u64;
        if let Some(last) = rest[..read].last() {
            (self.read_at, self.last_file, self.noexpanded) = (last.span, None, None);
            self.source = expanding.or(self.source);
        }
        (self.scan_abandoned, self.arm_assumed, self.call_in_library) = (false, false, !self.own_file(span.file));
        let called = self.out.graph.vertex(node).map(|v| v.span.file);
        if let Some(first) = arguments.first().and_then(|a| a.first())
            && called.is_some_and(|f| self.own_file(f))
        {
            self.project_call = Some((sym, first.span));
        }
        self.end_used_up_lists();
        self.bump_expanding(sym, 1);
        if self.out.graph.reader.is_none() {
            self.out.graph.set_reader(Some(node));
        }
        crate::push_shared(&mut self.within, (sym, node));
        let before = self.input.len();
        self.push_parts(vec![(body, len)], sym);
        if self.input.len() == before {
            Rc::make_mut(&mut self.within).pop();
        }
        true
    }
}

/// A call's arguments, at most nine (tex.web § 476): no allocation per call.
pub(super) type Arguments<'t> = smallvec::SmallVec<[&'t [Token]; 9]>;

/// The arguments `items` match at the start of `rest` and how many tokens they take
/// (tex.web §§ 391-399), `None` where `rest` ends first or does not match: an undelimited
/// parameter takes one token or group after spaces, a delimited one the text up to its
/// delimiter outside braces, and a group that is the whole argument loses its braces.
pub(super) fn matched<'t>(items: &[ParamItem], rest: &'t [Token]) -> Option<(Arguments<'t>, usize)> {
    let group_end = |from: usize| {
        let mut depth = 0usize;
        rest[from..].iter().position(|t| match t.tok {
            Tok::Chr(_, Catcode::Begin) => {
                depth += 1;
                false
            }
            Tok::Chr(_, Catcode::End) => {
                depth -= 1;
                depth == 0
            }
            _ => false,
        })
    };
    let (mut arguments, mut at, mut k) = (Arguments::new(), 0, 0);
    while k < items.len() {
        let ParamItem::Param(n, _) = items[k] else {
            let ParamItem::Lit(tok) = items[k] else { return None };
            if rest.get(at)?.tok != tok {
                return None;
            }
            (at, k) = (at + 1, k + 1);
            continue;
        };
        if usize::from(n) != arguments.len() + 1 {
            return None;
        }
        let delimiter = items[k + 1..].iter().take_while(|i| matches!(i, ParamItem::Lit(_))).count();
        if delimiter == 0 {
            while matches!(rest.get(at)?.tok, Tok::Chr(_, Catcode::Space)) {
                at += 1;
            }
            match rest[at].tok {
                Tok::Chr(_, Catcode::Begin) => {
                    let end = at + group_end(at)?;
                    arguments.push(&rest[at + 1..end]);
                    at = end + 1;
                }
                Tok::Chr(_, Catcode::End) => return None,
                _ => {
                    arguments.push(&rest[at..at + 1]);
                    at += 1;
                }
            }
        } else {
            let ends = |j: usize| {
                let lits = &items[k + 1..k + 1 + delimiter];
                rest.len() >= j + delimiter && lits.iter().zip(&rest[j..]).all(|(i, t)| *i == ParamItem::Lit(t.tok))
            };
            let mut j = at;
            while !ends(j) {
                j = match rest.get(j)?.tok {
                    Tok::Chr(_, Catcode::Begin) => j + group_end(j)? + 1,
                    Tok::Chr(_, Catcode::End) => return None,
                    _ => j + 1,
                };
            }
            let whole =
                j > at && matches!(rest[at].tok, Tok::Chr(_, Catcode::Begin)) && group_end(at) == Some(j - 1 - at);
            arguments.push(if whole { &rest[at + 1..j - 1] } else { &rest[at..j] });
            at = j + delimiter;
        }
        k += 1 + delimiter;
    }
    Some((arguments, at))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tokens(text: &str) -> Vec<Token> {
        let cat = |c: char| match c {
            '{' => Catcode::Begin,
            '}' => Catcode::End,
            ' ' => Catcode::Space,
            c if c.is_alphabetic() => Catcode::Letter,
            _ => Catcode::Other,
        };
        text.chars().map(|c| Token::new(Tok::Chr(c, cat(c)), Span::default())).collect()
    }

    /// `#` followed by a digit is that parameter, anything else a literal.
    fn items(text: &str) -> Vec<ParamItem> {
        let (toks, mut out, mut i) = (tokens(text), Vec::new(), 0);
        while i < toks.len() {
            match toks[i].tok {
                Tok::Chr('#', _) => {
                    let Tok::Chr(n, _) = toks[i + 1].tok else { unreachable!() };
                    out.push(ParamItem::Param(n as u8 - b'0', toks[i].tok));
                    i += 2;
                }
                tok => {
                    out.push(ParamItem::Lit(tok));
                    i += 1;
                }
            }
        }
        out
    }

    fn spell(arguments: &[&[Token]]) -> Vec<String> {
        let text = |a: &&[Token]| a.iter().map(|t| if let Tok::Chr(c, _) = t.tok { c } else { '?' }).collect();
        arguments.iter().map(text).collect()
    }

    /// Intuition: the fast path binds arguments by TeX's rules (tex.web §§ 391-399), each of
    /// which has a case here: spaces before an undelimited argument go, a group loses its
    /// braces, a delimiter inside braces is no delimiter, a delimited argument that is one
    /// group loses its braces and one that only starts with a group keeps them, and text
    /// that ends before the arguments do is left to the full machine. Pins a fast path that
    /// would bind other text than the full machine and still build a kernel.
    #[test]
    fn arguments_are_bound_as_tex_binds_them() {
        let bound = |params: &str, input: &str| {
            let input = tokens(input);
            matched(&items(params), &input).map(|(arguments, read)| (spell(&arguments), read))
        };
        let some =
            |arguments: &[&str], read: usize| Some((arguments.iter().map(|a| a.to_string()).collect::<Vec<_>>(), read));
        assert_eq!(bound("", "abc"), some(&[], 0));
        assert_eq!(bound("#1#2", "  a {bc}d"), some(&["a", "bc"], 8));
        assert_eq!(bound("#1", "{a{b}c}d"), some(&["a{b}c"], 7));
        assert_eq!(bound("#1.", "a{.}b.c"), some(&["a{.}b"], 6));
        assert_eq!(bound("#1.", "{ab}.c"), some(&["ab"], 5));
        assert_eq!(bound("#1.", "{a}b.c"), some(&["{a}b"], 5));
        assert_eq!(bound("#1.", " a.c"), some(&[" a"], 3));
        assert_eq!(bound("#1.", ".c"), some(&[""], 1));
        assert_eq!(bound("x#1,;#2", "xa,b,;{c}"), some(&["a,b", "c"], 9));
        assert_eq!(bound("x#1", "ya"), None);
        assert_eq!(bound("#1.", "ab"), None);
        assert_eq!(bound("#1", "  "), None);
        assert_eq!(bound("#1", "{ab"), None);
        assert_eq!(bound("#1", "}a"), None);
        assert_eq!(bound("#1.", "a}."), None);
    }
}
