//! Directives in document comments (`%\satex@assert{…}`, `@assume`, `@configure`, `@scratch`) that TeX skips.
//! The run checks or assumes a condition, or changes a setting, where it reads them (doc/src/wiki/lints.md.in, "Assertions").

use super::*;
use crate::engine::builtins::Cond;
use crate::engine::exec::Narrowing;
use crate::engine::tex::Directive;
use crate::engine::value::{Num, Value};
use std::borrow::Cow;

/// The diagnostic codes a directive raises, one per outcome on a path.
/// `crate::linter::assertions` joins them over the paths.
pub const HOLDS: &str = "assert-holds";
pub const FAILS: &str = "assert-fails";
pub const OPEN: &str = "assert-open";
pub const ASSUMED: &str = "assumed";
pub const INVALID: &str = "directive-invalid";
pub const SKIPPED: &str = "directive-skipped";
/// Why a condition in an argument or a definition is not judged ([`Directive::stored`]).
const STORED: &str = "which TeX reads before the code ahead of it has run";
pub const CODES: &[&str] = &[HOLDS, FAILS, OPEN, ASSUMED, INVALID, SKIPPED];

/// The directives: name, argument as a usage line, what it does. Hover,
/// completion, the docs and the messages below read this table.
pub const DIRECTIVES: [(&str, &str, &str); 4] = [
    ("assert", "{⟨condition⟩}", "Checks a condition on every path that reaches it."),
    ("assume", "{⟨condition⟩}", "Drops the paths where a condition fails."),
    ("configure", "{⟨key⟩=⟨value⟩, …}", "Changes settings of `satex.yaml` until the group ends."),
    (
        "scratch",
        "{begin ⟨file⟩:⟨from⟩-⟨to⟩} or {end}",
        "Marks the lines a scratch document merges back. The run reads past it.",
    ),
];

/// The forms an argument is written in, each with its grammar
/// ([`clauses`], [`comparison`], [`has_unit`], [`Machine::operand`]).
pub const FORMS: [(&str, &str); 5] = [
    ("condition", "⟨test⟩s joined by `or` and `and`, `and` binding tighter, each maybe after `not`"),
    ("test", "⟨operand⟩ ⟨relation⟩ ⟨operand⟩, or a TeX conditional such as `\\ifdefined\\x`"),
    (
        "operand",
        "a TeX number (`\\value{page}`, `\\c@page`, `\\numexpr…`), a dimension when one side has a unit (`\\wd0 < 3cm`), `\\the⟨counter⟩` the counter's value (`\\thepage`)",
    ),
    ("key", "a setting of `satex.yaml`, dotted or written with `/`"),
    ("value", "what the setting takes, as in `satex.yaml`"),
];

/// The relations of a comparison: what is written, the one `\ifnum` reads,
/// whether its answer is negated (`<=` is not `>`), and what it tests.
pub const RELATIONS: [(&str, char, bool, &str); 7] = [
    ("<", '<', false, "less than"),
    ("=", '=', false, "equal to"),
    (">", '>', false, "greater than"),
    ("<=", '>', true, "at most"),
    (">=", '<', true, "at least"),
    ("!=", '=', true, "not equal to"),
    ("==", '=', false, "equal to"),
];

/// `\satex@⟨name⟩` with its argument, as hover and messages show it.
pub fn usage(name: &str) -> Option<String> {
    DIRECTIVES.iter().find(|(n, ..)| *n == name).map(|(n, arg, _)| format!("\\satex@{n}{arg}"))
}

/// The grammar of each form in `usage`, one line each: `⟨form⟩` and what it is.
pub fn grammar(usage: &str) -> Vec<(String, String)> {
    let relations = || RELATIONS.iter().map(|(r, ..)| format!("`{r}`")).collect::<Vec<_>>().join(" ");
    let mut out: Vec<(String, String)> = Vec::new();
    let mut todo = vec![usage.to_string()];
    while let Some(text) = todo.pop() {
        for form in text.split('⟨').skip(1).filter_map(|s| s.split_once('⟩')).map(|(f, _)| f) {
            if out.iter().any(|(f, _)| f == form) {
                continue;
            }
            let rule = match form {
                "relation" => Some(format!("one of {}", relations())),
                _ => FORMS.iter().find(|(f, _)| *f == form).map(|(_, g)| (*g).to_string()),
            };
            if let Some(rule) = rule {
                todo.push(rule.clone());
                out.push((form.to_string(), rule));
            }
        }
    }
    out
}

/// An operand of a comparison: its source text and its tokens.
type Operand = (String, Vec<Token>);

/// One test of a condition: its answer on this path, and what an assumption
/// learns of the register it read.
struct Atom {
    holds: Option<bool>,
    narrow: Option<(Sym, Option<Value>, Option<Value>)>,
    /// The operands of a comparison, for the witness.
    operands: Option<([Operand; 2], bool)>,
}

impl Machine<'_> {
    /// Runs the directives the reader passed before `token`, which is put back and read after them.
    pub(super) fn run_directives(&mut self, token: Token) -> bool {
        self.restore_settings();
        // A lookahead may have read past the comment, but the directive still runs before the next token.
        // Check read-only first: a mutable borrow of a shared frame copies it.
        let none = |f: &Frame| matches!(f, Frame::File { mouth, .. } if mouth.directives.is_empty());
        let top_file = || self.input.iter().rev().find(|f| matches!(f, Frame::File { .. }));
        // Asked per step: while no directive was ever made, the walk down the stack finds none.
        if !crate::engine::tex::directives_seen() {
            crate::invariant!(top_file().is_none_or(none), "a directive made past Directive::new");
            return false;
        }
        if top_file().is_none_or(none) {
            return false;
        }
        let Some(mouth) = self.file_mouth() else { return false };
        let (file, directives) = (mouth.file, std::mem::take(&mut mouth.directives));
        if !self.own_file(file) || self.halted {
            return false;
        }
        self.unread(token);
        for d in directives {
            self.directive(&d);
        }
        true
    }

    /// A file ended with directives not yet run: hand them to the enclosing file, or run them at the end of the main file.
    pub(super) fn pass_directives_on(&mut self, mouth: &mut Mouth) {
        if mouth.directives.is_empty() {
            return;
        }
        if let Some(outer) = self.file_mouth() {
            outer.directives.append(&mut mouth.directives);
        } else if self.own_file(mouth.file) && !self.halted {
            for d in std::mem::take(&mut mouth.directives) {
                self.directive(&d);
            }
        }
    }

    /// The innermost file being read.
    fn file_mouth(&mut self) -> Option<&mut Mouth> {
        self.input.iter_mut().rev().find_map(|f| match f {
            Frame::File { mouth, .. } => Some(Rc::make_mut(mouth)),
            _ => None,
        })
    }

    /// Whether the directives read last stand in tokens TeX only stores: an argument, a definition's text.
    pub(super) fn place_directives(&mut self, stored: bool) {
        let Some(Frame::File { mouth, .. }) = self.input.last_mut() else { return };
        if mouth.directives.iter().any(|d| d.stored.is_none()) {
            Rc::make_mut(mouth).directives.iter_mut().for_each(|d| _ = d.stored.get_or_insert(stored));
        }
    }

    /// Directives in text a false conditional skips. They are reported as skipped, not run.
    pub(super) fn skip_directives(&mut self) {
        let Some(Frame::File { mouth, .. }) = self.input.last_mut() else { return };
        if mouth.directives.is_empty() {
            return;
        }
        let (file, directives) = (mouth.file, std::mem::take(&mut Rc::make_mut(mouth).directives));
        if self.own_file(file) {
            for d in directives {
                self.diagnose(Severity::Info, SKIPPED, d.span, format!("\\satex@{}", d.text.trim()));
            }
        }
    }

    /// Restores the settings of each group that a `%\satex@configure` changed and that has ended.
    pub(super) fn restore_settings(&mut self) {
        while let Some((depth, ..)) = self.settings_scopes.last()
            && self.env.depth() < *depth
        {
            let (_, cfg, limits) = self.settings_scopes.pop().expect("checked above");
            (self.cfg, self.limits) = (cfg, limits);
        }
    }

    fn directive(&mut self, d: &Directive) {
        if let Some(error) = d.text.strip_prefix(crate::engine::tex::INPUT_ERROR) {
            return self.tex_error_at(error, d.span, d.span);
        }
        let invalid = |m: &mut Self, message: String| m.diagnose(Severity::Info, INVALID, d.span, message);
        let Some((kind, arg)) = split_directive(&d.text) else {
            let name = d.text.split(|c: char| !c.is_ascii_alphabetic()).next().unwrap_or_default();
            let form = usage(name).map(|u| format!(": `{u}`")).unwrap_or_default();
            return invalid(self, format!("`\\satex@{}` needs its argument in braces{form}", d.text.trim()));
        };
        match kind {
            "assert" => self.assert(d, arg),
            "assume" => self.assume(d, arg),
            "configure" => self.configure(d.span, arg),
            "scratch" if scratch_lines(arg) => {}
            "scratch" => {
                let usage = usage("scratch").unwrap_or_default();
                invalid(self, format!("`{arg}` marks no lines: `{usage}`"))
            }
            _ => {
                let names: Vec<String> = DIRECTIVES.iter().filter_map(|(n, ..)| usage(n)).collect();
                invalid(self, format!("`\\satex@{kind}` is no directive: {}", names.join(", ")))
            }
        }
    }

    /// `%\satex@assert{cond}`: whether `cond` holds on this path.
    fn assert(&mut self, d: &Directive, text: &str) {
        let span = d.span;
        let Some(atoms) = self.condition(span, text) else { return };
        // A named assumption may have left out what TeX does: decided under it, it is not proved.
        let assumed = self.assumptions();
        let (code, message) = match combine(&atoms) {
            _ if d.stored == Some(true) => {
                (OPEN, format!("`{text}` is not decided: it stands in an argument, {STORED}"))
            }
            Some(v) if !assumed.is_empty() => {
                let verdict = if v { "holds" } else { "fails" };
                (OPEN, format!("`{text}` {verdict} if {}{}", assumed.join(", "), self.witness(&atoms)))
            }
            Some(true) => (HOLDS, format!("`{text}` holds{}", self.witness(&atoms))),
            Some(false) if self.exact_path() => (FAILS, format!("`{text}` fails{}", self.witness(&atoms))),
            Some(false) => {
                (OPEN, format!("`{text}` fails on a path the analysis approximated{}", self.witness(&atoms)))
            }
            None => (OPEN, format!("`{text}` is not decided{}", self.witness(&atoms))),
        };
        self.diagnose(Severity::Info, code, span, message);
    }

    /// `%\satex@assume{cond}`: paths where `cond` fails are dropped, and a
    /// conjunction of comparisons narrows the registers they read.
    fn assume(&mut self, d: &Directive, text: &str) {
        let span = d.span;
        let Some(atoms) = self.condition(span, text) else { return };
        let note = match combine(&atoms) {
            _ if d.stored == Some(true) => format!("not applied, it stands in an argument, {STORED}"),
            Some(true) => "already holds".to_string(),
            Some(false) => {
                self.diagnose(Severity::Info, ASSUMED, span, format!("`{text}` fails here: the path is dropped"));
                return self.end_path();
            }
            None if atoms.len() == 1 => {
                let mut narrowed = Vec::new();
                for (negate, atom) in atoms[0].iter().filter(|(_, a)| a.holds.is_none()) {
                    let Some((sym, yes, no)) = &atom.narrow else { continue };
                    let value = if *negate { no } else { yes };
                    if let Some(value) = value.clone() {
                        let _ = self.refine_value(*sym, value);
                        narrowed.push(format!("`\\{}`", self.name(*sym)));
                    }
                }
                match narrowed.is_empty() {
                    true => "not decided, and nothing is narrowed by it".into(),
                    false => format!("narrows {}", narrowed.join(", ")),
                }
            }
            None => "not decided, and a disjunction narrows nothing".into(),
        };
        self.diagnose(Severity::Info, ASSUMED, span, format!("`{text}` assumed: {note}"));
    }

    /// `%\satex@configure{key=value, …}`: settings changed until the
    /// current group ends.
    fn configure(&mut self, span: Span, text: &str) {
        let mut cfg = self.cfg.clone().into_owned();
        for setting in top_level_split(text, ',').into_iter().filter(|s| !s.trim().is_empty()) {
            let Some((key, value)) = setting.split_once('=') else {
                let message = format!(
                    "`{}` is no `key=value` setting: `{}`",
                    setting.trim(),
                    usage("configure").unwrap_or_default()
                );
                return self.diagnose(Severity::Info, INVALID, span, message);
            };
            let key = key.trim().replace('/', ".");
            if crate::project::config::user_key(&key) {
                let message = format!("`{key}` is set only in the user's own config");
                return self.diagnose(Severity::Info, INVALID, span, message);
            }
            let before = cfg.clone();
            if let Err(e) = cfg.set(&key, value.trim()) {
                return self.diagnose(Severity::Info, INVALID, span, e);
            }
            if let Some(at) = cfg.raised(self.base_cfg).first()
                && !crate::project::trust::trusted(self.base_cfg, self.out.main_path())
            {
                let used = before.text(at);
                let message = format!(
                    "`{at}` stays {used}: only a document in a folder you trust raises a limit. Trust it \
                     (`satex compile --trust`) or set `{at}` in your own config"
                );
                return self.diagnose(Severity::Info, INVALID, span, message);
            }
            // what the run itself never reads (a rule, a report) is no setting of a stretch of text
            let all = |c: &Config| serde_json::to_string(c).unwrap_or_default();
            let run =
                |c: &Config| (all(&c.interpretation(&|p| p.clone(), Default::default())), c.limits.clone(), c.clock);
            if all(&before) != all(&cfg) && run(&before) == run(&cfg) {
                let message =
                    format!("`{key}` has no effect here, it goes into satex.yaml: only the run reads this line");
                return self.diagnose(Severity::Info, INVALID, span, message);
            }
        }
        let depth = self.env.depth();
        if self.settings_scopes.last().is_none_or(|(d, ..)| *d < depth) {
            self.settings_scopes.push((depth, self.cfg.clone(), self.limits.clone()));
        }
        // The current limits may already be lowered ([`Machine::degrade`]).
        // Replace them only when the directive changed a limit.
        if cfg.limits != self.cfg.limits {
            self.limits = cfg.limits.clone();
        }
        // `\year` and friends read the clock from now on. `clock=unknown` makes them any date.
        let clock = cfg.clock != self.cfg.clock;
        self.cfg = Cow::Owned(cfg);
        if clock {
            self.install_clock();
            self.install_ambient();
        }
    }

    /// `text` as an `or` of `and`s of tests, each run on this path.
    #[allow(clippy::type_complexity)]
    fn condition(&mut self, span: Span, text: &str) -> Option<Vec<Vec<(bool, Atom)>>> {
        let mut out = Vec::new();
        let clauses = match clauses(text) {
            Ok(clauses) => clauses,
            Err(message) => {
                self.diagnose(Severity::Info, INVALID, span, format!("`{text}`: {message}"));
                return None;
            }
        };
        for conjunction in clauses {
            let mut atoms = Vec::new();
            for (negate, test) in conjunction {
                match self.atom(span, test) {
                    Ok(atom) => atoms.push((negate, atom)),
                    Err(message) => {
                        self.diagnose(Severity::Info, INVALID, span, format!("`{test}`: {message}"));
                        return None;
                    }
                }
            }
            out.push(atoms);
        }
        Some(out)
    }

    /// One test: `a rel b` for ⟨number⟩s, or ⟨dimen⟩s when one is written
    /// with a unit, or a TeX conditional such as `\ifdefined\x`.
    fn atom(&mut self, span: Span, text: &str) -> Result<Atom, String> {
        if let Some((lhs, relation, negate, rhs)) = comparison(text) {
            if lhs.trim().is_empty() || rhs.trim().is_empty() {
                return Err("a comparison needs an operand on each side".into());
            }
            let dimen = has_unit(lhs) || has_unit(rhs);
            let sides = [lhs, rhs].map(|text| (text.trim().to_string(), self.operand(text, span)));
            let mut toks = sides[0].1.clone();
            toks.push(Token::new(Tok::Chr(relation, Catcode::Other), span));
            toks.extend_from_slice(&sides[1].1);
            let (cond, by) = if dimen { (Cond::Dim, "ifdim") } else { (Cond::Num, "ifnum") };
            let by = self.intern(by);
            let (holds, narrowing) = self.test(cond, by, toks)?;
            let narrow = narrowing.map(|n| self.narrowed(n, negate));
            return Ok(Atom { holds: holds.map(|h| h != negate), narrow, operands: Some((sides, dimen)) });
        }
        let mut toks = self.directive_tokens(text, span);
        let first = (!toks.is_empty()).then(|| toks.remove(0));
        let Some((by, Meaning::Primitive(Primitive::If(cond)))) =
            first.and_then(|t| t.cs()).map(|s| (s, self.env.meaning(s)))
        else {
            let relations: Vec<&str> = RELATIONS.iter().map(|(r, ..)| *r).collect();
            return Err(format!("neither a comparison (`a < b`, {}) nor a TeX conditional", relations.join(" ")));
        };
        let (holds, _) = self.test(cond, by, toks)?;
        Ok(Atom { holds, narrow: None, operands: None })
    }

    /// An operand's tokens. `\the<counter>` is the counter's value: how the
    /// counter is printed (`\pagenumbering{roman}`) does not change it.
    fn operand(&mut self, text: &str, span: Span) -> Vec<Token> {
        let text = text.trim();
        if let Some(counter) = text.strip_prefix("\\the").filter(|c| !c.is_empty()) {
            let register = self.intern(&format!("c@{counter}"));
            if matches!(self.env.meaning(register), Meaning::Register(crate::engine::tex::RegKind::Count, _)) {
                return vec![Token::new(Tok::Cs(register), span)];
            }
        }
        self.directive_tokens(text, span)
    }

    /// `text` read as TeX under the current category codes, `@` a letter.
    fn directive_tokens(&mut self, text: &str, span: Span) -> Vec<Token> {
        let mut cats = self.catcodes.clone();
        cats.set('@', Catcode::Letter);
        let mut mouth = Mouth::new(text, span.file);
        std::iter::from_fn(|| mouth.next(&cats, &mut self.out.interner)).map(|t| Token::new(t.tok, span)).collect()
    }

    /// The conditional `cond` on `toks`, which must read them all and nothing behind them: its
    /// answer and what an undecided one learns. Never forks.
    fn test(&mut self, cond: Cond, by: Sym, mut toks: Vec<Token>) -> Result<(Option<bool>, Option<Narrowing>), String> {
        // no number, name or box holds it, so a complete test leaves it
        let end = Token::new(Tok::Cs(self.intern("relax")), Span::default());
        toks.push(end);
        let (result, mut rest) = self.isolated(toks, |m| {
            let conds = m.conds.len();
            m.testing.push(conds);
            m.testing_kind.push(None);
            m.narrowing = None;
            let holds = m.eval_condition(cond, &mut smallvec::smallvec![by]);
            m.testing_kind.pop();
            m.testing.pop();
            (holds, m.narrowing.take())
        });
        if rest.pop().is_none_or(|t| t.tok != end.tok) {
            return Err(format!("`\\{}` lacks what it tests", self.name(by)));
        }
        match rest.is_empty() {
            true => Ok(result),
            false => Err(format!("`{}` is left over after the test", self.text_of(&rest))),
        }
    }

    /// `f` reading `toks` and nothing else, and what it left of them.
    fn isolated<T>(&mut self, toks: Vec<Token>, f: impl FnOnce(&mut Self) -> T) -> (T, Vec<Token>) {
        self.input.push(Frame::Boundary);
        let base = self.input.len();
        self.push_tokens(toks.into());
        let result = f(self);
        let rest: Vec<Token> =
            std::iter::from_fn(|| self.read(false)).filter(|t| !matches!(t.tok, Tok::Chr(_, Catcode::Space))).collect();
        while self.input.len() >= base {
            self.pop_frame();
        }
        (result, rest)
    }

    /// The named assumptions this path took (`forced-page-breaks`, ...), as `` `code` ``.
    fn assumptions(&self) -> Vec<String> {
        let mut codes: Vec<String> = (self.out.facts.diagnostics.iter())
            .filter(|d| d.severity == Severity::Assumption)
            .map(|d| format!("`{}` holds", d.code))
            .collect();
        codes.sort_unstable();
        codes.dedup();
        codes
    }

    /// Whether this path is exact (approximated nothing). A failure on an exact
    /// path happens in a real run of the document.
    fn exact_path(&mut self) -> bool {
        !self.approximated && !self.after_cut() && !self.took_unknown_arm()
    }

    /// What the operands of each comparison are on this path, and the
    /// choices it made.
    fn witness(&mut self, atoms: &[Vec<(bool, Atom)>]) -> String {
        let mut parts = Vec::new();
        for (_, atom) in atoms.iter().flatten() {
            if let Some((sides, dimen)) = &atom.operands {
                for (text, toks) in sides {
                    let value = self.value_text(toks.clone(), *dimen);
                    if value != *text {
                        parts.push(format!("`{text}` is {value}"));
                    }
                }
            }
        }
        if self.on_paths() {
            parts.push("on one of several paths".into());
        }
        match parts.is_empty() {
            true => String::new(),
            false => format!(": {}", parts.join(", ")),
        }
    }

    /// The value an operand scans to, as an interval when not known.
    fn value_text(&mut self, toks: Vec<Token>, dimen: bool) -> String {
        let (value, _) = self.isolated(toks, |m| {
            m.abs = None;
            let exact = if dimen { m.scan_dimen() } else { m.scan_number() };
            exact.map(Num::exact).or_else(|| m.abs.take())
        });
        let show = |n: i64| match dimen {
            true => format!("{}pt", n as f64 / crate::engine::value::UNIT as f64),
            false => n.to_string(),
        };
        match value {
            Some(n) if n.lo == n.hi => show(n.lo),
            Some(n) => format!("in [{}, {}]", show(n.lo), show(n.hi)),
            None => "not known".into(),
        }
    }
}

/// `assert{…}` as `("assert", "…")`: the letters, then a braced argument.
fn split_directive(text: &str) -> Option<(&str, &str)> {
    let kind_end = text.find(|c: char| !c.is_ascii_alphabetic()).unwrap_or(text.len());
    let (kind, rest) = text.split_at(kind_end);
    let rest = rest.trim_start().strip_prefix('{')?;
    let mut depth = 0usize;
    let mut chars = rest.char_indices();
    while let Some((i, c)) = chars.next() {
        match c {
            '\\' => drop(chars.next()),
            '{' => depth += 1,
            '}' if depth == 0 => return Some((kind, &rest[..i])),
            '}' => depth -= 1,
            _ => {}
        }
    }
    None
}

/// `text` split at `sep` outside braces and brackets.
fn top_level_split(text: &str, sep: char) -> Vec<&str> {
    let mut out = Vec::new();
    let (mut depth, mut start, mut escaped) = (0usize, 0, false);
    for (i, c) in text.char_indices() {
        match c {
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            '{' | '[' => depth += 1,
            '}' | ']' => depth = depth.saturating_sub(1),
            c if c == sep && depth == 0 => {
                out.push(&text[start..i]);
                start = i + c.len_utf8();
            }
            _ => {}
        }
    }
    out.push(&text[start..]);
    out
}

/// `a or b and not c` as `[[a], [b, ¬c]]`: the words `or`, `and` and
/// `not` outside braces join tests, `and` binding tighter. Each stands before a test.
#[allow(clippy::type_complexity)]
fn clauses(text: &str) -> Result<Vec<Vec<(bool, &str)>>, String> {
    let mut out: Vec<Vec<(bool, &str)>> = vec![Vec::new()];
    // The test being read: whether it is negated, and where it starts and ends.
    let (mut negate, mut test) = (false, None::<(usize, usize)>);
    let mut at = 0;
    for word in top_level_split(text, ' ') {
        let pos = at;
        at += word.len() + 1;
        if matches!(word, "or" | "and") {
            let (s, e) = test.take().ok_or_else(|| format!("no test before `{word}`"))?;
            out.last_mut().expect("one clause").push((std::mem::take(&mut negate), &text[s..e]));
        }
        match word {
            "" | "and" => {}
            "or" => out.push(Vec::new()),
            "not" if test.is_none() => negate = !negate,
            _ => test = Some((test.map_or(pos, |t| t.0), pos + word.len())),
        }
    }
    let (s, e) = test.ok_or("it ends without a test")?;
    out.last_mut().expect("one clause").push((negate, &text[s..e]));
    Ok(out)
}

/// Whether `arg` is what `%\satex@scratch` takes: `end`, or `begin ⟨file⟩:⟨from⟩-⟨to⟩`.
fn scratch_lines(arg: &str) -> bool {
    let number = |n: &str| n.trim().parse::<u32>().is_ok();
    let lines = |of: &str| {
        let (file, lines) = of.rsplit_once(':')?;
        let (from, to) = lines.split_once('-')?;
        Some(!file.trim().is_empty() && number(from) && number(to))
    };
    arg.trim() == "end" || arg.trim().strip_prefix("begin ").and_then(lines).unwrap_or(false)
}

/// `a rel b` outside braces and control sequence names: the operands, and
/// the relation's `\ifnum` relation and negation ([`RELATIONS`]).
fn comparison(text: &str) -> Option<(&str, char, bool, &str)> {
    let bytes = text.as_bytes();
    let (mut depth, mut i) = (0usize, 0);
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => {
                let name = bytes[i + 1..].iter().take_while(|b| b.is_ascii_alphabetic() || **b == b'@').count();
                i += 1 + name.max(1);
                continue;
            }
            b'{' => depth += 1,
            b'}' => depth = depth.saturating_sub(1),
            b'<' | b'>' | b'=' | b'!' if depth == 0 => {
                // the longest relation written here; a lone `!` is none
                let (r, relation, negate, _) =
                    RELATIONS.iter().filter(|(r, ..)| text[i..].starts_with(r)).max_by_key(|(r, ..)| r.len())?;
                return Some((&text[..i], *relation, *negate, &text[i + r.len()..]));
            }
            _ => {}
        }
        i += 1;
    }
    None
}

/// Whether an operand is written with a unit: letters outside braces and
/// control sequence names (`10pt`, `2\baselineskip` is a coerced register).
fn has_unit(text: &str) -> bool {
    let mut chars = text.chars().peekable();
    let mut depth = 0usize;
    while let Some(c) = chars.next() {
        match c {
            '\\' => while chars.next_if(|c| c.is_ascii_alphabetic() || *c == '@').is_some() {},
            '{' => depth += 1,
            '}' => depth = depth.saturating_sub(1),
            c if depth == 0 && c.is_ascii_alphabetic() => return true,
            _ => {}
        }
    }
    false
}

/// Three-valued `or` of `and`s.
fn combine(clauses: &[Vec<(bool, Atom)>]) -> Option<bool> {
    let mut any_open = false;
    for clause in clauses {
        let answers: Vec<Option<bool>> = clause.iter().map(|(negate, a)| a.holds.map(|h| h != *negate)).collect();
        if answers.iter().all(|a| *a == Some(true)) {
            return Some(true);
        }
        any_open |= !answers.contains(&Some(false));
    }
    (!any_open).then_some(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clauses_bind_and_tighter_than_or() {
        assert_eq!(
            clauses(r"\a < 1 or not \b = 2 and \c > 3"),
            Ok(vec![vec![(false, r"\a < 1")], vec![(true, r"\b = 2"), (false, r"\c > 3")]])
        );
        for open in ["", "and", r"\a < 1 and", r"\a < 1 or not", r"or \a < 1"] {
            assert!(clauses(open).is_err(), "{open}");
        }
    }

    #[test]
    fn comparison_reads_two_character_relations_outside_names() {
        assert_eq!(comparison(r"\c@page<=5"), Some((r"\c@page", '>', true, "5")));
        assert_eq!(comparison(r"\value{a=b} != 2"), Some((r"\value{a=b} ", '=', true, " 2")));
        assert_eq!(comparison(r"\ifdefined\x"), None);
    }

    #[test]
    fn the_assert_grammar_reaches_every_form() {
        let forms: Vec<String> = grammar(&usage("assert").unwrap()).into_iter().map(|(f, _)| f).collect();
        assert_eq!(forms, ["condition", "test", "operand", "relation"]);
    }

    #[test]
    fn units_are_letters_outside_names() {
        assert!(has_unit("10pt") && !has_unit(r"\wd0") && !has_unit(r"\value{page}"));
    }
}

#[cfg(test)]
mod broken_input {
    use super::*;

    /// A `% satex:` directive typed half or wrong is reported, never the end of the run.
    #[test]
    fn no_directive_is_too_broken() {
        const OWN: [&str; 26] = [
            "assert", "assume", "{", "}", "[", "]", "(", ")", "\\", "<", ">", "=", "!", "!=", "<=", ",", "@", "pt",
            "type", "\\ifx", "#1", "defined", "count", "off", "%", "&&",
        ];
        for text in crate::util::broken(&OWN, 10, 10_000) {
            split_directive(&text);
            top_level_split(&text, ',');
            top_level_split(&text, 'é');
            comparison(&text);
        }
        let mut cfg = crate::Config::default();
        cfg.load.format = false;
        for text in crate::util::broken(&OWN, 8, 40) {
            let doc = format!("% satex: {text}\n% satex: assert{{{text}}}\n\\satex@assert{{{text}}}\n");
            crate::analyze(&doc, None, &cfg);
        }
    }
}
