//! Runs a BibTeX style: the stack language of a `.bst` file, by the rules of bibtex.web (BibTeX 0.99d).
//! Lines are not broken: TeX reads the break as the space that is there anyway.

use std::collections::HashMap;
use std::rc::Rc;

use super::{Entry, field, format_name, inherit, names};
use crate::engine::tex::{UNKNOWN_ANY, reserved};
use crate::project::config::Limits;

/// BibTeX counts and cuts bytes, so a value may hold half a character.
type Bytes = Rc<[u8]>;

#[derive(Clone)]
enum Value {
    Number(i64),
    Text(Bytes),
    /// A field the entry lacks.
    Missing,
    Function(Rc<[Step]>),
}

enum Step {
    Push(Value),
    Call(usize),
}

#[derive(Clone)]
enum Symbol {
    Builtin(Builtin),
    Function(Rc<[Step]>),
    Field(Rc<str>),
    /// A variable of each entry.
    Own(Value),
    Global(Value),
}

macro_rules! builtins {
    ($($name:literal $variant:ident,)*) => {
        #[derive(Clone, Copy)]
        enum Builtin { $($variant),* }
        const BUILTINS: &[(&str, Builtin)] = &[$(($name, Builtin::$variant)),*];
    };
}

builtins! {
    ">" Greater, "<" Less, "=" Equal, "+" Plus, "-" Minus, "*" Concatenate, ":=" Assign,
    "add.period$" AddPeriod, "call.type$" CallType, "change.case$" ChangeCase, "chr.to.int$" CharToNumber,
    "cite$" Cite, "duplicate$" Duplicate, "empty$" Empty, "format.name$" FormatName, "if$" If,
    "int.to.chr$" NumberToChar, "int.to.str$" NumberToText, "missing$" IsMissing, "newline$" Newline,
    "num.names$" CountNames, "pop$" Pop, "preamble$" Preamble, "purify$" Purify, "quote$" Quote, "skip$" Skip,
    "stack$" Stack, "substring$" Substring, "swap$" Swap, "text.length$" TextLength,
    "text.prefix$" TextPrefix, "top$" Top, "type$" Type, "warning$" Warning, "while$" While, "width$" Width,
    "write$" Write,
}

enum Command {
    Execute(usize),
    Iterate(usize),
    Reverse(usize),
    Read,
    Sort,
}

struct Program {
    symbols: Vec<Symbol>,
    known: HashMap<String, usize>,
    nesting: usize,
    commands: Vec<Command>,
}

/// A program BibTeX stops at or mends in a way satex does not follow.
struct Unfollowed;

type Followed<T> = Result<T, Unfollowed>;

/// Where BibTeX's own stack starts to grow (bibtex.web § 14), far past what a style needs.
const STACK: usize = 6000;

fn words(text: &str) -> Followed<Vec<&str>> {
    let mut words = Vec::new();
    let mut rest = text.trim_start();
    while let Some(first) = rest.chars().next() {
        let length = match first {
            '%' => {
                rest = rest.split_once('\n').map_or("", |(_, next)| next).trim_start();
                continue;
            }
            '{' | '}' => 1,
            '"' => rest[1..].find('"').ok_or(Unfollowed)? + 2,
            _ => rest.find(|c: char| c.is_whitespace() || "{}%\"".contains(c)).unwrap_or(rest.len()),
        };
        words.push(&rest[..length]);
        rest = rest[length..].trim_start();
    }
    Ok(words)
}

impl Program {
    fn read(text: &str, nesting: usize) -> Followed<Program> {
        let mut program = Program { symbols: Vec::new(), known: HashMap::new(), nesting, commands: Vec::new() };
        for (name, builtin) in BUILTINS {
            program.define(name, Symbol::Builtin(*builtin));
        }
        program.define("crossref", Symbol::Field("crossref".into()));
        program.define("sort.key$", Symbol::Own(Value::Text(Rc::default())));
        // bibtex.web § 14, as TeX Live builds it: no text here is longer
        for name in ["entry.max$", "global.max$"] {
            program.define(name, Symbol::Global(Value::Number(i64::from(i32::MAX))));
        }
        let words = words(text)?;
        let mut words = words.into_iter();
        while let Some(command) = words.next() {
            let number = Symbol::Global(Value::Number(0));
            let own_number = Symbol::Own(Value::Number(0));
            match command.to_ascii_lowercase().as_str() {
                "entry" => {
                    for name in names_in(&mut words)? {
                        program.define(name, Symbol::Field(name.to_ascii_lowercase().into()));
                    }
                    names_in(&mut words)?.iter().for_each(|name| program.define(name, own_number.clone()));
                    let text = Symbol::Own(Value::Text(Rc::default()));
                    names_in(&mut words)?.iter().for_each(|name| program.define(name, text.clone()));
                }
                "integers" => names_in(&mut words)?.iter().for_each(|name| program.define(name, number.clone())),
                "strings" => {
                    let text = Symbol::Global(Value::Text(Rc::default()));
                    names_in(&mut words)?.iter().for_each(|name| program.define(name, text.clone()));
                }
                "macro" => {
                    names_in(&mut words)?;
                    names_in(&mut words)?;
                }
                "function" => {
                    let name = name_in(&mut words)?;
                    let body = program.body(&mut words)?;
                    program.define(name, Symbol::Function(body));
                }
                "read" => program.commands.push(Command::Read),
                "sort" => program.commands.push(Command::Sort),
                run @ ("execute" | "iterate" | "reverse") => {
                    let function = program.find(name_in(&mut words)?)?;
                    program.commands.push(match run {
                        "execute" => Command::Execute(function),
                        "iterate" => Command::Iterate(function),
                        _ => Command::Reverse(function),
                    });
                }
                // BibTeX skips what follows a word that is no command, `\endinput` at the end for one
                _ if words.len() == 0 => {}
                _ => return Err(Unfollowed),
            }
        }
        Ok(program)
    }

    /// A name keeps what it was first defined as, as BibTeX has it.
    fn define(&mut self, name: &str, symbol: Symbol) {
        self.known.entry(name.to_ascii_lowercase()).or_insert(self.symbols.len());
        self.symbols.push(symbol);
    }

    /// The function that the style defines for an entry type.
    fn of_type(&self, name: &str) -> Option<usize> {
        self.find(name).ok().filter(|at| matches!(self.symbols[*at], Symbol::Function(_)))
    }

    /// Only names defined before: a function never reaches itself.
    fn find(&self, name: &str) -> Followed<usize> {
        self.known.get(&name.to_ascii_lowercase()).copied().ok_or(Unfollowed)
    }

    /// A function's body, from its `{` to its `}`.
    fn body<'w>(&self, words: &mut impl Iterator<Item = &'w str>) -> Followed<Rc<[Step]>> {
        if words.next() != Some("{") {
            return Err(Unfollowed);
        }
        let mut open = vec![Vec::new()];
        for word in words.by_ref() {
            let step = match word {
                "{" => {
                    if open.len() >= self.nesting {
                        return Err(Unfollowed);
                    }
                    open.push(Vec::new());
                    continue;
                }
                "}" => {
                    let body: Rc<[Step]> = open.pop().ok_or(Unfollowed)?.into();
                    if open.is_empty() {
                        return Ok(body);
                    }
                    Step::Push(Value::Function(body))
                }
                // BibTeX leaves an unknown name out
                _ => match self.step(word) {
                    Ok(step) => step,
                    Err(Unfollowed) => continue,
                },
            };
            open.last_mut().ok_or(Unfollowed)?.push(step);
        }
        Err(Unfollowed)
    }

    fn step(&self, word: &str) -> Followed<Step> {
        if let Some(text) = word.strip_prefix('"') {
            return Ok(Step::Push(text_value(text.trim_end_matches('"'))));
        }
        if let Some(number) = word.strip_prefix('#') {
            return Ok(Step::Push(Value::Number(number.parse().map_err(|_| Unfollowed)?)));
        }
        match word.strip_prefix('\'') {
            Some(name) => Ok(Step::Push(Value::Function([Step::Call(self.find(name)?)].into()))),
            None => Ok(Step::Call(self.find(word)?)),
        }
    }
}

fn names_in<'w>(words: &mut impl Iterator<Item = &'w str>) -> Followed<Vec<&'w str>> {
    if words.next() != Some("{") {
        return Err(Unfollowed);
    }
    let mut names = Vec::new();
    loop {
        match words.next().ok_or(Unfollowed)? {
            "}" => return Ok(names),
            name => names.push(name),
        }
    }
}

fn name_in<'w>(words: &mut impl Iterator<Item = &'w str>) -> Followed<&'w str> {
    names_in(words)?.first().copied().ok_or(Unfollowed)
}

fn text_value(text: impl AsRef<[u8]>) -> Value {
    Value::Text(text.as_ref().into())
}

fn readable(text: &[u8]) -> String {
    String::from_utf8_lossy(text).replace('\u{FFFD}', UNKNOWN_ANY.encode_utf8(&mut [0; 4]))
}

struct Run<'r> {
    program: &'r Program,
    globals: Vec<Symbol>,
    entries: Vec<(&'r Entry, HashMap<usize, Value>)>,
    current: Option<usize>,
    preamble: &'r str,
    stack: Vec<Value>,
    line: Vec<u8>,
    out: Vec<u8>,
    steps_left: u64,
    nesting_left: usize,
}

impl Run<'_> {
    fn number(&mut self) -> Option<i64> {
        match self.stack.pop() {
            Some(Value::Number(number)) => Some(number),
            _ => None,
        }
    }

    /// A text costs as many steps as it is long.
    fn text(&mut self) -> Option<Bytes> {
        let Some(Value::Text(text)) = self.stack.pop() else { return None };
        self.steps_left = self.steps_left.saturating_sub(text.len() as u64);
        Some(text)
    }

    /// Of an operand of the wrong kind BibTeX makes `0`.
    fn push_number(&mut self, number: Option<i64>) {
        self.stack.push(Value::Number(number.unwrap_or(0)));
    }

    /// Of an operand of the wrong kind BibTeX makes the empty text.
    fn push(&mut self, text: Option<impl AsRef<[u8]>>) {
        let text = text.as_ref().map_or(&[][..], AsRef::as_ref);
        self.steps_left = self.steps_left.saturating_sub(text.len() as u64);
        self.stack.push(text_value(text));
    }

    fn calculate(&mut self, operation: fn(i64, i64) -> i64) {
        let (right, left) = (self.number(), self.number());
        self.push_number(left.zip(right).map(|(left, right)| operation(left, right)));
    }

    fn rewrite<T: AsRef<[u8]>>(&mut self, change: impl Fn(&[u8]) -> T) {
        let text = self.text();
        self.push(text.map(|text| change(&text)));
    }

    fn entry(&self) -> Followed<&Entry> {
        Ok(self.entries[self.current.ok_or(Unfollowed)?].0)
    }

    fn apply(&mut self, function: Option<Value>) -> Followed<()> {
        match function {
            Some(Value::Function(steps)) => self.steps(&steps),
            _ => Err(Unfollowed),
        }
    }

    fn steps(&mut self, steps: &[Step]) -> Followed<()> {
        self.nesting_left = self.nesting_left.checked_sub(1).ok_or(Unfollowed)?;
        for step in steps {
            self.steps_left = self.steps_left.checked_sub(1).ok_or(Unfollowed)?;
            match step {
                Step::Push(value) => self.stack.push(value.clone()),
                Step::Call(symbol) => self.call(*symbol)?,
            }
            // a step leaves at most one value more
            if self.stack.len() > STACK {
                return Err(Unfollowed);
            }
        }
        self.nesting_left += 1;
        Ok(())
    }

    fn call(&mut self, symbol: usize) -> Followed<()> {
        match &self.globals[symbol] {
            Symbol::Builtin(builtin) => return self.builtin(*builtin),
            Symbol::Function(steps) => {
                let steps = steps.clone();
                return self.steps(&steps);
            }
            Symbol::Global(value) => self.stack.push(value.clone()),
            Symbol::Own(unset) => {
                let own = &self.entries[self.current.ok_or(Unfollowed)?].1;
                self.stack.push(own.get(&symbol).unwrap_or(unset).clone());
            }
            Symbol::Field(name) => {
                let value = field(self.entry()?, &[name]).map_or(Value::Missing, text_value);
                if let Value::Text(text) = &value {
                    self.steps_left = self.steps_left.saturating_sub(text.len() as u64);
                }
                self.stack.push(value);
            }
        }
        Ok(())
    }

    fn assign(&mut self) -> Followed<()> {
        let Some(Value::Function(target)) = self.stack.pop() else { return Err(Unfollowed) };
        let [Step::Call(symbol)] = *target else { return Err(Unfollowed) };
        let value = self.stack.pop().ok_or(Unfollowed)?;
        match (&mut self.globals[symbol], value) {
            (Symbol::Global(old @ Value::Number(_)), value @ Value::Number(_))
            | (Symbol::Global(old @ Value::Text(_)), value @ Value::Text(_)) => *old = value,
            (Symbol::Own(Value::Number(_)), value @ Value::Number(_))
            | (Symbol::Own(Value::Text(_)), value @ Value::Text(_)) => {
                self.entries[self.current.ok_or(Unfollowed)?].1.insert(symbol, value);
            }
            // BibTeX warns and leaves the variable as it is
            (Symbol::Global(_) | Symbol::Own(_), _) => {}
            _ => return Err(Unfollowed),
        }
        Ok(())
    }

    fn builtin(&mut self, builtin: Builtin) -> Followed<()> {
        match builtin {
            Builtin::Greater => self.calculate(|left, right| i64::from(left > right)),
            Builtin::Less => self.calculate(|left, right| i64::from(left < right)),
            Builtin::Plus => self.calculate(i64::saturating_add),
            Builtin::Minus => self.calculate(i64::saturating_sub),
            Builtin::Equal => {
                let equal = match (self.stack.pop(), self.stack.pop()) {
                    (Some(Value::Number(right)), Some(Value::Number(left))) => left == right,
                    (Some(Value::Text(right)), Some(Value::Text(left))) => left == right,
                    _ => false,
                };
                self.push_number(Some(i64::from(equal)));
            }
            Builtin::Concatenate => {
                let (right, left) = (self.text(), self.text());
                self.push(left.zip(right).map(|(left, right)| [&*left, &*right].concat()));
            }
            Builtin::Assign => self.assign()?,
            Builtin::AddPeriod => self.rewrite(with_period),
            Builtin::CallType => {
                let kind = self.entry()?.kind.clone();
                let function = self.program.of_type(&kind).or_else(|| self.program.of_type("default.type"));
                function.map_or(Ok(()), |function| self.call(function))?;
            }
            Builtin::ChangeCase => {
                let (case, text) = (self.text(), self.text());
                let case = case.zip(text);
                self.push(case.map(|(case, text)| change_case(&text, case.first().map(u8::to_ascii_lowercase))));
            }
            Builtin::CharToNumber => {
                let code = self.text().and_then(|text| text.first().copied().map(i64::from));
                self.push_number(code);
            }
            Builtin::Cite => {
                let key = self.entry()?.key.clone();
                self.push(Some(key));
            }
            Builtin::Duplicate => {
                let value = self.stack.last().ok_or(Unfollowed)?.clone();
                self.stack.push(value);
            }
            Builtin::Empty => {
                let empty = match self.stack.pop() {
                    Some(Value::Text(text)) => text.iter().all(u8::is_ascii_whitespace),
                    Some(Value::Missing) => true,
                    _ => false,
                };
                self.push_number(Some(i64::from(empty)));
            }
            Builtin::FormatName => {
                let (format, which, list) = (self.text(), self.number(), self.text());
                let list = list.map_or_else(Vec::new, |list| names(&readable(&list)));
                let name = which.and_then(|which| list.get(usize::try_from(which).ok()?.checked_sub(1)?));
                self.push(name.zip(format).map(|(name, format)| format_name(name, &readable(&format))));
            }
            Builtin::If => {
                let (no, yes, test) = (self.stack.pop(), self.stack.pop(), self.stack.pop());
                // of a test that is no number BibTeX runs neither side
                if let Some(Value::Number(test)) = test {
                    self.apply(if test > 0 { yes } else { no })?;
                }
            }
            Builtin::NumberToChar => {
                let code = self.number().and_then(|code| u8::try_from(code).ok());
                self.push(code.map(|code| [code]));
            }
            Builtin::NumberToText => {
                let number = self.number();
                self.push(number.map(|number| number.to_string()));
            }
            Builtin::IsMissing => {
                let missing = matches!(self.stack.pop(), Some(Value::Missing));
                self.push_number(Some(i64::from(missing)));
            }
            Builtin::Newline => {
                self.out.extend_from_slice(self.line.trim_ascii_end());
                self.out.push(b'\n');
                self.line.clear();
            }
            Builtin::CountNames => {
                let count = self.text().map(|list| names(&readable(&list)).len() as i64);
                self.push_number(count);
            }
            Builtin::Pop | Builtin::Top | Builtin::Warning => _ = self.stack.pop(),
            Builtin::Preamble => self.push(Some(self.preamble)),
            Builtin::Purify => self.rewrite(purified),
            Builtin::Quote => self.push(Some("\"")),
            Builtin::Skip => {}
            Builtin::Stack => self.stack.clear(),
            Builtin::Substring => {
                let (length, start, text) = (self.number(), self.number(), self.text());
                let part = start.zip(length);
                self.push(text.zip(part).map(|(text, (start, length))| substring(&text, start, length).to_vec()));
            }
            Builtin::Swap => {
                let (top, below) = (self.stack.pop().ok_or(Unfollowed)?, self.stack.pop().ok_or(Unfollowed)?);
                self.stack.extend([top, below]);
            }
            Builtin::TextLength => {
                let count = self.text().map(|text| letters(&text).len() as i64);
                self.push_number(count);
            }
            Builtin::TextPrefix => {
                let (count, text) = (self.number(), self.text());
                let count = count.map(|count| usize::try_from(count).unwrap_or(0));
                self.push(text.zip(count).map(|(text, count)| prefix(&text, count)));
            }
            Builtin::Type => {
                let kind = self.entry()?.kind.clone();
                self.push(self.program.of_type(&kind).is_some().then_some(kind));
            }
            Builtin::While => {
                let (body, test) = (self.stack.pop(), self.stack.pop());
                loop {
                    self.apply(test.clone())?;
                    if self.number().is_none_or(|test| test <= 0) {
                        break;
                    }
                    self.apply(body.clone())?;
                }
            }
            Builtin::Width => {
                let width = self.text().map(|text| text_width(&text));
                self.push_number(width);
            }
            Builtin::Write => {
                let text = self.text();
                self.line.extend_from_slice(text.as_deref().unwrap_or_default());
            }
        }
        Ok(())
    }

    fn command(&mut self, command: &Command) -> Followed<()> {
        let count = self.entries.len();
        match command {
            Command::Read => {}
            Command::Execute(function) => self.run(*function, None)?,
            Command::Iterate(function) => (0..count).try_for_each(|entry| self.run(*function, Some(entry)))?,
            Command::Reverse(function) => (0..count).rev().try_for_each(|entry| self.run(*function, Some(entry)))?,
            Command::Sort => {
                let key = self.program.find("sort.key$")?;
                let sort_key = |own: &HashMap<usize, Value>| match own.get(&key) {
                    Some(Value::Text(text)) => text.clone(),
                    _ => Rc::default(),
                };
                self.entries.sort_by_key(|(_, own)| sort_key(own));
            }
        }
        Ok(())
    }

    /// Each run starts with an empty stack.
    fn run(&mut self, function: usize, entry: Option<usize>) -> Followed<()> {
        self.stack.clear();
        self.current = entry;
        self.call(function)
    }
}

/// `add.period$`: a full stop unless the text is empty or ends with one, whatever braces follow it.
fn with_period(text: &[u8]) -> Vec<u8> {
    let last = text.iter().rfind(|b| **b != b'}');
    let ended = text.is_empty() || last.is_some_and(|b| b".?!".contains(b));
    [text, if ended { b"" } else { b"." }].concat()
}

/// The part of `text` from its `start`-th byte on, counted from the end when negative.
fn substring(text: &[u8], start: i64, length: i64) -> &[u8] {
    let (size, length) = (text.len(), usize::try_from(length).unwrap_or(0));
    let skipped = usize::try_from(start.unsigned_abs()).unwrap_or(usize::MAX);
    match (skipped, start > 0) {
        (0, _) => &[],
        (skipped, _) if skipped > size => &[],
        (skipped, true) => &text[skipped - 1..(skipped - 1).saturating_add(length).min(size)],
        (skipped, false) => {
            let end = size - skipped + 1;
            &text[end.saturating_sub(length)..end]
        }
    }
}

/// The letters `text.length$` counts: a special character `{\…}` is one, other braces are none.
fn letters(text: &[u8]) -> Vec<&[u8]> {
    let mut letters = Vec::new();
    let (mut at, mut depth) = (0, 0_usize);
    while at < text.len() {
        let start = at;
        at += 1;
        match text[start] {
            b'{' if depth == 0 && text.get(at) == Some(&b'\\') => {
                at = special_end(text, start);
                letters.push(&text[start..at]);
            }
            b'{' => depth += 1,
            b'}' => depth = depth.saturating_sub(1),
            _ => letters.push(&text[start..at]),
        }
    }
    letters
}

/// Where the group that opens at `start` is over.
fn special_end(text: &[u8], start: usize) -> usize {
    let mut depth = 0;
    let close = text[start..].iter().position(|b| {
        depth += match b {
            b'{' => 1,
            b'}' => -1,
            _ => 0,
        };
        depth == 0
    });
    close.map_or(text.len(), |close| start + close + 1)
}

/// The first `count` letters, with the braces that are then still open closed.
fn prefix(text: &[u8], count: usize) -> Vec<u8> {
    let Some(last) = count.checked_sub(1) else { return Vec::new() };
    let letters = letters(text);
    let Some(last) = letters.get(last) else { return text.to_vec() };
    let end = last.as_ptr() as usize - text.as_ptr() as usize + last.len();
    let kept = &text[..end];
    let count = |brace: u8| kept.iter().filter(|b| **b == brace).count();
    let open = count(b'{').saturating_sub(count(b'}'));
    [kept, &b"}".repeat(open)].concat()
}

/// The control sequences that are letters themselves (bibtex.web § 338).
const FOREIGN: [&str; 13] = ["i", "j", "o", "O", "l", "L", "aa", "AA", "ae", "AE", "oe", "OE", "ss"];

/// The parts of a special character: each control sequence, and each other byte.
fn special_parts(special: &[u8]) -> Vec<&[u8]> {
    let mut parts = Vec::new();
    let mut rest = special;
    while let Some(first) = rest.first() {
        let command = *first == b'\\';
        let name = if command { rest[1..].iter().take_while(|b| b.is_ascii_alphabetic()).count() } else { 0 };
        let (part, after) = rest.split_at(1 + name);
        parts.push(part);
        rest = after;
    }
    parts
}

fn foreign(part: &[u8]) -> Option<&'static str> {
    let name = part.strip_prefix(b"\\")?;
    FOREIGN.into_iter().find(|letter| letter.as_bytes() == name)
}

/// `t` keeps the first letter and the one after a colon and white space, `l` none, `u` raises all.
fn change_case(text: &[u8], case: Option<u8>) -> Vec<u8> {
    let raise = match case {
        Some(b'u') => true,
        Some(b't' | b'l') => false,
        _ => return text.to_vec(),
    };
    let cased = |part: &[u8]| if raise { part.to_ascii_uppercase() } else { part.to_ascii_lowercase() };
    let mut out = Vec::new();
    let (mut at, mut depth, mut colon) = (0, 0_usize, false);
    while at < text.len() {
        let start = at;
        let titled = case == Some(b't') && (start == 0 || colon && text[start - 1].is_ascii_whitespace());
        at += 1;
        match text[start] {
            b'{' if depth == 0 && text.get(at) == Some(&b'\\') => {
                at = special_end(text, start);
                for part in special_parts(&text[start..at]) {
                    match foreign(part) {
                        _ if titled => out.extend_from_slice(part),
                        Some("i" | "j" | "ss") if raise => out.extend_from_slice(&cased(&part[1..])),
                        Some(_) => out.extend(cased(part)),
                        None if part.starts_with(b"\\") => out.extend_from_slice(part),
                        None => out.extend(cased(part)),
                    }
                }
                colon = false;
                continue;
            }
            b'{' => depth += 1,
            b'}' => depth = depth.saturating_sub(1),
            b':' if depth == 0 => colon = true,
            _ => {}
        }
        let byte = &text[start..at];
        out.extend(if titled || depth > 0 { byte.to_vec() } else { cased(byte) });
        colon = byte == b":" || colon && byte[0].is_ascii_whitespace();
    }
    out
}

/// Letters, digits and spaces, without the commands of special characters.
fn purified(text: &[u8]) -> Vec<u8> {
    let kept = |b: &u8| b.is_ascii_alphanumeric() || !b.is_ascii();
    let mut out = Vec::new();
    for letter in letters(text) {
        if letter.starts_with(b"{\\") {
            for part in special_parts(letter) {
                match foreign(part) {
                    Some("aa" | "AA") => out.push(part[1]),
                    Some(name) => out.extend_from_slice(name.as_bytes()),
                    None => out.extend(part.iter().filter(|b| part.len() == 1 && kept(b))),
                }
            }
        } else if letter[0].is_ascii_whitespace() || b"-~".contains(&letter[0]) {
            out.push(b' ');
        } else {
            out.extend(letter.iter().filter(|b| kept(b)));
        }
    }
    out
}

/// The width of `cmr10`'s characters from the space on, in hundredths of a point (bibtex.web § 35).
const WIDTHS: [i64; 95] = [
    278, 278, 500, 833, 500, 833, 778, 278, 389, 389, 500, 778, 278, 333, 278, 500, 500, 500, 500, 500, 500, 500, 500,
    500, 500, 500, 278, 278, 278, 778, 472, 472, 778, 750, 708, 722, 764, 681, 653, 785, 750, 361, 514, 778, 625, 917,
    750, 778, 681, 778, 736, 556, 722, 750, 750, 1028, 750, 750, 611, 278, 500, 278, 500, 278, 278, 500, 556, 444, 556,
    444, 306, 500, 556, 278, 306, 528, 278, 833, 556, 500, 556, 528, 392, 394, 389, 556, 528, 722, 528, 528, 444, 500,
    1000, 500, 500,
];

/// `width$` counts the braces that are not part of a special character too.
fn text_width(text: &[u8]) -> i64 {
    let braces = |text: &[u8]| text.iter().filter(|b| b"{}".contains(b)).count() as i64;
    let of = |letter: &[u8]| width(letter) - if letter.starts_with(b"{\\") { 500 * braces(letter) } else { 0 };
    500 * braces(text) + letters(text).into_iter().map(of).sum::<i64>()
}

fn width(letter: &[u8]) -> i64 {
    let byte = |b: &u8| b.checked_sub(b' ').and_then(|at| WIDTHS.get(usize::from(at))).copied().unwrap_or(0);
    if !letter.starts_with(b"{\\") {
        return letter.iter().map(byte).sum();
    }
    let part = |part: &[u8]| match foreign(part) {
        Some("ss") => 500,
        Some("ae") => 722,
        Some("oe") => 778,
        Some("AE") => 903,
        Some("OE") => 1014,
        Some(name) => byte(&name.as_bytes()[0]),
        None if part.len() == 1 && !b"{}".contains(&part[0]) => byte(&part[0]),
        None => 0,
    };
    let mut command = false;
    let spaced = |part: &&[u8]| {
        // the white space that ends a command's name is not typeset
        let skipped = command && part[0].is_ascii_whitespace();
        command = skipped || part[0] == b'\\';
        !skipped
    };
    special_parts(letter).into_iter().filter(spaced).map(part).sum()
}

/// The entries BibTeX lists: a parent is among them if it is cited or [`MIN_CROSSREFS`] of the others name it. Only
/// then its children keep their `crossref`.
pub fn with_parents(cited: &[Entry], known: &[Entry]) -> Vec<Entry> {
    const MIN_CROSSREFS: usize = 2;
    let parent = |entry: &Entry| {
        let key = field(entry, &["crossref"])?;
        known.iter().find(|parent| parent.key.eq_ignore_ascii_case(key))
    };
    let mut listed = cited.to_vec();
    for entry in cited {
        let Some(parent) = parent(entry) else { continue };
        let names_it =
            |other: &&Entry| field(other, &["crossref"]).is_some_and(|key| key.eq_ignore_ascii_case(&parent.key));
        let is_listed = listed.iter().any(|other| other.key.eq_ignore_ascii_case(&parent.key));
        if !is_listed && cited.iter().filter(names_it).count() >= MIN_CROSSREFS {
            listed.push(parent.clone());
        }
    }
    let same_name = |_: &str, _: &str, name: &str| vec![name.to_string()];
    let made = listed.iter().map(|entry| {
        let mut own = inherit(entry, known, same_name);
        own.fields.retain(|(name, _)| name != "crossref");
        let kept = parent(entry).filter(|parent| listed.iter().any(|e| e.key.eq_ignore_ascii_case(&parent.key)));
        own.fields.extend(kept.map(|parent| ("crossref".to_string(), parent.key.clone())));
        own
    });
    made.collect()
}

/// The `.bbl` that the style writes of the entries, or `None` where satex does not follow it.
pub fn bbl(style: &str, entries: &[&Entry], preamble: &str, limits: &Limits) -> Option<String> {
    let unknown = |entry: &&Entry| entry.fields.iter().any(|(_, value)| value.contains(reserved));
    if style.contains(reserved) || entries.iter().any(unknown) {
        return None;
    }
    let nesting = usize::from(limits.expansion_depth);
    let program = Program::read(style, nesting).ok()?;
    let mut run = Run {
        globals: program.symbols.clone(),
        program: &program,
        entries: entries.iter().map(|entry| (*entry, HashMap::new())).collect(),
        current: None,
        preamble,
        stack: Vec::new(),
        line: Vec::new(),
        out: Vec::new(),
        steps_left: limits.text_line_steps,
        nesting_left: nesting,
    };
    program.commands.iter().try_for_each(|command| run.command(command)).ok()?;
    run.out.extend_from_slice(run.line.trim_ascii_end());
    Some(readable(&run.out))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(style: &str, field: &str) -> Option<String> {
        let entry = format!("@misc{{k, title = {{{field}}}}}");
        let entries = super::super::database([entry.as_str()], crate::plugins::bib::Backend::Bibtex, &[]).0;
        let limits = Limits { text_line_steps: 100_000, ..Limits::default() };
        let style = format!("ENTRY {{title}}{{}}{{}} {style}");
        bbl(&style, &entries.iter().collect::<Vec<_>>(), "", &limits)
    }

    #[test]
    fn a_style_that_does_not_end_is_not_followed() {
        let endless = [
            "FUNCTION {f} { { #1 } { } while$ } READ EXECUTE {f}",
            "FUNCTION {f} { { #1 } { title } while$ } READ ITERATE {f}",
            "STRINGS {s} FUNCTION {f} { title 's := { #1 } { s s * 's := } while$ } READ ITERATE {f}",
            "FUNCTION {misc} { call.type$ } READ ITERATE {misc}",
            "FUNCTION {misc} { call.type$ call.type$ } READ ITERATE {misc}",
        ];
        for style in endless {
            assert_eq!(run(style, "A long title"), None, "{style}");
        }
        let deep = format!("FUNCTION {{f}} {{{}{} }} READ", " {".repeat(600), " }".repeat(600));
        assert_eq!(run(&deep, ""), None);
    }

    #[test]
    fn a_name_keeps_its_first_meaning() {
        let style = r#"FUNCTION {f} { "a" write$ } FUNCTION {f} { "b" write$ } FUNCTION {skip$} { "c" write$ }
            READ EXECUTE {f} EXECUTE {skip$}"#;
        assert_eq!(run(style, "").as_deref(), Some("a"));
    }

    /// As `bibtex` 0.99d writes them.
    #[test]
    fn braces_have_a_width_outside_special_characters() {
        let style = r#"FUNCTION {f} { "{Orc}21" width$ int.to.str$ write$ " " write$ "{\relax  A b}{\ss  x}" width$
            int.to.str$ write$ } READ EXECUTE {f}"#;
        assert_eq!(run(style, "").as_deref(), Some("3614 2612"));
    }

    #[test]
    fn an_unknown_value_gives_no_list() {
        assert_eq!(run("READ", &UNKNOWN_ANY.to_string()), None);
    }

    #[test]
    fn no_style_is_too_broken() {
        let entries =
            super::super::database(["@misc{k, title = {A {\\'e} b}}"], crate::plugins::bib::Backend::Bibtex, &[]).0;
        let own = ["{", "}", "'t", "t", "n", "'n", "title", "'s", "s", "#3", "#-9", "\"a {\\'E} and b\"", " "];
        let pieces: Vec<&str> = own.into_iter().chain(BUILTINS.iter().map(|(name, _)| *name)).collect();
        let limits = Limits { text_line_steps: 10_000, ..Limits::default() };
        for text in crate::util::broken(&pieces, 30, 20_000) {
            let text = text.replace('$', "$ ");
            let style =
                format!("ENTRY {{title}}{{n}}{{t}} STRINGS {{s}} FUNCTION {{f}} {{ {text} }} READ ITERATE {{f}} SORT");
            for style in [style, text] {
                bbl(&style, &entries.iter().collect::<Vec<_>>(), "", &limits);
            }
        }
    }
}
