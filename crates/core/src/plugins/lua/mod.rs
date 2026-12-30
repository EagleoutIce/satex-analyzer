//! Lua in a LuaTeX run (LuaTeX manual, "Lua related primitives", "Catcode tables"). What a chunk that does not finish
//! may have done to TeX is unknown ([`reach`]).

use crate::analysis::facts::Code;
use crate::analysis::facts::{Load, LoadStatus};
use crate::analysis::machine::{LateLua, LateRun, Machine, Unk, Whatsit};
use crate::engine::builtins::{LoadKind, LuaOp, OccKind, Primitive};
use crate::engine::tex::{Catcode, CatcodeTable, LineState, Meaning, Span, Sym, Tok, Token};
use crate::engine::value::Value;
use crate::fixed::HashSet;
pub use run::{UNREAD, in_step};
pub use satex_tex::plugins::lua::*;
use std::path::{Path, PathBuf};
use std::rc::Rc;

mod loader;

mod reach;

pub mod run;

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Lua {
    read: HashSet<PathBuf>,
    #[serde(skip)]
    pub(super) state: Option<mlua::Lua>,
    /// What gives the state again where a copy of the run has none of its own.
    #[serde(with = "crate::fixed::shared::opt")]
    pub(super) past: Option<Rc<run::Past>>,
    pub(super) depth: usize,
    #[serde(skip)]
    pub(super) written: Option<(Span, bool)>,
    /// The state is made again from [`run::Record`] when the first Lua runs.
    pub sandboxed: bool,
}

impl Lua {
    pub fn live(&self) -> bool {
        self.state.is_some() || self.past.is_some()
    }

    /// Whether another process can go on from here.
    pub fn writable(&self) -> bool {
        self.state.is_none() || self.past.is_some()
    }
}

pub fn fresh(m: &mut Machine) {
    let dumped = Rc::new(run::dump(m));
    m.lua = Lua::default();
    m.out.lua = run::Record::of(dumped);
    run::fresh(m);
}

impl Lua {
    pub fn files(&self) -> Vec<PathBuf> {
        let mut files: Vec<PathBuf> = self.read.iter().cloned().collect();
        files.sort();
        files
    }

    pub fn set_files(&mut self, files: Vec<PathBuf>) {
        self.read = files.into_iter().collect();
    }
}

const MODULE_DEPTH: usize = 8;

pub fn primitive(m: &mut Machine, op: LuaOp, by: Sym, span: Span) {
    match op {
        LuaOp::Direct | LuaOp::Late => {
            // tex.web § 473
            if m.scan_left_brace() {
                m.unread_uncounted(Token::new(Tok::Chr('{', Catcode::Begin), span));
            }
            let code = run::general_text(m, true);
            let text: Vec<Span> =
                code.iter().filter(|t| !matches!(t.tok, Tok::Chr(c, _) if c.is_whitespace())).map(|t| t.span).collect();
            let of_document = text.iter().copied().find(|s| m.own_file(s.file));
            let whole = text.iter().all(|s| m.own_file(s.file));
            let code = without_par(m, &code);
            let code = run::code(m, &code);
            let late = op == LuaOp::Late;
            m.occurrence(OccKind::Lua, code.trim().to_string(), late.then(|| "latelua".to_string()), span);
            if late {
                for module in &Chunk::read(&code).modules {
                    load(m, module, span);
                }
                if m.own_file(span.file) {
                    run::late(m, &code, span);
                }
                m.defer(Whatsit::Lua { code: LateLua::Chunk(code.into()), by, span });
                return;
            }
            m.lua.written = of_document.map(|at| (at, whole));
            match run::chunk(m, &code, span) {
                Some((tokens, unknown)) => {
                    if unknown {
                        m.note_gap(Code::LuaOutput, by, span);
                    }
                    put_back(m, tokens);
                }
                None => {
                    m.adds_anything();
                    unfinished(m, &code, span, 0);
                    let (_, of) = may_have_run(m, by, &run::Code::Chunk(&code), span);
                    m.note_gap(Code::LuaOutput, by, span);
                    let unknown = m.unknown_text(of, span);
                    m.push_tokens(Rc::from(vec![unknown]));
                }
            }
        }
        LuaOp::Escape => {
            let text = run::general_text(m, true);
            let escaped = escape(&crate::engine::tex::lua_string(&text, &m.out.interner));
            let tokens = string_tokens(&escaped, span);
            m.push_tokens(Rc::from(tokens));
        }
        LuaOp::InitCatcodes => {
            if let Some(n) = scan_table(m, by, span) {
                store(m, n, &CatcodeTable::initex());
            }
        }
        LuaOp::SaveCatcodes => {
            if let Some(n) = scan_table(m, by, span) {
                let table = m.catcodes.clone();
                store(m, n, &table);
            }
        }
        LuaOp::SelectCatcodes => {
            m.read_equals();
            if let Some(n) = scan_table(m, by, span) {
                select(m, n, by, span);
            }
        }
        LuaOp::Call { bytecode, .. } => {
            let n = m.scan_int();
            if !call(m, n, bytecode, by, span) {
                m.adds_anything();
            }
        }
        LuaOp::LateCall => {
            let n = m.scan_int();
            m.defer(Whatsit::Lua { code: LateLua::Function(n), by, span });
        }
        LuaOp::Def => {
            let span = m.definition_site(span);
            let protected = m.prefixes.protected;
            let Some(name) = m.read_r_token() else { return };
            m.read_equals();
            let meaning = match m.scan_int().and_then(|n| u32::try_from(n).ok()) {
                Some(id) => Meaning::Primitive(Primitive::LuaCall { id, protected }),
                None => Meaning::Unknown,
            };
            m.define(name, meaning, by, crate::engine::builtins::DefMode::Declare, span);
        }
    }
}

fn scan_table(m: &mut Machine, by: Sym, span: Span) -> Option<i64> {
    let mut n = m.scan_number();
    if n.is_none() {
        let parts = m.take_index().filter(|parts| parts.len() > 1 && parts.iter().all(|p| p.lo == p.hi));
        if let Some(parts) = parts {
            m.split(by, span, parts.len(), |_, arm| {
                n = Some(parts[arm].lo);
                true
            });
        }
        if n.is_none() {
            m.note_gap(Code::CatcodeTable, by, span);
        }
    }
    n
}

fn select(m: &mut Machine, n: i64, by: Sym, span: Span) {
    let slot = m.intern("catcodetable");
    m.split_values(slot, span);
    match m.int_parameter("catcodetable") {
        Some(current) => {
            let table = m.catcodes.clone();
            store(m, current, &table);
        }
        None => m.note_gap(Code::CatcodeTable, by, span),
    }
    let global = m.prefixes.global;
    m.env.set_value(slot, Value::Int(n), global);
    let table = stored(m, n);
    let held = table_slot(m, n);
    if table.is_none() && m.env.get(held).is_some() {
        m.note_gap(Code::CatcodeTable, by, span);
    }
    if let Some(table) = table {
        let changed = m.catcodes.disagreements(&table);
        changed.iter().for_each(|&c| m.env.save_catcode(c, &mut m.catcodes, global.then_some(true)));
        m.catcodes.take_table(table);
    }
}

fn table_slot(m: &mut Machine, n: i64) -> Sym {
    m.intern(&format!("catcodetable {n}"))
}

fn store(m: &mut Machine, n: i64, table: &CatcodeTable) {
    let slot = table_slot(m, n);
    let deltas: Vec<Token> = (table.changes(&CatcodeTable::latex()).into_iter())
        .flat_map(|(c, cats)| {
            let cats = (0..16).filter(move |k| cats & 1 << k != 0).filter_map(Catcode::from_u8);
            cats.map(move |cat| Token::new(Tok::Chr(c, cat), Span::default()))
        })
        .collect();
    let mut binding = crate::engine::env::Binding::builtin(crate::engine::tex::Meaning::Primitive(
        crate::engine::builtins::Primitive::Relax,
    ));
    binding.value = Value::Toks(Rc::from(deltas));
    m.env.set(slot, binding, true);
}

fn stored(m: &mut Machine, n: i64) -> Option<CatcodeTable> {
    let slot = table_slot(m, n);
    let lists = m.env.read_value(slot)?.value.token_lists()?;
    let tables = lists.iter().map(|deltas| {
        let mut table = CatcodeTable::latex();
        for same in deltas.chunk_by(|a, b| matches!((a.tok, b.tok), (Tok::Chr(a, _), Tok::Chr(b, _)) if a == b)) {
            if let Tok::Chr(c, _) = same[0].tok {
                table.set_may(c, same.iter().filter_map(Token::cat).fold(0, |cats, cat| cats | 1 << cat as u8));
            }
        }
        table
    });
    tables.reduce(|mut a, b| {
        a.join(&b);
        a
    })
}

/// textoken.w `tokenlist_to_luastring` leaves out each `\par`, so a blank line in a chunk is no error.
pub(super) fn without_par(m: &mut Machine, text: &[Token]) -> Vec<Token> {
    let par = Tok::Cs(m.intern("par"));
    text.iter().copied().filter(|t| t.tok != par).collect()
}

fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\'' => out.push_str("\\'"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            c => out.push(c),
        }
    }
    out
}

/// tex.web § 464
fn string_tokens(text: &str, span: Span) -> Vec<Token> {
    text.chars()
        .map(|c| {
            let cat = if c == ' ' { Catcode::Space } else { Catcode::Other };
            Token::new(Tok::Chr(c, cat), span)
        })
        .collect()
}

pub(super) fn print_tokens(
    m: &mut Machine,
    print: &Print,
    last: bool,
    state: &mut LineState,
    span: Span,
) -> Vec<Token> {
    let plain = print.table == Some(-2);
    let table = match plain {
        true => Some(CatcodeTable::strings()),
        false => print.table.filter(|&n| n >= 0).and_then(|n| stored(m, n)),
    };
    let saved = table.map(|table| std::mem::replace(&mut *m.catcodes, table));
    let mut tokens = Vec::new();
    for (i, text) in print.strings.iter().enumerate() {
        let last = last && i + 1 == print.strings.len();
        let feed = |c: &char| plain && matches!(c, '\n' | '\r');
        for part in text.split_inclusive(|c| feed(&c)) {
            let end = part.chars().last().filter(feed);
            let part = &part[..part.len() - end.map_or(0, char::len_utf8)];
            tokens.extend(m.tokenize_printed(part, print.lines && end.is_none(), last || plain, state));
            if let Some(c) = end {
                *state = LineState::Middle;
                tokens.push(Token::new(Tok::Chr(c, Catcode::Other), span));
            }
        }
        if text.is_empty() && print.lines {
            tokens.extend(m.tokenize_printed(text, true, last || plain, state));
        }
    }
    if let Some(saved) = saved {
        *m.catcodes = saved;
    }
    tokens.iter_mut().for_each(|t| t.span = span);
    tokens
}

pub(super) fn load(m: &mut Machine, module: &Module, span: Span) -> Option<(PathBuf, crate::engine::tex::FileId)> {
    let path = find(m, module, span);
    let status = if path.is_some() { LoadStatus::Read } else { LoadStatus::NotFollowed };
    let file = path.as_ref().map(|path| m.register_file(path.display().to_string(), LoadKind::Lua));
    let load_depth =
        m.out.facts.loads.iter().rev().find(|load| load.file == Some(span.file)).map_or(0, |load| load.depth + 1);
    let by = m.package();
    m.out.facts.loads.push(Load {
        name: module.name.clone(),
        kind: LoadKind::Lua,
        options: Vec::new(),
        span,
        by,
        file,
        path: path.as_ref().map(|p| p.display().to_string()),
        status,
        required: None,
        provided: None,
        depth: load_depth,
        certain: m.exact(),
        call: None,
    });
    let path = path?;
    m.note_opened(&path.display().to_string());
    m.lua.read.insert(path.clone());
    Some((path, file?))
}

fn unfinished(m: &mut Machine, code: &str, span: Span, depth: usize) {
    let chunk = Chunk::read(code);
    undefine(m, code, code);
    if depth >= MODULE_DEPTH {
        return;
    }
    for module in &chunk.modules {
        if m.out.facts.loads.iter().any(|l| l.kind == LoadKind::Lua && l.name == module.name) {
            continue;
        }
        let Some((path, file)) = load(m, module, span) else { continue };
        let Ok(text) = crate::project::overlay::read_to_string(&path) else { continue };
        unfinished(m, &text, Span::new(file, 1, 1), depth + 1);
    }
}

fn may_have_run(m: &mut Machine, by: Sym, code: &run::Code, span: Span) -> (Rc<reach::Reached>, Unk<'static>) {
    let reached = run::reached(m, code, &[]);
    for name in &reached.defines {
        let sym = m.intern_named(name);
        m.env.set(sym, crate::engine::env::Binding::builtin(Meaning::Unknown), true);
    }
    m.lua_may_have_set(&reached.sets, by, span);
    let of = stands_for(m, &reached, span);
    if reached.moves {
        m.change_directory(by, span);
    }
    (reached, of)
}

fn may_print(m: &mut Machine, code: &run::Code, span: Span) -> Unk<'static> {
    let reached = run::reached(m, code, &[]);
    stands_for(m, &reached, span)
}

fn stands_for(m: &mut Machine, reached: &reach::Reached, span: Span) -> Unk<'static> {
    let mut texts = Vec::new();
    for text in &reached.texts {
        texts.push(m.tokenize_at(text, span));
        let saved = std::mem::take(&mut *m.catcodes);
        texts.push(m.tokenize_at(text, span));
        *m.catcodes = saved;
    }
    for name in &reached.names {
        let sym = m.intern_named(name);
        if m.env.is_defined(sym) {
            texts.push(vec![Token::new(Tok::Cs(sym), span)]);
        }
    }
    let code = texts.iter().flatten().any(|t| t.cs().is_some());
    m.may_stand_for(texts);
    if code { Unk::Code } else { Unk::Any }
}

const PRINTED: &str = "lua late text";

fn put_back(m: &mut Machine, mut tokens: Vec<Token>) {
    if !tokens.is_empty() && m.out.interner.lookup(PRINTED).is_some() {
        let slot = m.intern(PRINTED);
        let waits = m.env.read_value(slot).map(|b| b.value.clone());
        if let Some(waits) = waits.filter(|v| !matches!(v, Value::Int(0))) {
            m.env.set_value(slot, Value::Int(0), true);
            let text = match waits {
                Value::Toks(text) => text.to_vec(),
                _ => vec![m.unknown_text(Unk::Code, Span::default())],
            };
            tokens.splice(..0, text);
        }
    }
    m.push_tokens(Rc::from(tokens));
}

impl LateRun for LateLua {
    fn shipped(&self, m: &mut Machine, by: Sym, span: Span) {
        let origin;
        let code = match self {
            LateLua::Chunk(code) => run::Code::Chunk(code),
            LateLua::Function(id) => {
                origin = id.and_then(|id| run::origin(m, id, false));
                match &origin {
                    Some(origin) => run::Code::Function(origin),
                    None => return m.note_gap(Code::LuaFunction, by, span),
                }
            }
        };
        let (reached, of) = may_have_run(m, by, &code, span);
        run::may_have_written(m, &reached.writes);
        if reached.prints {
            let slot = m.intern(PRINTED);
            let text = m.unknown_text(of, span);
            m.env.set_value(slot, Value::Toks(Rc::from(vec![text])), true);
        }
    }
}

pub(super) fn undefine(m: &mut Machine, code: &str, rest: &str) {
    let named: HashSet<String> =
        lex(rest).into_iter().filter_map(|t| t.strip_prefix('"').map(str::to_string)).collect();
    for name in Chunk::read(code).defines.into_iter().filter(|n| named.contains(n)) {
        let sym = m.intern_named(&name);
        m.env.set(sym, crate::engine::env::Binding::builtin(crate::engine::tex::Meaning::Unknown), true);
    }
}

/// Lua manual § 6.3
fn find(m: &mut Machine, module: &Module, span: Span) -> Option<PathBuf> {
    let names: Vec<String> = match module.file {
        true => vec![module.name.clone()],
        false => {
            let name = module.name.strip_suffix(".lua").unwrap_or(&module.name);
            vec![format!("{name}.lua"), format!("{}.lua", name.replace('.', "/"))]
        }
    };
    let here = crate::project::paths::dir_of(Path::new(m.out.file_name(span.file)));
    let mut dirs: Vec<PathBuf> = vec![here];
    dirs.push(m.base().to_path_buf());
    dirs.extend(m.cfg.search_paths.iter().cloned());
    dirs.extend(m.out.project.search_paths());
    let near = names
        .iter()
        .flat_map(|name| dirs.iter().map(move |dir| dir.join(name)))
        .find(|path| crate::project::overlay::is_file(path));
    if near.is_some() && !m.capturing_package() {
        return near;
    }
    let base = m.base().to_path_buf();
    let found = names.iter().find_map(|name| m.resolver_mut().resolve(name, LoadKind::Lua, &base));
    if near.is_some() && near != found {
        m.spoil_recording("a lookup does not find its Lua module");
    }
    near.or(found)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Module {
    pub name: String,
    pub file: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Print {
    pub lines: bool,
    pub table: Option<i64>,
    pub strings: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Chunk {
    pub modules: Vec<Module>,
    pub defines: Vec<String>,
}

impl Chunk {
    pub fn read(code: &str) -> Chunk {
        let tokens = lex(code);
        let mut modules = Vec::new();
        for (at, token) in tokens.iter().enumerate() {
            if matches!(token.as_str(), "require" | "dofile" | "loadfile")
                && let Some(name) = argument(&tokens, at + 1)
            {
                modules.push(Module { name, file: token != "require" });
            }
        }
        let defines = defined_names(&tokens);
        Chunk { modules, defines }
    }
}

const DEFINING: [&str; 3] = ["set_lua", "set_macro", "set_char"];

fn is_name(token: &str) -> bool {
    token.chars().next().is_some_and(|c| c.is_alphabetic() || c == '_')
}

fn defining_call(tokens: &[String], at: usize, definers: &HashSet<String>) -> Option<usize> {
    let after = if tokens[at] == "token"
        && tokens.get(at + 1).is_some_and(|t| t == ".")
        && tokens.get(at + 2).is_some_and(|t| DEFINING.contains(&t.as_str()))
    {
        at + 3
    } else if definers.contains(&tokens[at]) && (at == 0 || tokens[at - 1] != ".") {
        at + 1
    } else {
        return None;
    };
    let open = tokens.get(after)?;
    if open.starts_with('"') {
        return Some(after);
    }
    (open == "(").then_some(())?;
    let first = after + 1;
    match tokens.get(first) {
        Some(n) if n.parse::<i64>().is_ok() && tokens.get(first + 1).is_some_and(|t| t == ",") => Some(first + 2),
        _ => Some(first),
    }
}

fn defined_names(tokens: &[String]) -> Vec<String> {
    let mut definers: HashSet<String> = HashSet::default();
    for at in 1..tokens.len() {
        if tokens[at] != "=" || !is_name(&tokens[at - 1]) {
            continue;
        }
        let rhs = &tokens[at + 1..tokens.len().min(at + 9)];
        let end = rhs.iter().position(|t| t == "=" || t == "local").unwrap_or(rhs.len());
        if rhs[..end].windows(3).any(|w| w[0] == "token" && w[1] == "." && DEFINING.contains(&w[2].as_str())) {
            definers.insert(tokens[at - 1].clone());
        }
    }
    loop {
        let mut found = false;
        for at in 0..tokens.len().saturating_sub(3) {
            if tokens[at] != "function"
                || tokens[at + 2] != "("
                || !is_name(&tokens[at + 1])
                || !is_name(&tokens[at + 3])
            {
                continue;
            }
            let (function, parameter) = (&tokens[at + 1], &tokens[at + 3]);
            if definers.contains(function) {
                continue;
            }
            let Some(end) = block_end(tokens, at) else { continue };
            if (at + 1..end)
                .any(|j| defining_call(tokens, j, &definers).is_some_and(|arg| tokens.get(arg) == Some(parameter)))
            {
                definers.insert(function.clone());
                found = true;
            }
        }
        if !found {
            break;
        }
    }
    (0..tokens.len())
        .filter_map(|at| defining_call(tokens, at, &definers))
        .filter_map(|arg| Some(tokens.get(arg)?.strip_prefix('"')?.to_string()))
        .collect()
}

pub fn call(m: &mut Machine, id: Option<i64>, bytecode: bool, by: Sym, span: Span) -> bool {
    let origin = id.and_then(|id| run::origin(m, id, bytecode));
    match id.and_then(|id| run::function(m, id, bytecode, span)) {
        Some((tokens, unknown)) => {
            if unknown {
                m.note_gap(Code::LuaFunction, by, span);
            }
            put_back(m, tokens);
            true
        }
        None => {
            let of = match &origin {
                Some(origin) => may_have_run(m, by, &run::Code::Function(origin), span).1,
                None => Unk::Any,
            };
            m.note_gap(Code::LuaFunction, by, span);
            m.widen_mode(true);
            let unknown = m.unknown_text(of, span);
            m.push_tokens(Rc::from(vec![unknown]));
            false
        }
    }
}

fn block_end(tokens: &[String], at: usize) -> Option<usize> {
    let opens = |t: &str| matches!(t, "function" | "if" | "do" | "repeat");
    opens(tokens.get(at)?).then_some(())?;
    let mut depth = 0usize;
    for (j, t) in tokens.iter().enumerate().skip(at) {
        if opens(t) {
            depth += 1;
        } else if matches!(t.as_str(), "end" | "until") {
            depth -= 1;
            if depth == 0 {
                return Some(j);
            }
        }
    }
    None
}

fn function_text(text: &str, nth: usize) -> Option<String> {
    let chars: Vec<char> = text.chars().collect();
    let (at, tokens): (Vec<usize>, Vec<String>) = lex_at(&chars).into_iter().unzip();
    let start = (0..tokens.len()).filter(|&k| tokens[k] == "function").nth(nth.checked_sub(1)?)?;
    let end = block_end(&tokens, start)?;
    let open = (start..end).find(|&k| tokens[k] == "(")?;
    Some(format!("function{}end", chars[at[open]..at[end]].iter().collect::<String>()))
}

fn argument(tokens: &[String], at: usize) -> Option<String> {
    let token = tokens.get(at)?;
    if let Some(text) = token.strip_prefix('"') {
        return Some(text.to_string());
    }
    if token == "(" {
        let text = tokens.get(at + 1)?.strip_prefix('"')?;
        return (tokens.get(at + 2)? == ")").then(|| text.to_string());
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_text_of_a_function_is_its_own() {
        let text = "register('a', function(x)\n  f(function() end)\nend, 'global')\nfunction b.c() g() end";
        let of = |nth| function_text(text, nth).unwrap_or_default();
        assert_eq!(of(1), "function(x)\n  f(function() end)\nend");
        assert_eq!((of(2).as_str(), of(3).as_str()), ("function() end", "function() g() end"));
        assert_eq!(function_text(text, 0), None);
    }

    #[test]
    fn a_module_nobody_has_is_an_error_the_chunk_catches() {
        use crate::analysis::machine::Machine;
        use crate::{plugins::Kernel, project::config::Config};
        let engine = Some(crate::project::config::Engine::LuaTeX);
        let cfg = Config { engine, kernel: Some(Kernel::None), ..Config::default() };
        let source = "\\catcode`\\{=1 \\catcode`\\}=2 \\directlua{local ok, why = pcall(require, 'satex.nosuch') \
                      if not ok and why:find([[module 'satex.nosuch' not found:]], 1, true) then \
                      tex.sprint('\\string\\\\def\\string\\\\no{}') end}";
        let run = Machine::analyze(source, None, &cfg);
        let no = run.interner.lookup("no").map(|sym| run.env.meaning(sym));
        assert!(matches!(no, Some(crate::engine::tex::Meaning::Macro(_))), "{no:?}");
    }

    #[test]
    fn reads_what_a_chunk_loads_and_defines() {
        let chunk = Chunk::read(
            "local m = require('mylib') -- note\nlocal set = token.set_macro\nlocal function def(name) set(name, 'x') end\ndef('a') token.set_lua(\"b\", 1)",
        );
        assert_eq!(chunk.modules, vec![Module { name: "mylib".into(), file: false }]);
        assert_eq!(chunk.defines, vec!["a".to_string(), "b".to_string()]);
    }
}
