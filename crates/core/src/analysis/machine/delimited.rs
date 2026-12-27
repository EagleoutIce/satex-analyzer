//! Reading delimited arguments and matching parameter text.

use super::*;
use crate::analysis::facts::Code;

/// In [`Scratch::split_rests`]: the next read of the rest finds no delimiter in it.
const WALKED: u16 = u16::MAX;

impl<'a> Machine<'a> {
    /// Everything up to the next `delimiter` at brace level 0.
    /// `last`: no parameter follows, so an end no path took is covered on one path
    /// ([`Machine::unforked_end`]). Before another parameter the ends differ in place, so no one path
    /// covers them: a hot site does not refuse that fork.
    pub(super) fn read_delimited(&mut self, delimiter: &[Tok], last: bool) -> Vec<Token> {
        // Room for most arguments: grown a token at a time, it moved three times on the way.
        // A list a call gave back has room already ([`Machine::keep_spare`]).
        let mut out: Vec<Token> = self.spare_args.0.pop().unwrap_or_else(|| Vec::with_capacity(16));
        let mut depth = 0usize;
        // Set once unknown text is read in a group: it may hold `{` or `}`, so `depth` is a guess and a
        // later delimiter may not be the real one.
        let mut fuzzy: Option<Span> = self.scan_fuzzy.take();
        // Where in `out` the argument first may have ended on a fork no
        // path took: the real end then runs what that end leaves too.
        let mut unforked: Option<usize> = None;
        let fork_end = |m: &mut Self, span: Span| m.unknown_end(span, !last);
        // Where unknown text at level 0 stands in `out`, on the path reading past it: a `}` met before
        // the delimiter then ends the argument in that text.
        let mut unknown_at: Option<usize> = None;
        // How many of the tokens just read stand in a project file.
        let mut from_file = 0usize;
        // Read past unknown text at level 0 with no delimiter before `\par` or the file's end: the argument
        // ended in that text (TeX's other way is an error). What was read after it goes back to the scans it
        // belongs to, so the call ends in its own text.
        // Where the file stood before the scan first read from it ([`Machine::give_back`]).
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
        // Where a one-of-several token stands in `out`: reading past it into
        // an enclosing `\fi` is a join artifact, so the argument ends there.
        let mut joined_at: Option<usize> = None;
        let mut nesting = CondDepth::default();
        // Where short typed text stands in `out` ([`Machine::straddles`]).
        let mut straddled: Vec<usize> = Vec::new();
        // Unknown or one-of tokens of the delimiter match any token they may be: the argument ends at the
        // earliest possible end.
        let span = self.position_span();
        // Empty where no token of the delimiter is vague: most delimiters, no allocation.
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
        // Where a call begun in library code first took the document's text. Run to the file's end, the scan
        // is no run of the document: refuted where the document is assumed to compile, else the text is given
        // back and the argument is unknown.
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
            // Joined where the document goes on, such a path would carry
            // what library code did on no run into it. Past a refused fork
            // (`fuzzy`) the argument may have ended sooner: a run, kept.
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
                // Library code runs through the rest of the document only on
                // a run TeX would stop with an error: never the document's.
                if let Some(k) = source_at.filter(|_| self.runaway == Runaway::FileEnded) {
                    let span = out[k].span;
                    // A file ended inside the scan on TeX's own path (a `frame` never closed): TeX says so at
                    // the call (tex.web § 338), with nothing approximated before it to refute. A probe reads to the end on
                    // purpose, to learn what the command takes. Past a refused fork (`fuzzy`) the argument may have ended
                    // sooner: no TeX path.
                    if !behind_cut
                        && fuzzy.is_none()
                        && self.surely_run()
                        && !self.took_unknown_arm()
                        && self.probe.is_none()
                    {
                        break;
                    }
                    // An argument the document began (`\cite[p.~3` never closed): TeX stops there (tex.web § 338).
                    // Not where the scan began behind a cut: its lists hold text no run has there.
                    if k == 0 && !behind_cut {
                        self.tex_error("File ended while scanning use of an argument begun here", span);
                    }
                    // Past the main file's end the document's end was read as
                    // an argument, not run: that is where the analysis ends.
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
            // A placeholder stands where it was made: no text the document wrote.
            let placed = t.cs().is_some_and(|sym| self.is_unknown_marker(sym));
            if begun_in_library && source_at.is_none() && self.own_file(t.span.file) && !placed {
                source_at = Some(out.len());
            }
            // Past unknown text at level 0, source text is never read into the argument: it ends there, so an
            // approximation gobbles no file.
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
            // tex.web § 392: a token that carries the delimiter on is matched before it is asked
            // whether it is `\par`.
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
            // Unknown text (unknown digits too) may hold the delimiter: cut the
            // argument there once and read the rest as delimiter-free. Typed
            // text counts only where its class may hold a brace or `first`.
            let first = &delimiter[..1.min(delimiter.len())];
            let digits_pass = self.digits_pass(t, delimiter);
            // In a group no delimiter matches (tex.web § 392). Typed text
            // (balanced) that cannot hold all of the delimiter can only straddle
            // it ([`straddles`]), so it is read on as it is: its most tokens.
            let walked = depth == 0 && self.walked_rest(t);
            // No delimiter after it: it lay in the rest.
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
                    // One at a time: two of them may hold it between them.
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
            // A rest this call site put back itself: its fork is keyed by (site, rest), so a recursion peeling
            // it passes one loop head, and forced convergence ends it (both arms kept).
            let own_rest = (unknown_text && depth == 0)
                .then_some(self.scratch.arg_site)
                .flatten()
                .filter(|&site| self.scratch.split_rests.contains_key(&(site, t.tok)));
            // The argument read so far ends in the delimiter's first `j`
            // tokens and the text may begin with the rest (tex.web § 392):
            // the delimiter ends in it, a path each way. Text too short for
            // the rest leaves it to what comes after.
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
                        // Digits of a known length keep their places after the delimiter's.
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
            // Past that test the delimiter cannot begin before `t`.
            let before = match tail_free {
                true => Some(None),
                false => Some(out.last().copied()),
            };
            // A token for one of several texts is balanced, but at level 0 the delimiter may be among its texts.
            // A path per text would be exact but multiplies every loop over such a text (pgfmath's long division),
            // so it is read as unknown text.
            let (mut passes, mut refused) = (false, false);
            if !unknown_text && depth == 0 && self.one_of_hides(t, delimiter, before) {
                match self.needed(!last, |m| m.scan_one_of(t, delimiter, &out, tail_free)) {
                    OneOfScan::Argument(argument) => return argument,
                    OneOfScan::Pass => passes = true,
                    OneOfScan::Again => continue,
                    // Read on: the end in it is covered where the scan ends.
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
                // Wholly unknown text at level 0 may end the argument or be part of it: a path each way. The second
                // arm stops forking, since it never leaves the real delimiter to run as text. One of several texts
                // ends it: the rest is read next.
                let ends = match depth == 0 && unknown_text {
                    true => match (own_rest, t.cs()) {
                        // Forced convergence: past its budget a walk over this
                        // rest finds no more delimiters in it.
                        // The end in it is covered where the scan ends.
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
                // One digit that is the delimiter leaves nothing before or after it.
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
                    // The delimiter may lie in the unknown text just split off: this scan gave up, not found it. A
                    // caller re-entering without shrinking is the unknown marker expanding into itself, caught cheaply
                    // by `abandon_repeat`.
                    self.scan_abandoned = true;
                    return strip_braces(out);
                }
                // Inside a group the text may hold the `}` closing it, so the end is unknown from here. At level 0
                // the arm without a delimiter reads on exactly: the other arm took the split.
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
            // The `\fi` of a known argument is a token as any other (tex.web § 391): no conditional is looked at.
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
            // One of several texts, one of which may hold the delimiter: a
            // path per text, each matched token by token (tex.web § 392).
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
                // A `}` closing a group the argument did not open ends the call: TeX reports "Argument of \x has an
                // extra }" and abandons it (tex.web § 395). Reading on would swallow the file.
                Tok::Chr(_, Catcode::End) if depth == 0 => {
                    // Read past unknown text at level 0 with no delimiter before this `}`: the argument ended in that
                    // text, and what was read after it goes back.
                    if let Some(k) = unknown_at {
                        out.push(t);
                        return ends_in_unknown(self, &mut out, k, t.span, "ran into the end of a group", &mark);
                    }
                    // Unknown text was read here, so this `}` may close a group that text opened. Reporting it as the
                    // engine's error would invent one.
                    if fuzzy.is_none() {
                        // Put back first: [`Machine::after_cut`] counts its frame.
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
                         Where it really ends is not known"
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
            // A delimiter straddling short typed text read before: a path where it ends here, and one where the
            // text holds other characters.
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
                        // The texts that do not end so read on.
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
                // A delimiter token of several values may match here or not
                // (tex.web § 392): a path each way, the second reads on.
                // Where no path may part, read on and keep the argument unknown.
                let vaguely = out[at..].iter().zip(delimiter).any(|(t, d)| t.tok != *d);
                let fits = out[at..].iter().enumerate().all(|(i, t)| matches(i, t));
                // A number as the one open token: each arm knows what it is then.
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
        // A file that ended the scan has consumed them (tex.web § 396).
        if self.runaway == Runaway::No {
            self.list_ended();
            self.unread_all(&out);
        }
        Vec::new()
    }

    /// The loop of [`Machine::read_delimited`] over plain tokens on top of the token list
    /// ([`Machine::list_run`], [`Machine::run_room`]). Plain means no satex name, no unknown character, no
    /// `\par` ending a short argument and no `}` past it. There `source_at`, the conditional count and the
    /// brace depth are kept as the loop keeps them. Returns how many are read, and whether `out` ends in the
    /// delimiter at level 0.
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
        // The reads are taken at once where the run stops.
        self.take_reads(&toks[at..at + read]);
        (read, false)
    }

    /// Whether unknown text `t` is the rest a walk was cut at ([`Machine::ends_walk`]), asked where the call after
    /// the cut reads it. Once: the token may stand for another rest later.
    fn walked_rest(&mut self, t: Token) -> bool {
        let limit = self.limits.rest_splits;
        let key = self.scratch.arg_site.map(|site| (site, t.tok));
        key.and_then(|k| self.scratch.split_rests.get_mut(&k))
            .is_some_and(|n| *n == WALKED && std::mem::replace(n, limit) == WALKED)
    }

    /// Whether a cut of `sym` goes on with one more call of it. It does where the call walks unknown text from
    /// delimiter to delimiter and the rest it peeled off last is read next. Every round took both ends, so the rounds
    /// that end in the rest are those that ran: what they leave is unknown, and the last one reads the rest up to the
    /// real delimiter. Without it, the code past the rest (`\fi:`, the closing call) would run on its own.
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

    /// A delimiter token `d` of typed digits against the digit `t` of the text: one token
    /// matches one character (tex.web § 392), so it matches where the number is that digit.
    /// The number, what it is where it matches and where it does not (`None`: never so).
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

    /// Where it may have ended sooner, at `unforked` on a fork no path took,
    /// both ends are covered ([`Machine::unforked_end`]); past a fuzzy read
    /// it is unknown text.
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

    /// Whether `delimiter` may end `out` straddling the short typed text
    /// at `p`, with at least one token after it: the `j` tokens before it
    /// begin the delimiter, the text holds the next `m` (all of it where
    /// `j > 0`, its end otherwise) and the tokens after it are the rest,
    /// each exactly (tex.web § 392). The tokens before it that belong to
    /// the delimiter and how many the text gives it.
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
                // Empty text: only where it may hold nothing.
                let empty = m > 0 || class.empty;
                (fits && before && held && empty).then_some((j, m))
            })
            .collect()
    }

    /// What unknown token `t` may be, one token by one: a test per
    /// delimiter token, its most tokens, whether it holds one at least.
    /// `None` for a known token; a class with braces is any text.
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
        // Typed text and one-of texts hold balanced braces only, which a
        // delimiter never matches; one unknown character may be a lone one.
        let lone = matches!(t.tok, Tok::Chr(..)) && class.may_brace();
        Some(if lone { any() } else { (class, len, one) })
    }

    /// Whether `text` may hold all of `delimiter` at level 0 where some
    /// unknown token in it gives part of it or is empty in between
    /// (tex.web § 392): a match of the delimiter over the text, an
    /// unknown token taking any run of tokens its class may be.
    pub(super) fn hides_delimiter(&self, text: &[Token], delimiter: &[Tok]) -> bool {
        self.delimiter_over(text, delimiter).0 > 0
    }

    /// The most unknown tokens of `text` that one delimiter may lie over: one that ends in `text`,
    /// and one that `text` ends in.
    fn delimiter_over(&self, text: &[Token], delimiter: &[Tok]) -> (u8, u8) {
        let mut over = Over { open: Vec::new(), whole: 0 };
        self.lie_over(text, delimiter, &mut over, false);
        (over.whole, over.open.iter().map(|o| o.1).max().unwrap_or(0))
    }

    /// `over` past `text`, which is a member of a one-of token where `inside`: such a token is unknown too, but only
    /// each of its texts, token by token, says what the delimiter finds in it.
    fn lie_over(&self, text: &[Token], delimiter: &[Tok], over: &mut Over, inside: bool) {
        let n = delimiter.len();
        let mut depth = 0usize;
        // One more unknown token, if the delimiter did not lie over this one yet.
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
                        // `q` delimiter tokens from the text of `x`.
                        for q in 0..=n - j {
                            if q > 0 && !class.may_be(delimiter[j + q - 1]) || len.is_some_and(|l| q > l) {
                                break;
                            }
                            match (j, j + q == n) {
                                // It holds it all, or its start ends it.
                                (_, true) if q > 0 => over.whole = over.whole.max(u),
                                // Its end begins it.
                                (0, false) if q > 0 => next.push((q, u, inside)),
                                // Wholly inside it.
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

    /// The texts of unknown `t` that may end in `need` (be it, where
    /// `exact`), less those tokens, and `t` narrowed to the texts that may
    /// not (`None`: every text does). `None` where no text may.
    pub(super) fn tail_split(&mut self, t: Token, need: &[Tok], exact: bool) -> Option<(Vec<Token>, Option<Token>)> {
        let k = need.len();
        let Some(texts) = self.one_of_members(t) else {
            // Typed text: its rest is shorter by `k` and may be empty.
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
                    // Unknown text in it: the rest is text of its class.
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

    /// `\def\a#1#{…}`: the final argument stops at the begin-group character,
    /// which the replacement text puts back (tex.web § 476).
    pub(super) fn read_before_group(&mut self) -> Vec<Token> {
        let mut out: Vec<Token> = Vec::new();
        // Where the argument may have ended in unknown text no path took.
        let mut unforked = None;
        while let Some(t) = self.next_token() {
            if self.runaway_argument(t) {
                return self.unknown_argument(&out, t.span);
            }
            // One of several texts, one of which may hold the `{`: a path
            // per text, or the argument ends in it.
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
                    // § 394: the replacement text reads it again, so this read counts no brace
                    self.count_brace(&t, -1);
                    // An empty argument leaves no trace in what a probe
                    // reads: it is told that text up to a `{` goes here.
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
        // A file that ended the scan has consumed them (tex.web § 396).
        if self.runaway == Runaway::No {
            self.unread_all(&out);
        }
        Vec::new()
    }

    /// One-of `t` met where literal `expected` is required: the rests of
    /// the texts that begin with it, as one, where texts that cannot match
    /// are refuted (library code only) and an empty text is followed by a
    /// token other than `expected`. `None` where that does not hold.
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

    /// The texts `text` may hold after a first token `expected`, and
    /// whether it may be empty: one-of and typed leaders opened, texts
    /// that begin with another token gone. `None` past a few levels.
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

    /// One-of `t` met where literal `expected` is required and no path
    /// may part: the texts it may hold after the literal, as one. Texts
    /// that cannot begin with it raise "doesn't match" in library code
    /// and are refuted there. `None` elsewhere, or where an empty text
    /// could let the next token be the literal.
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
        // A call by a name of unknown spelling may reach a macro of more
        // parameters than it was written for: its list ends its arguments.
        let levels = std::mem::take(&mut self.scratch.family_call).then(|| self.live_levels());
        // Set once an undelimited parameter read unknown text, which is one
        // token standing for any number: where the call's later parameters
        // begin is not known from there on (tex.web § 392).
        let mut fuzzy: Option<Span> = None;
        // The unknown text that made the scan fuzzy.
        let mut hole: Option<Token> = None;
        while i < text.items.len() {
            // Ambient characters read for this item may meet only its literals.
            self.moving = self.moving.map(|_| match &text.items[i] {
                ParamItem::Lit(t) => cat_bits([t]),
                ParamItem::Param(..) => cat_bits(lits_from(&text.items, i + 1)),
            });
            match &text.items[i] {
                ParamItem::Lit(expected) => {
                    let mut t = self.next_token();
                    // Typed digits: TeX meets their first place or `-`, a
                    // path per arm. Where none may part, a `-` begins the
                    // negative ones, their magnitude follows.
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
                                "a `-` required where no more paths may part: the number is taken to be negative",
                            );
                            let rest = self.digits_in(crate::engine::scan::magnitude(num), d.span);
                            self.unread_all(&rest);
                            i += 1;
                            continue;
                        }
                    }
                    // Unknown text may begin with the delimiter (the rest is
                    // read next) or be empty; one of several texts forks.
                    if let Some(t) = t
                        && !self.is_unknown_text(t, &[*expected])
                        && self.one_of_hides(t, &[*expected], None)
                    {
                        match self.needed(true, |m| m.scan_one_of(t, &[*expected], &[], false)) {
                            OneOfScan::Argument(argument) if argument.is_empty() => {
                                i += 1;
                                continue;
                            }
                            // tex.web § 398: text before the delimiter does
                            // not match the definition.
                            OneOfScan::Argument(before) => {
                                self.unread_all(&before);
                                self.probe_wants(&before, &[*expected], crate::analysis::probe::Want::Literal);
                                return args;
                            }
                            OneOfScan::Again => continue,
                            OneOfScan::Unknown | OneOfScan::Pass | OneOfScan::Refused => {}
                        }
                    }
                    // Unknown text: it begins with the delimiter, or it is
                    // empty and the delimiter follows (a path each way).
                    if let Some(t) = t
                        && self.is_unknown_text(t, &[*expected])
                    {
                        let refuted = self.empty_arm_refuted(*expected);
                        match if refuted { Some(true) } else { self.needed(true, |m| m.unknown_ends_argument(t)) } {
                            Some(true) => {}
                            Some(false) => continue,
                            // No path may part: the text begins inside it, and
                            // the rest is unknown text the parameters read on
                            // (D8; an unknown character is never empty).
                            None => {
                                self.end_refused(
                                    t.span,
                                    "required text may begin inside unknown text or after it, but no more paths may part: it is taken to begin inside, and what follows is read as unknown text",
                                );
                                fuzzy.get_or_insert(t.span);
                            }
                        }
                    }
                    // No path may part on a one-of before a literal: the
                    // texts that cannot begin with it are refuted (library
                    // code compiles), the rest go on as one.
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
                    // Digits of a known length keep their places after the literal's.
                    let after = t.filter(|t| t.tok != *expected).and_then(|t| self.digits_after(t, &[*expected]));
                    if let Some(Some(rest)) = &after {
                        self.unread_all(rest);
                        i += 1;
                        continue;
                    }
                    // Typed text that may hold the literal (a hull of a list of
                    // names, or text of no known class) begins with it, and
                    // stands for its own rest.
                    if let Some(t) = t.filter(|_| after.is_none())
                        && t.tok != *expected
                        && let Some((class, ..)) = self.typed_shape(t)
                        && (class == TextClass::WIDE || self.token_class(t, false).may_be(*expected))
                    {
                        self.unread(t);
                        i += 1;
                        continue;
                    }
                    // Typed text that may be empty but cannot hold the
                    // literal matches only where it is empty (tex.web § 392):
                    // a path where it is, and one where TeX says "doesn't
                    // match". Text of no class is only the empty text.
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
                    // After unknown text the literal may be inside it: what
                    // was read is given back, and the parameters go on.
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
                        // tex.web § 398: "Use of \x doesn't match its
                        // definition". A probe learns what was wanted.
                        let wanted: Vec<Tok> = lits_from(&text.items, i).copied().collect();
                        self.probe_wants(&[t], &wanted, crate::analysis::probe::Want::Literal);
                        // The token is gone and the call is dropped.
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
                        // Text that holds no token of the delimiter ends
                        // before the one met: the parameters after it
                        // stand where they are read (tex.web § 392).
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
                        // The token may be anywhere in the unknown text.
                        self.scan_abandoned = true;
                        vec![match hole {
                            Some(h) => self.unknown_text(Unk::Of(&[&[h]]), at),
                            None => self.unknown_text(Unk::Any, at),
                        }]
                    } else {
                        // A bare token of unknown text (not `{…}`, which is
                        // one argument whatever it holds). A name built around
                        // a gap is one control sequence (tex.web § 372) where it
                        // means one thing that does not expand; else it may stand
                        // for an expansion not made (`\expandafter` over it).
                        // Judged before and after the read: a one-of it split
                        // is a known text on each path, no hole.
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
        // `\def\a#{…}`, `\def\a x#{…}`: the `{` ending the parameter text is
        // a delimiter matched like any other, and the replacement text puts
        // it back (tex.web § 476, § 392).
        if text.brace_end
            && !matches!(text.items.last(), Some(ParamItem::Param(..)))
            && let Some(t) = self.next_token()
        {
            if t.is_cat(Catcode::Begin) {
                // § 394: the replacement text reads it again, so this read counts no brace
                self.count_brace(&t, -1);
                return args;
            }
            self.probe_wants(&[t], &[], crate::analysis::probe::Want::Group);
            // As any literal (tex.web § 398), where the token is a known one.
            match t.cs().is_some_and(|s| self.is_unknown_marker(s)) {
                true => self.unread(t),
                false => self.runaway = Runaway::Mismatch,
            }
        }
        args
    }

    /// A scanner read `token` looking for `what`: a keyword, or a quantity
    /// (`number`, `dimen`, `glue`, …), which a probe learns a primitive's
    /// grammar from (The TeXbook, chapter 24).
    pub(crate) fn probe_scans(&mut self, token: Token, what: &str) {
        let boxed = std::mem::take(&mut self.scratch.box_number);
        if let Some(ty) = crate::analysis::roles::Ty::scanned(what) {
            let ty = if boxed { crate::analysis::roles::Ty::Box } else { ty };
            crate::analysis::observe::arg_type(self, token.span, ty);
        }
        if let Some(watch) = &mut self.probe
            && token.span.file == watch.file
        {
            let entry = (token.span.col.saturating_sub(1) as usize, what.to_string());
            if !watch.scanned.contains(&entry) {
                watch.scanned.push(entry);
            }
        }
    }

    /// A probe offered `found` where a parameter text wanted `wanted` (tex.web §§ 392, 398): the first such
    /// place is what the prober learns the command's input from. Only the probe's own characters count.
    pub(super) fn probe_wants(&mut self, found: &[Token], wanted: &[Tok], want: crate::analysis::probe::Want) {
        let Some(watch) = &self.probe else { return };
        let file = watch.file;
        if watch.demand.is_some() {
            return;
        }
        let Some(at) = found.iter().find(|t| t.span.file == file).map(|t| t.span.col.saturating_sub(1) as usize) else {
            return;
        };
        let toks: Vec<Token> = wanted.iter().map(|t| Token::new(*t, Span::default())).collect();
        let text = crate::engine::tex::detokenize(&toks, &self.out.interner);
        if let Some(watch) = &mut self.probe {
            watch.demand = Some(crate::analysis::probe::Demand { at, text, want });
        }
    }

    pub fn read_optional(&mut self, open: char, close: char) -> Option<Vec<Token>> {
        self.skip_spaces();
        let t = self.next_token()?;
        // Noted whether or not it is there: a call that looks for `[` accepts
        // one at this place, which is what the shape records.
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

    /// What ltcmd hands the body for each argument: `\BooleanTrue` or
    /// `\BooleanFalse` for `s` and `t` (usrguide, "Boolean arguments"), and
    /// the marker `-NoValue-` for an optional argument that was left out
    /// and has no default (`\c_novalue_tl`, whose first `-` is a letter).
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
                // Only a `\def`'s own parameter text has these, and a macro
                // with a parameter text is matched by it, not by this reader.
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

/// The literal tokens of a parameter text from `from` up to the next parameter.
fn lits_from(items: &[ParamItem], from: usize) -> impl Iterator<Item = &Tok> {
    items.iter().skip(from).map_while(|i| if let ParamItem::Lit(t) = i { Some(t) } else { None })
}

/// The categories of the characters among `toks`, as a mask ([`Machine::moving`]).
/// Read per macro call, so it takes the literals as they stand, not a list.
pub(super) fn cat_bits<'t>(toks: impl IntoIterator<Item = &'t Tok>) -> u32 {
    toks.into_iter().fold(0, |m, t| if let Tok::Chr(_, cat) = t { m | 1 << *cat as u32 } else { m })
}

/// Whether one character stands in `delimiter` under two category codes, as `:` in expl3's `\c__sys_marker_tl`.
/// No codes change while an argument is read, so no text of a file holds such a delimiter (tex.web § 343).
fn has_split_codes(delimiter: &[Tok]) -> bool {
    let codes = |i: usize| match delimiter[i] {
        Tok::Chr(c, cat) => Some((c, cat)),
        _ => None,
    };
    (1..delimiter.len())
        .any(|i| codes(i).is_some_and(|(c, cat)| (0..i).any(|j| codes(j).is_some_and(|(d, was)| c == d && cat != was))))
}

/// `out` from `at` on, taken off: a delimiter's tokens mostly, held inline.
fn split_tail(out: &mut Vec<Token>, at: usize) -> smallvec::SmallVec<[Token; 8]> {
    let tail = out[at..].iter().copied().collect();
    out.truncate(at);
    tail
}

/// The delimiters begun in a text and not over at its end: tokens matched, unknown tokens it lies over, whether the one-of
/// token now read is among them. And the most unknown tokens one that ended lies over.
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
