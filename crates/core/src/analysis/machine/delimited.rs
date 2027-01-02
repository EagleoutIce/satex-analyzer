//! Reading delimited arguments and matching parameter text.

use super::*;
use crate::analysis::facts::Code;

const WALKED: u16 = u16::MAX;

impl<'a> Machine<'a> {
    /// With `last` no parameter follows, so a hot site may refuse the fork on an unknown end.
    pub(super) fn read_delimited(&mut self, delimiter: &[Tok], last: bool) -> Vec<Token> {
        let mut out: Vec<Token> = self.spare_args.0.pop().unwrap_or_else(|| Vec::with_capacity(16));
        let mut depth = 0usize;
        // Unknown text may hold `{` or `}`, so from here `depth` is a guess.
        let mut fuzzy: Option<Span> = self.scan_fuzzy.take();
        let mut unforked: Option<usize> = None;
        let fork_end = |m: &mut Self, span: Span| m.unknown_end(span, !last);
        let mut unknown_at: Option<usize> = None;
        let mut from_file = 0usize;
        // Where to return the file to if the argument turns out to have ended in unknown text.
        let mut mark: Option<SourceMark> = None;
        let ends_in_unknown = |m: &mut Self,
                               out: &mut Vec<Token>,
                               k: usize,
                               span: Span,
                               ran: &str,
                               mark: &Option<SourceMark>|
         -> Vec<Token> {
            m.give_back(out, k + 1, mark.as_ref());
            m.unread_rest(out[k], delimiter, span);
            m.scan_abandoned = true;
            m.diagnose(
                Code::ArgumentEndsInUnknown,
                span,
                format!("a delimited argument {ran} after unknown text. It is taken to end in that text"),
            );
            strip_braces(std::mem::take(out))
        };
        // Reading past a one-of token into an enclosing `\fi` is an artifact of the join, so the
        // argument ends there.
        let mut joined_at: Option<usize> = None;
        let mut nesting = CondDepth::default();
        let mut straddled: Vec<usize> = Vec::new();
        let span = self.position_span();
        let vague: Vec<Option<classes::TokenClass>> =
            match delimiter.iter().any(|d| matches!(d, Tok::Cs(s) if self.is_unknown_marker(*s))) {
                true => (delimiter.iter())
                    .map(|&d| Token::new(d, span))
                    .map(|d| d.cs().filter(|&s| self.is_unknown_marker(s)).map(|_| self.token_class(d, false)))
                    .collect(),
                false => Vec::new(),
            };
        let matches = |i: usize, t: &Token| {
            t.tok == delimiter[i]
                || vague
                    .get(i)
                    .and_then(Option::as_ref)
                    .is_some_and(|c| !matches!(t.tok, Tok::Chr(_, Catcode::Begin | Catcode::End)) && c.may_be(t.tok))
        };
        // Run to the file's end, a scan begun in library code is no run of the document.
        let mut source_at: Option<usize> = None;
        let begun_in_library = self.call_in_library;
        let behind_cut = self.after_cut();
        let gives_back = |m: &mut Self,
                          out: &mut Vec<Token>,
                          k: usize,
                          span: Span,
                          end: &str,
                          mark: &Option<SourceMark>,
                          fuzzy: Option<Span>|
         -> Vec<Token> {
            // Joined where the document goes on, such a path would carry what library code does on
            // no run into it.
            if m.assumes("assume_compiles", |a| a.assume_compiles) && m.probe.is_none() && fuzzy.is_none() {
                m.refute();
                return Vec::new();
            }
            m.give_back(out, k, mark.as_ref());
            m.runaway = Runaway::No;
            m.scan_abandoned = true;
            m.diagnose_as(
                Severity::Warning,
                Code::ArgumentEndsInUnknown,
                span,
                format!("a delimited argument begun in library code ran on through the document to {end}. The document text is given back and the argument is unknown"),
            );
            out.push(m.unknown_text(Unk::Any, span));
            strip_braces(std::mem::take(out))
        };
        let exact = !delimiter.is_empty() && vague.iter().all(Option::is_none);
        let split_codes = has_split_codes(delimiter);
        loop {
            if mark.is_none() {
                mark = self.source_mark(out.len());
            }
            if exact && unknown_at.is_none() && joined_at.is_none() && straddled.is_empty() {
                let (read, met) =
                    self.delimited_run(delimiter, &mut out, &mut depth, &mut nesting, &mut source_at, begun_in_library);
                if read > 0 {
                    from_file = 0;
                }
                if met {
                    let at = out.len() - delimiter.len();
                    let after = split_tail(&mut out, at);
                    self.delimiter_met = true;
                    return self.found_end(out, &after, unforked, fuzzy);
                }
                if read > 0 {
                    continue;
                }
            }
            let Some(t) = self.next_token() else {
                if let Some(k) = unknown_at
                    && k < out.len()
                {
                    let span = out[k].span;
                    return ends_in_unknown(self, &mut out, k, span, "ran on to the end of the file", &mark);
                }
                // Library code reads through the rest of the document only on a run TeX would stop
                // with an error.
                if let Some(k) = source_at.filter(|_| self.runaway == Runaway::FileEnded) {
                    let span = out[k].span;
                    // A probe reads to the end on purpose. Past a refused fork (`fuzzy`) the
                    // argument may have ended sooner, so no TeX path is certain.
                    if !behind_cut
                        && fuzzy.is_none()
                        && self.surely_run()
                        && !self.took_unknown_arm()
                        && self.probe.is_none()
                    {
                        break;
                    }
                    if let Some(lacked) = self.probe_demand(&out, delimiter, crate::analysis::probe::Want::Until)
                        && let Some(watch) = self.probe.as_mut().filter(|w| w.lacked.is_none())
                    {
                        watch.lacked = Some(lacked);
                        watch.lacked_astray = watch.error.is_some() || !watch.raised.is_empty();
                    }
                    // tex.web § 338. Not behind a cut, whose lists hold text no run has there.
                    if k == 0 && !behind_cut {
                        self.tex_error("File ended while scanning use of an argument begun here", span);
                    }
                    // The document's end was read as an argument and not run, so the analysis ends
                    // here.
                    if !self.input.iter().any(|f| matches!(f, Frame::File { .. })) {
                        let opener = self.scan_starts.last().map_or(span, |s| s.2);
                        self.ran_off.get_or_insert(opener);
                    }
                    return gives_back(self, &mut out, k, span, "the end of the file", &mark, fuzzy);
                }
                break;
            };
            if self.split_names_in(t, Some(delimiter)) {
                continue;
            }
            let placed = t.cs().is_some_and(|sym| self.is_unknown_marker(sym));
            if begun_in_library && source_at.is_none() && self.own_file(t.span.file) && !placed {
                source_at = Some(out.len());
            }
            // So that an approximation gobbles no file.
            if self.last_file == Some(t.span.file)
                && let Some(k) = unknown_at
                && k < out.len()
            {
                out.push(t);
                let span = out[k].span;
                return ends_in_unknown(self, &mut out, k, span, "ran on to source text", &mark);
            }
            from_file = match self.last_file == Some(t.span.file) && self.own_file(t.span.file) {
                true => from_file + 1,
                false => 0,
            };
            // tex.web § 392.
            let carries_on = t.tok == Tok::Cs(self.par)
                && depth == 0
                && (0..delimiter.len()).any(|j| {
                    delimiter[j] == t.tok
                        && out.len() >= j
                        && out[out.len() - j..].iter().zip(delimiter).all(|(o, d)| o.tok == *d)
                });
            if !carries_on && self.runaway_argument(t) {
                if let Some(k) = unknown_at
                    && k < out.len()
                {
                    self.runaway = Runaway::No;
                    return ends_in_unknown(self, &mut out, k, t.span, "ran on to a paragraph end", &mark);
                }
                return self.unknown_argument(&out, t.span);
            }
            let first = &delimiter[..1.min(delimiter.len())];
            let digits_pass = self.digits_pass(t, delimiter);
            // In a group no delimiter matches (tex.web § 392).
            let walked = depth == 0 && self.walked_rest(t);
            if walked && self.may_hold(t, first) != Some(false) {
                unknown_at = unknown_at.or(Some(out.len()));
            }
            let mut close = None;
            let short = match (depth, self.typed_shape(t)) {
                _ if walked => None,
                (0, Some(_))
                    if !digits_pass
                        && self.may_hold(t, delimiter) == Some(true)
                        && !self.hides_delimiter(&[t], delimiter) =>
                {
                    close = straddled.last().copied().filter(|&q| {
                        out.len() - q < delimiter.len() && {
                            let near = [&out[q.saturating_sub(delimiter.len() - 1)..], &[t]].concat();
                            let (whole, begun) = self.delimiter_over(&near, delimiter);
                            whole.max(begun) > 1
                        }
                    });
                    let len = self.text_len(t).map_or(usize::MAX, |n| n as usize);
                    close.is_none().then_some(len)
                }
                _ => None,
            };
            let apart = split_codes && t.tok == Tok::Cs(self.unknown) && self.last_file == Some(t.span.file);
            let unknown_text = !walked
                && short.is_none()
                && !apart
                && !digits_pass
                && (self.is_unknown_text(t, first) || (t.cs().is_some() && self.may_hold(t, first) == Some(true)))
                && (depth == 0 || self.may_hold(t, &[]) != Some(false));
            if let Some(q) = close.filter(|_| !unknown_text) {
                fuzzy = fuzzy.or(Some(t.span));
                unforked.get_or_insert(q);
            }
            // Keyed by (site, rest), so a recursion peeling its own rest passes one loop head and
            // forced convergence ends it.
            let own_rest = (unknown_text && depth == 0)
                .then_some(self.scratch.arg_site)
                .flatten()
                .filter(|&site| self.scratch.split_rests.contains_key(&(site, t.tok)));
            // tex.web § 392.
            let mut tail_free = true;
            if depth == 0
                && let Some(j) = (1..delimiter.len()).rev().find(|&j| {
                    out.len() >= j
                        && short.is_none_or(|n| delimiter.len() - j <= n)
                        && out[out.len() - j..].iter().zip(delimiter).all(|(o, d)| o.tok == *d)
                        && self.may_begin(t, &delimiter[j..])
                })
            {
                let ends = match self.digits_all_begin(t, &delimiter[j..]) {
                    true => Some(0),
                    false => fork_end(self, t.span),
                };
                match ends {
                    Some(0) => {
                        out.truncate(out.len() - j);
                        match self.digits_after(t, &delimiter[j..]) {
                            Some(Some(rest)) => self.unread_all(&rest),
                            Some(None) => {
                                self.refute();
                                return Vec::new();
                            }
                            None => self.unread_rest(t, &delimiter[j..], t.span),
                        }
                        self.scan_abandoned = true;
                        return strip_braces(out);
                    }
                    Some(_) => self.arm_assumed = true,
                    None => {
                        fuzzy = fuzzy.or(Some(t.span));
                        unforked.get_or_insert(out.len() - j);
                        tail_free = false;
                    }
                }
            }
            let before = match tail_free {
                true => Some(None),
                false => Some(out.last().copied()),
            };
            // A path per text would multiply every loop over such a text (pgfmath's long division),
            // so it is read as unknown text.
            let (mut passes, mut refused) = (false, false);
            if !unknown_text && depth == 0 && self.one_of_hides(t, delimiter, before) {
                match self.needed(!last, |m| m.scan_one_of(t, delimiter, &out, tail_free)) {
                    OneOfScan::Argument(argument) => return argument,
                    OneOfScan::Pass => passes = true,
                    OneOfScan::Again => continue,
                    OneOfScan::Refused => {
                        (passes, refused) = (true, true);
                        self.approximated = true;
                        fuzzy = fuzzy.or(Some(t.span));
                        unforked.get_or_insert(out.len());
                        unknown_at = unknown_at.or(Some(out.len()));
                    }
                    OneOfScan::Unknown => {}
                }
            }
            if !passes && (unknown_text || (depth == 0 && self.one_of_hides(t, delimiter, before))) {
                // Past `limits.rest_splits` the argument goes on without a fork, so the real
                // delimiter does not run as text.
                let ends = match depth == 0 && unknown_text {
                    true => match (own_rest, t.cs()) {
                        (Some(site), Some(_))
                            if self.scratch.split_rests[&(site, t.tok)] >= self.limits.rest_splits =>
                        {
                            unforked.get_or_insert(out.len());
                            Some(1)
                        }
                        (Some(site), Some(rest)) => {
                            *self.scratch.split_rests.get_mut(&(site, t.tok)).expect("own rest") += 1;
                            self.branch(rest, 2, site)
                        }
                        _ => fork_end(self, t.span),
                    },
                    false => None,
                };
                if ends == Some(0) && delimiter.len() == 1 && self.text_len(t) == Some(1) {
                    match self.digits_after(t, delimiter) {
                        Some(Some(_)) => {
                            self.delimiter_met = true;
                            return self.found_end(out, &[], unforked, fuzzy);
                        }
                        Some(None) => {
                            self.refute();
                            return Vec::new();
                        }
                        None => {}
                    }
                }
                if depth == 0 && (!unknown_text || ends == Some(0)) {
                    out.push(self.split_prefix(t, delimiter));
                    self.unread_rest(t, delimiter, t.span);
                    // `abandon_repeat` catches a caller that re-enters without shrinking.
                    self.scan_abandoned = true;
                    return strip_braces(out);
                }
                match ends {
                    Some(1) => self.arm_assumed = true,
                    _ => fuzzy = fuzzy.or(Some(t.span)),
                }
                if depth == 0 && unknown_text && ends.is_none() {
                    unforked.get_or_insert(out.len());
                }
                if depth == 0 && unknown_text {
                    unknown_at = unknown_at.or(Some(out.len()));
                }
            }
            // tex.web § 391.
            let closes = nesting.feed(self.cond_prim(t)).is_some();
            let unknown = joined_at.or(unknown_at).filter(|_| closes);
            if unknown.is_some() {
                self.note_conds(true);
            }
            if let Some(k) = unknown.filter(|_| !self.conds.is_empty()) {
                out.push(t);
                return ends_in_unknown(
                    self,
                    &mut out,
                    k,
                    t.span,
                    "ran on to the end of a conditional open around it",
                    &mark,
                );
            }
            if !refused
                && !passes
                && self.one_of_members(t).is_some_and(|texts| texts.iter().any(|x| x.iter().any(|y| matches(0, y))))
                && self.needed(!last, |m| m.split_one_of(t))
            {
                continue;
            }
            if depth == 0 && joined_at.is_none() && self.one_of_members(t).is_some() {
                joined_at = Some(out.len());
            }
            match t.tok {
                Tok::Chr(_, Catcode::Begin) => depth += 1,
                // tex.web § 395. Reading on would swallow the file.
                Tok::Chr(_, Catcode::End) if depth == 0 => {
                    // The argument ended in the unknown text, so what was read after it goes back.
                    if let Some(k) = unknown_at {
                        out.push(t);
                        return ends_in_unknown(self, &mut out, k, t.span, "ran into the end of a group", &mark);
                    }
                    // Unknown text may have opened the group, so reporting an error would invent
                    // one.
                    if fuzzy.is_none() {
                        // Unread first, since [`Machine::after_cut`] counts its frame.
                        self.unread(t);
                        if self.after_cut() {
                            return self.cut_right_brace(t.span, out);
                        }
                        self.extra_right_brace(t);
                        continue;
                    }
                    self.unread(t);
                    self.diagnose(
                        Code::ArgumentEndsInUnknown,
                        t.span,
                        "a delimited argument ran into the end of a group after unknown text. \
                         Where it really ends is unknown"
                            .into(),
                    );
                    return self.unknown_argument(&out, t.span);
                }
                Tok::Chr(_, Catcode::End) => depth -= 1,
                _ => {}
            }
            if short.is_some() || passes {
                straddled.push(out.len());
            }
            out.push(t);
            if depth == 0 {
                let found: Vec<(usize, (usize, usize))> = (straddled.iter().rev())
                    .flat_map(|&p| self.straddles(&out, p, delimiter).into_iter().map(move |c| (p, c)))
                    .collect();
                if let Some((p, (j, rest, others))) = found.into_iter().find_map(|(p, (j, m))| {
                    let need = &delimiter[j..j + m];
                    self.tail_split(out[p], need, j > 0).map(|(rest, others)| (p, (j, rest, others)))
                }) {
                    let ends = match others {
                        None => Some(0),
                        Some(_) => fork_end(self, t.span),
                    };
                    match ends {
                        Some(0) => {
                            let after = split_tail(&mut out, p - j);
                            out.extend(rest);
                            self.delimiter_met = true;
                            return self.found_end(out, &after, unforked, fuzzy);
                        }
                        Some(_) => {
                            self.arm_assumed = true;
                            out[p] = others.expect("forked on it");
                        }
                        None => {
                            fuzzy = fuzzy.or(Some(t.span));
                            unforked.get_or_insert(p - j);
                        }
                    }
                }
            }
            if depth == 0 && out.len() >= delimiter.len() {
                let at = out.len() - delimiter.len();
                // tex.web § 392.
                let vaguely = out[at..].iter().zip(delimiter).any(|(t, d)| t.tok != *d);
                let fits = out[at..].iter().enumerate().all(|(i, t)| matches(i, t));
                let mut open = out[at..].iter().zip(delimiter).filter(|(t, d)| t.tok != **d);
                let digit = match (fits, open.next(), open.next()) {
                    (true, Some((t, d)), None) => self.digit_delimiter(*d, *t),
                    _ => None,
                };
                let narrow = |m: &mut Self, to: Option<crate::engine::value::Num>| match (digit, to) {
                    (Some((sym, ..)), Some(num)) => m.refine_value(
                        sym,
                        crate::engine::value::Value::from_num(crate::engine::value::Quantity::Int, num),
                    ),
                    _ => true,
                };
                let here = fits
                    && !matches!(digit, Some((_, None, _)))
                    && (!vaguely
                        || matches!(digit, Some((_, _, None)))
                        || match fork_end(self, out[at].span) {
                            Some(0) => {
                                if !narrow(self, digit.and_then(|d| d.1)) {
                                    self.refute();
                                    return Vec::new();
                                }
                                true
                            }
                            Some(_) => {
                                self.arm_assumed = true;
                                if !narrow(self, digit.and_then(|d| d.2)) {
                                    self.refute();
                                    return Vec::new();
                                }
                                false
                            }
                            None => {
                                fuzzy = fuzzy.or(Some(out[at].span));
                                unforked.get_or_insert(at);
                                false
                            }
                        });
                if here {
                    if from_file >= delimiter.len() && out[at].cs().is_some() {
                        self.carried.absorbed = Some(out[at].span);
                    }
                    let after = split_tail(&mut out, at);
                    self.delimiter_met = true;
                    return self.found_end(out, &after, unforked, fuzzy);
                }
            }
        }
        self.probe_wants(&out, delimiter, crate::analysis::probe::Want::Until);
        if self.runaway == Runaway::No {
            self.list_ended();
            self.unread_all(&out);
        }
        Vec::new()
    }

    fn delimited_run(
        &mut self,
        delimiter: &[Tok],
        out: &mut Vec<Token>,
        depth: &mut usize,
        nesting: &mut CondDepth,
        source_at: &mut Option<usize>,
        library: bool,
    ) -> (usize, bool) {
        let Some((toks, at)) = self.list_run() else { return (0, false) };
        let room = self.run_room();
        let par = (!self.long_argument || self.runaway == Runaway::Outer).then_some(self.par);
        let mut read = 0;
        for &t in toks[at..].iter().take(room) {
            let plain = match t.tok {
                Tok::Chr(c, Catcode::End) => *depth > 0 && !crate::engine::tex::is_unknown_char(c),
                Tok::Chr(c, _) => !crate::engine::tex::is_unknown_char(c),
                Tok::Cs(s) => {
                    !self.out.interner.own(s) && !self.is_unknown_marker(s) && s != self.unknown_more && Some(s) != par
                }
                Tok::Param(_) => false,
            };
            if !plain || !self.plain_read(t) {
                break;
            }
            read += 1;
            if library && source_at.is_none() && self.own_file(t.span.file) {
                *source_at = Some(out.len());
            }
            nesting.feed(self.cond_prim(t));
            match t.tok {
                Tok::Chr(_, Catcode::Begin) => *depth += 1,
                Tok::Chr(_, Catcode::End) => *depth -= 1,
                _ => {}
            }
            out.push(t);
            let n = delimiter.len();
            if *depth == 0 && out.len() >= n && out[out.len() - n..].iter().map(|t| t.tok).eq(delimiter.iter().copied())
            {
                self.take_reads(&toks[at..at + read]);
                return (read, true);
            }
        }
        self.take_reads(&toks[at..at + read]);
        (read, false)
    }

    fn walked_rest(&mut self, t: Token) -> bool {
        let limit = self.limits.rest_splits;
        let key = self.scratch.arg_site.map(|site| (site, t.tok));
        key.and_then(|k| self.scratch.split_rests.get_mut(&k))
            .is_some_and(|n| *n == WALKED && std::mem::replace(n, limit) == WALKED)
    }

    /// Without one more call, the code past the rest (`\fi:`, the closing call) would run on its
    /// own.
    pub(super) fn ends_walk(&mut self, sym: Sym) -> bool {
        let limit = self.limits.rest_splits;
        let Some(site) = (self.env.meaning(sym).as_macro()).and_then(|m| m.replacement_text.first().map(|t| t.span))
        else {
            return false;
        };
        let next = self.input.iter().rev().find_map(|f| match f {
            Frame::Tokens { toks, pos, .. } => toks.get(*pos).copied(),
            Frame::Returned(back) => back.last().copied(),
            _ => None,
        });
        next.and_then(|t| self.scratch.split_rests.get_mut(&(site, t.tok)))
            .is_some_and(|n| *n < limit && std::mem::replace(n, WALKED) < limit)
    }

    pub(super) fn digit_delimiter(
        &self,
        d: Tok,
        t: Token,
    ) -> Option<(Sym, Option<crate::engine::value::Num>, Option<crate::engine::value::Num>)> {
        use crate::engine::value::Num;
        let (Tok::Cs(sym), Tok::Chr(c, Catcode::Other)) = (d, t.tok) else { return None };
        let (num, v) =
            (self.typed_digits_of(sym).filter(|_| self.typed_slice(sym).is_none())?, i64::from(c.to_digit(10)?));
        let miss = match v {
            _ if v == num.lo => Num::without_zero(num.lo + 1, num.hi, num.nz),
            _ if v == num.hi => Num::without_zero(num.lo, num.hi - 1, num.nz),
            0 => Num::without_zero(num.lo, num.hi, true),
            _ => Some(num),
        };
        Some((sym, num.meet(&Num::exact(v)), miss))
    }

    pub(super) fn found_end(
        &mut self,
        out: Vec<Token>,
        after: &[Token],
        unforked: Option<usize>,
        fuzzy: Option<Span>,
    ) -> Vec<Token> {
        let span = fuzzy.unwrap_or_else(|| self.position_span());
        let out = self.unforked_end(out, unforked, after, span);
        match fuzzy {
            Some(span) => self.unknown_argument(&out, span),
            None => strip_braces(out),
        }
    }

    /// tex.web § 392.
    pub(super) fn straddles(&self, out: &[Token], p: usize, delimiter: &[Tok]) -> Vec<(usize, usize)> {
        let Some(after) = out.len().checked_sub(p + 1).filter(|&n| n > 0 && n < delimiter.len()) else {
            return Vec::new();
        };
        let len = self.text_len(out[p]).map(|n| n as usize);
        let class = self.token_class(out[p], false);
        if out[p + 1..].iter().zip(&delimiter[delimiter.len() - after..]).any(|(o, d)| o.tok != *d) {
            return Vec::new();
        }
        let inside = delimiter.len() - after;
        (0..=inside.min(p))
            .filter_map(|j| {
                let m = inside - j;
                let fits = len.is_none_or(|n| m <= n) && (m > 0 || j > 0);
                let before = out[p - j..p].iter().zip(delimiter).all(|(o, d)| o.tok == *d);
                let held = delimiter[j..inside].iter().all(|d| class.may_be(*d));
                let empty = m > 0 || class.empty;
                (fits && before && held && empty).then_some((j, m))
            })
            .collect()
    }

    pub(super) fn hole(&self, t: Token) -> Option<(classes::TokenClass, Option<usize>, bool)> {
        let any = || (classes::TokenClass::any(), None, false);
        let (class, len, one) = match t.tok {
            Tok::Chr(..) if self.may_hold(t, &[]).is_some() => {
                (classes::TokenClass::of_text(TextClass::of(t.tok), true, Vec::new()), Some(1), true)
            }
            Tok::Cs(_) if let Some((_, one, _)) = self.typed_shape(t) => {
                (self.token_class(t, false), self.text_len(t).map(|n| n as usize), one)
            }
            Tok::Cs(_) if self.one_of_members(t).is_some() => {
                let class = self.token_class(t, false);
                let one = !class.empty;
                (class, None, one)
            }
            Tok::Cs(sym) if self.is_unknown_marker(sym) => any(),
            _ => return None,
        };
        // Typed and one-of texts hold only balanced braces, but one unknown character may be a lone
        // brace.
        let lone = matches!(t.tok, Tok::Chr(..)) && class.may_brace();
        Some(if lone { any() } else { (class, len, one) })
    }

    pub(super) fn hides_delimiter(&self, text: &[Token], delimiter: &[Tok]) -> bool {
        self.delimiter_over(text, delimiter).0 > 0
    }

    fn delimiter_over(&self, text: &[Token], delimiter: &[Tok]) -> (u8, u8) {
        let mut over = Over { open: Vec::new(), whole: 0 };
        self.lie_over(text, delimiter, &mut over, false);
        (over.whole, over.open.iter().map(|o| o.1).max().unwrap_or(0))
    }

    fn lie_over(&self, text: &[Token], delimiter: &[Tok], over: &mut Over, inside: bool) {
        let n = delimiter.len();
        let mut depth = 0usize;
        let more = |u: u8, met: bool| if met { u } else { u.saturating_add(1) };
        for &x in text {
            let nested = match depth {
                0 => self.one_of_nested(x),
                _ => explore::Nested::No,
            };
            if let explore::Nested::Open(inner) = nested {
                let before = std::mem::take(&mut over.open);
                let mut next = Vec::new();
                for member in &inner.texts {
                    let open = before.iter().map(|&(j, u, met)| (j, u, inside && met)).collect();
                    let mut one = Over { open, whole: over.whole };
                    self.lie_over(member, delimiter, &mut one, true);
                    over.whole = one.whole;
                    next.extend(one.open.into_iter().map(|(j, u, met)| (j, u, inside && met)));
                }
                over.set(next);
                continue;
            }
            let mut next: Vec<(usize, u8, bool)> = Vec::new();
            let starts = over.open.iter().copied().chain([(0, 0, false)]);
            match self.hole(x) {
                None => {
                    match x.tok {
                        Tok::Chr(_, Catcode::Begin) => depth += 1,
                        Tok::Chr(_, Catcode::End) => depth = depth.saturating_sub(1),
                        _ => {}
                    }
                    for (j, u, met) in starts.filter(|&(j, ..)| depth == 0 && x.tok == delimiter[j]) {
                        let u = if inside { more(u, met) } else { u };
                        match j + 1 == n {
                            true => over.whole = over.whole.max(u),
                            false => next.push((j + 1, u, inside)),
                        }
                    }
                }
                Some(_) if depth > 0 => {}
                Some((class, len, one)) => {
                    let passes = self.digits_pass(x, delimiter);
                    for (j, u, met) in starts.filter(|&(j, ..)| !passes || j > 0) {
                        let u = more(u, met);
                        for q in 0..=n - j {
                            if q > 0 && !class.may_be(delimiter[j + q - 1]) || len.is_some_and(|l| q > l) {
                                break;
                            }
                            match (j, j + q == n) {
                                (_, true) if q > 0 => over.whole = over.whole.max(u),
                                (0, false) if q > 0 => next.push((q, u, inside)),
                                (1.., false) if q > 0 || !one => next.push((j + q, u, inside)),
                                _ => {}
                            }
                        }
                    }
                }
            }
            over.set(next);
        }
    }

    /// `None` in the second part: every text may end in `need`.
    pub(super) fn tail_split(&mut self, t: Token, need: &[Tok], exact: bool) -> Option<(Vec<Token>, Option<Token>)> {
        let k = need.len();
        let Some(texts) = self.one_of_members(t) else {
            let (class, _, cs) = self.typed_shape(t)?;
            let len = self.text_len(t);
            let rest = match len.map(|n| n.saturating_sub(k as u32)) {
                _ if exact => Vec::new(),
                Some(0) => Vec::new(),
                rest => vec![self.unknown_text(Unk::Class(class, false, rest, &cs), t.span)],
            };
            return Some((rest, Some(t)));
        };
        let (mut rests, mut others) = (Vec::<Rc<[Token]>>::new(), Vec::<Rc<[Token]>>::new());
        for text in texts {
            let known = text.iter().all(|x| self.hole(*x).is_none());
            let tail = text.len().checked_sub(k).filter(|&at| !exact || at == 0);
            match tail {
                Some(at) if same_toks(&text[at..], need) && text[at..].iter().all(|x| self.hole(*x).is_none()) => {
                    rests.push(Rc::from(&text[..at]));
                }
                _ if known => others.push(text),
                _ => {
                    let mut joined = classes::TokenClass::default();
                    text.iter().for_each(|x| joined.join(self.token_class(*x, false)));
                    if need.iter().all(|d| joined.may_be(*d)) {
                        let rest = match self.cover(&[&text]) {
                            _ if exact => Vec::new(),
                            Some((class, _, _, cs)) => {
                                vec![self.unknown_text(Unk::Class(class, false, None, &cs), t.span)]
                            }
                            None => vec![self.unknown_text(Unk::Any, t.span)],
                        };
                        rests.push(Rc::from(rest));
                    }
                    others.push(text);
                }
            }
        }
        let first = rests.first()?.clone();
        let rest = match rests.iter().all(|r| r.iter().map(|x| x.tok).eq(first.iter().map(|x| x.tok))) {
            true => first.to_vec(),
            false => vec![self.one_of(rests, t.span)],
        };
        let others = match &others[..] {
            [] => None,
            [one] if one.len() == 1 => Some(one[0]),
            _ => Some(self.one_of(others, t.span)),
        };
        Some((rest, others))
    }

    /// tex.web § 476.
    pub(super) fn read_before_group(&mut self) -> Vec<Token> {
        let mut out: Vec<Token> = Vec::new();
        let mut unforked = None;
        while let Some(t) = self.next_token() {
            if self.runaway_argument(t) {
                return self.unknown_argument(&out, t.span);
            }
            let unknown_text = self.is_unknown_text(t, &[Tok::Chr('{', Catcode::Begin)]);
            if unknown_text {
                let ends = self.unknown_ends_argument(t);
                if ends != Some(true) {
                    if ends.is_none() {
                        unforked.get_or_insert(out.len());
                    }
                    out.push(t);
                    continue;
                }
            }
            if !unknown_text && self.one_of_hides(t, &[Tok::Chr('{', Catcode::Begin)], None) {
                match self.scan_one_of(t, &[Tok::Chr('{', Catcode::Begin)], &out, false) {
                    OneOfScan::Argument(argument) => return argument,
                    OneOfScan::Again => continue,
                    OneOfScan::Refused => {
                        self.approximated = true;
                        unforked.get_or_insert(out.len());
                        out.push(t);
                        continue;
                    }
                    OneOfScan::Pass | OneOfScan::Unknown => {}
                }
            }
            if unknown_text || self.one_of_hides(t, &[Tok::Chr('{', Catcode::Begin)], None) {
                out.push(t);
                self.unread_rest(t, &[Tok::Chr('{', Catcode::Begin)], t.span);
                self.scan_abandoned = true;
                return strip_braces(out);
            }
            match t.tok {
                Tok::Chr(_, Catcode::Begin) => {
                    // tex.web § 394.
                    self.count_brace(&t, -1);
                    // An empty argument leaves no trace in what a probe reads.
                    if out.is_empty() {
                        self.probe_wants(&[t], &[t.tok], crate::analysis::probe::Want::Until);
                    }
                    return strip_braces(self.unforked_end(out, unforked, &[], t.span));
                }
                Tok::Chr(_, Catcode::End) => {
                    self.unread(t);
                    self.extra_right_brace(t);
                    continue;
                }
                _ => out.push(t),
            }
        }
        let open = [Tok::Chr('{', Catcode::Begin)];
        self.probe_wants(&out, &open, crate::analysis::probe::Want::Until);
        if self.runaway == Runaway::No {
            self.unread_all(&out);
        }
        Vec::new()
    }

    /// Refutes texts that cannot match only in library code.
    pub(super) fn empty_arm_refuted(&mut self, expected: Tok) -> bool {
        if !self.reading.is_some_and(|at| !self.own_file(at.file)) {
            return false;
        }
        let Some(next) = self.next_token() else { return false };
        self.unread(next);
        next.tok != expected
            && !self.is_unknown_text(next, &[expected])
            && self.one_of_members(next).is_none()
            && self.typed_shape(next).is_none()
            && !next.is_cat(Catcode::Space)
    }

    pub(super) fn after_literal(
        &mut self,
        text: &[Token],
        expected: Tok,
        depth: u8,
    ) -> Option<(Vec<Rc<[Token]>>, bool)> {
        let Some(&f) = text.first() else { return Some((Vec::new(), true)) };
        if f.tok == expected {
            return Some((vec![Rc::from(&text[1..])], false));
        }
        if depth > 3 {
            return None;
        }
        if let Some(members) = self.one_of_members(f) {
            if !self.walk(members.len()) {
                return None;
            }
            let (mut rests, mut empty) = (Vec::new(), false);
            for m in members.iter() {
                let joined: Vec<Token> = m.iter().chain(&text[1..]).copied().collect();
                let (r, e) = self.after_literal(&joined, expected, depth + 1)?;
                rests.extend(r);
                empty |= e;
            }
            return Some((rests, empty));
        }
        if let Some((class, one, cs)) = self.typed_shape(f) {
            let mut rests = Vec::new();
            if self.is_unknown_text(f, &[expected]) {
                let len = self.text_len(f).map(|n| n.saturating_sub(1));
                let mut rest = Vec::new();
                if len != Some(0) {
                    rest.push(self.unknown_text(Unk::Class(class, false, len, &cs), f.span));
                }
                rest.extend_from_slice(&text[1..]);
                rests.push(Rc::from(rest));
            }
            if one {
                return Some((rests, false));
            }
            let (r, e) = self.after_literal(&text[1..], expected, depth + 1)?;
            rests.extend(r);
            return Some((rests, e));
        }
        Some((Vec::new(), false))
    }

    pub(super) fn literal_rests(&mut self, t: Token, expected: Tok) -> Option<Vec<Token>> {
        self.one_of_members(t)?;
        if !self.reading.is_some_and(|at| !self.own_file(at.file)) {
            return None;
        }
        let (mut fits, empty) = self.after_literal(&[t], expected, 0)?;
        if empty && !self.empty_arm_refuted(expected) {
            return None;
        }
        if fits.is_empty() {
            return None;
        }
        fits.dedup_by(|a, b| a.iter().map(|t| t.tok).eq(b.iter().map(|t| t.tok)));
        let first = fits[0].clone();
        Some(match fits.iter().all(|p| p.iter().map(|t| t.tok).eq(first.iter().map(|t| t.tok))) {
            true => first.to_vec(),
            false => vec![self.one_of(fits, t.span)],
        })
    }

    pub(super) fn match_parameter_text(&mut self, text: &ParameterText) -> Vec<Vec<Token>> {
        let mut args: Vec<Vec<Token>> = vec![Vec::new(); text.arity as usize];
        let mut i = 0;
        let levels = std::mem::take(&mut self.scratch.family_call).then(|| self.live_levels());
        // Unknown text stands for any number of tokens, so where later parameters begin is unknown
        // (tex.web § 392).
        let mut fuzzy: Option<Span> = None;
        let mut hole: Option<Token> = None;
        while i < text.items.len() {
            self.moving = self.moving.map(|_| match &text.items[i] {
                ParamItem::Lit(t) => cat_bits([t]),
                ParamItem::Param(..) => cat_bits(lits_from(&text.items, i + 1)),
            });
            match &text.items[i] {
                ParamItem::Lit(expected) => {
                    let mut t = self.next_token();
                    if let Some(d) = t.filter(|d| d.tok != *expected)
                        && let Some(num) = d.cs().and_then(|sym| self.typed_digits_of(sym))
                    {
                        if num.lo >= 0 || *expected != Tok::Chr('-', Catcode::Other) {
                            self.unread(d);
                            t = self.read_undelimited().first().copied();
                        } else if self.part_sign(d, num) {
                            t = self.next_token();
                        } else {
                            self.end_refused(
                                d.span,
                                "path limit reached: a `-` is required here, so the number is taken to be negative",
                            );
                            let rest = self.digits_in(crate::engine::scan::magnitude(num), d.span);
                            self.unread_all(&rest);
                            i += 1;
                            continue;
                        }
                    }
                    if let Some(t) = t
                        && !self.is_unknown_text(t, &[*expected])
                        && self.one_of_hides(t, &[*expected], None)
                    {
                        match self.needed(true, |m| m.scan_one_of(t, &[*expected], &[], false)) {
                            OneOfScan::Argument(argument) if argument.is_empty() => {
                                i += 1;
                                continue;
                            }
                            // tex.web § 398.
                            OneOfScan::Argument(before) => {
                                self.unread_all(&before);
                                self.probe_wants(&before, &[*expected], crate::analysis::probe::Want::Literal);
                                return args;
                            }
                            OneOfScan::Again => continue,
                            OneOfScan::Unknown | OneOfScan::Pass | OneOfScan::Refused => {}
                        }
                    }
                    if let Some(t) = t
                        && self.is_unknown_text(t, &[*expected])
                    {
                        let refuted = self.empty_arm_refuted(*expected);
                        match if refuted { Some(true) } else { self.needed(true, |m| m.unknown_ends_argument(t)) } {
                            Some(true) => {}
                            Some(false) => continue,
                            None => {
                                self.end_refused(
                                    t.span,
                                    "path limit reached: required text that may begin inside unknown text or after it is taken to begin inside, and what follows is read as unknown text",
                                );
                                fuzzy.get_or_insert(t.span);
                            }
                        }
                    }
                    if let Some(t) = t
                        && let Some(rest) = self.literal_rests(t, *expected)
                    {
                        self.unread_all(&rest);
                        i += 1;
                        continue;
                    }
                    if let Some(t) = t
                        && (self.is_unknown_text(t, &[*expected]) || self.one_of_hides(t, &[*expected], None))
                    {
                        i += lits_from(&text.items, i).count();
                        self.unread_rest(t, &[*expected], t.span);
                        continue;
                    }
                    let after = t.filter(|t| t.tok != *expected).and_then(|t| self.digits_after(t, &[*expected]));
                    if let Some(Some(rest)) = &after {
                        self.unread_all(rest);
                        i += 1;
                        continue;
                    }
                    if let Some(t) = t.filter(|_| after.is_none())
                        && t.tok != *expected
                        && let Some((class, ..)) = self.typed_shape(t)
                        && (class == TextClass::WIDE || self.token_class(t, false).may_be(*expected))
                    {
                        self.unread(t);
                        i += 1;
                        continue;
                    }
                    // tex.web § 392.
                    if let Some(t) = t
                        && t.tok != *expected
                        && let Some((class, false, cs)) = self.typed_shape(t)
                    {
                        let only_empty = class == TextClass::EMPTY && cs.is_empty();
                        if only_empty || self.branch_needed(self.unknown, 2, t.span) != Some(1) {
                            continue;
                        }
                        self.arm_assumed = true;
                    }
                    if let Some(t) = t
                        && t.tok != *expected
                        && fuzzy.is_some()
                    {
                        self.unread(t);
                        i += lits_from(&text.items, i).count();
                        self.scan_abandoned = true;
                        continue;
                    }
                    if let Some(t) = t
                        && t.tok != *expected
                    {
                        let wanted: Vec<Tok> = lits_from(&text.items, i).copied().collect();
                        self.probe_wants(&[t], &wanted, crate::analysis::probe::Want::Literal);
                        self.runaway = Runaway::Mismatch;
                        return args;
                    }
                    i += 1;
                }
                ParamItem::Param(n, _) => {
                    let delimiter: smallvec::SmallVec<[Tok; 8]> = lits_from(&text.items, i + 1).copied().collect();
                    let j = i + 1 + delimiter.len();
                    let last = j == text.items.len();
                    let arg = if !delimiter.is_empty() {
                        self.scan_fuzzy = fuzzy;
                        self.delimiter_met = false;
                        let arg = self.read_delimited(&delimiter, last);
                        // Text holding no token of the delimiter ends before the one met, so later
                        // parameters stand where they are read (tex.web § 392).
                        if self.delimiter_met
                            && let Some(h) = hole
                            && !delimiter.iter().any(|d| self.token_class(h, false).may_be(*d))
                        {
                            (fuzzy, hole) = (None, None);
                        }
                        arg
                    } else if last && text.brace_end {
                        self.read_before_group()
                    } else if let Some(at) =
                        fuzzy.or_else(|| levels.filter(|&n| self.live_levels() < n).map(|_| self.position_span()))
                    {
                        fuzzy = Some(at);
                        self.scan_abandoned = true;
                        vec![match hole {
                            Some(h) => self.unknown_text(Unk::Of(&[&[h]]), at),
                            None => self.unknown_text(Unk::Any, at),
                        }]
                    } else {
                        // A name built around a gap may stand for an expansion not made
                        // (`\expandafter` over it).
                        let bare = |m: &Self, t: Option<Token>| {
                            t.and_then(|t| t.cs()).is_some_and(|sym| {
                                sym == m.unknown
                                    || m.is_unknown_name(sym) && (m.unknown_text_name(sym) || !m.one_unexpandable(sym))
                            })
                        };
                        self.skip_spaces();
                        let next = self.peek();
                        let before = bare(self, next);
                        self.scratch.rejoined.1 = self.scratch.rejoined.0 >> n & 1 == 1;
                        let arg = self.read_undelimited();
                        self.scratch.rejoined.1 = false;
                        if let [t] = arg[..]
                            && before
                            && bare(self, Some(t))
                        {
                            fuzzy = Some(t.span);
                            hole = Some(t);
                        }
                        arg
                    };
                    if let Some(slot) = args.get_mut(*n as usize - 1) {
                        *slot = arg;
                    }
                    i = j;
                }
            }
        }
        // tex.web §§ 392, 476.
        if text.brace_end
            && !matches!(text.items.last(), Some(ParamItem::Param(..)))
            && let Some(t) = self.next_token()
        {
            if t.is_cat(Catcode::Begin) {
                // tex.web § 394.
                self.count_brace(&t, -1);
                return args;
            }
            self.probe_wants(&[t], &[], crate::analysis::probe::Want::Group);
            match t.cs().is_some_and(|s| self.is_unknown_marker(s)) {
                true => self.unread(t),
                false => self.runaway = Runaway::Mismatch,
            }
        }
        args
    }

    pub(crate) fn probe_scans(&mut self, token: Token, what: &str) {
        let boxed = std::mem::take(&mut self.scratch.box_number);
        if let Some(ty) = crate::analysis::roles::Ty::scanned(what) {
            let ty = if boxed { crate::analysis::roles::Ty::Box } else { ty };
            crate::analysis::observe::arg_type(self, token.span, ty);
        }
        if self.of_probe(&token)
            && let Some(watch) = &mut self.probe
        {
            let entry = (token.span.col.saturating_sub(1) as usize, what.to_string());
            if !watch.scanned.contains(&entry) {
                watch.scanned.push(entry);
            }
        }
    }

    pub(super) fn probe_wants(&mut self, found: &[Token], wanted: &[Tok], want: crate::analysis::probe::Want) {
        if self.probe.as_ref().is_none_or(|watch| watch.demand.is_some()) {
            return;
        }
        let demand = self.probe_demand(found, wanted, want);
        if let Some(watch) = &mut self.probe {
            watch.demand = demand;
        }
    }

    fn probe_demand(
        &self,
        found: &[Token],
        wanted: &[Tok],
        want: crate::analysis::probe::Want,
    ) -> Option<crate::analysis::probe::Demand> {
        let at = found.iter().find(|t| self.of_probe(t))?.span.col.saturating_sub(1) as usize;
        let toks: Vec<Token> = wanted.iter().map(|t| Token::new(*t, Span::default())).collect();
        let text = crate::engine::tex::detokenize(&toks, &self.out.interner);
        Some(crate::analysis::probe::Demand { at, text, want })
    }

    pub fn read_optional(&mut self, open: char, close: char) -> Option<Vec<Token>> {
        self.skip_spaces();
        let t = self.next_token()?;
        self.note_shape(t.span, &format!("{open}{close}"));
        if !t.is_char(open) {
            self.unread(t);
            return None;
        }
        let mut out = Vec::new();
        let mut depth = 0usize;
        while let Some(t) = self.next_token() {
            match t.tok {
                Tok::Chr(_, Catcode::Begin) => depth += 1,
                Tok::Chr(_, Catcode::End) => depth = depth.saturating_sub(1),
                Tok::Chr(c, _) if c == close && depth == 0 => return Some(out),
                _ => {}
            }
            out.push(t);
        }
        self.unread_all(&out);
        None
    }

    pub fn read_star(&mut self) -> bool {
        self.skip_spaces();
        match self.next_token() {
            Some(t) if t.is_char('*') => {
                self.note_shape(t.span, "*");
                true
            }
            Some(t) => {
                self.note_shape(t.span, "*");
                self.unread(t);
                false
            }
            None => false,
        }
    }

    /// usrguide, "Boolean arguments". The first `-` of `-NoValue-` is a letter.
    pub(super) fn read_signature(&mut self, spec: &ArgSpec) -> Vec<Vec<Token>> {
        use crate::engine::tex::ArgType;
        let boolean = |m: &mut Self, seen: bool| {
            let sym = m.intern(if seen { "BooleanTrue" } else { "BooleanFalse" });
            vec![Token::new(Tok::Cs(sym), Span::default())]
        };
        let left_out = |m: &mut Self, optional: &crate::engine::tex::Optional| match &optional.left_out {
            crate::engine::tex::LeftOut::Default(text) => m.tokenize(text),
            _ => "-NoValue-"
                .chars()
                .enumerate()
                .map(|(i, c)| {
                    let cat = if i == 0 || c != '-' { Catcode::Letter } else { Catcode::Other };
                    Token::new(Tok::Chr(c, cat), Span::default())
                })
                .collect(),
        };
        let mut out = Vec::with_capacity(spec.items.len());
        for item in &spec.items {
            let arg = match item {
                ArgType::Mandatory => self.read_undelimited(),
                ArgType::Until(_) | ArgType::Literal(_) | ArgType::Keyword { .. } | ArgType::Quantity(_) => Vec::new(),
                ArgType::Star => {
                    let seen = self.read_star();
                    boolean(self, seen)
                }
                ArgType::TokenFlag(c) => {
                    self.skip_spaces();
                    let seen = self.next_token().is_some_and(|t| {
                        t.is_char(*c) || {
                            self.unread(t);
                            false
                        }
                    });
                    boolean(self, seen)
                }
                ArgType::Optional(optional) => match self.read_optional('[', ']') {
                    Some(given) => given,
                    None => left_out(self, optional),
                },
                ArgType::Delimited { open, close, optional, .. } => match self.read_optional(*open, *close) {
                    Some(given) => given,
                    None => left_out(self, optional),
                },
                ArgType::Embellishment(_) => Vec::new(),
            };
            out.push(arg);
        }
        out
    }
}

fn lits_from(items: &[ParamItem], from: usize) -> impl Iterator<Item = &Tok> {
    items.iter().skip(from).map_while(|i| if let ParamItem::Lit(t) = i { Some(t) } else { None })
}

pub(super) fn cat_bits<'t>(toks: impl IntoIterator<Item = &'t Tok>) -> u32 {
    toks.into_iter().fold(0, |m, t| if let Tok::Chr(_, cat) = t { m | 1 << *cat as u32 } else { m })
}

/// As `:` in expl3's `\c__sys_marker_tl`. Codes do not change while an argument is read, so no file
/// text holds such a delimiter (tex.web § 343).
fn has_split_codes(delimiter: &[Tok]) -> bool {
    let codes = |i: usize| match delimiter[i] {
        Tok::Chr(c, cat) => Some((c, cat)),
        _ => None,
    };
    (1..delimiter.len())
        .any(|i| codes(i).is_some_and(|(c, cat)| (0..i).any(|j| codes(j).is_some_and(|(d, was)| c == d && cat != was))))
}

fn split_tail(out: &mut Vec<Token>, at: usize) -> smallvec::SmallVec<[Token; 8]> {
    let tail = out[at..].iter().copied().collect();
    out.truncate(at);
    tail
}

struct Over {
    open: Vec<(usize, u8, bool)>,
    whole: u8,
}

impl Over {
    fn set(&mut self, mut open: Vec<(usize, u8, bool)>) {
        open.sort_unstable();
        open.dedup();
        self.open = open;
    }
}
