//! Lua in a LuaTeX run: `\directlua`, `\latelua`, `\luaescapestring` and
//! the catcode tables (LuaTeX manual, "Lua related primitives", "Catcode
//! tables"). Packages built on them (`luacode`, expl3's `\lua_now:n`,
//! `ltluatex`) run from their own source like any other.
//!
//! A chunk is the expanded argument as LuaTeX hands it to Lua. It runs in the
//! run's Lua state ([`super::lua_run`]), and its printed output is read back.
//! What a chunk or function that does not run to its end may have done to TeX is
//! unknown, as far as the code it reaches tells ([`reach`]).

mod loader;
mod reach;
pub mod run;

use crate::fixed::HashSet;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use crate::analysis::facts::{Load, LoadStatus};
use crate::analysis::machine::{LateLua, LateRun, Machine, Unk, Whatsit};
use crate::engine::builtins::{LoadKind, LuaOp, OccKind, Primitive};
use crate::engine::tex::{Catcode, CatcodeTable, LineState, Meaning, Span, Sym, Tok, Token};
use crate::engine::value::Value;

/// The Lua files a run has read and its Lua state. The catcode tables live in
/// the save stack's meanings (`table_slot`), so the caches carry them like any assignment.
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Lua {
    read: HashSet<PathBuf>,
    /// Made when a run first needs it (see [`super::lua_run`]).
    #[serde(skip)]
    pub(super) state: Option<mlua::Lua>,
    /// The runs in progress.
    pub(super) depth: usize,
    /// Where the document wrote text of the chunk about to run, and whether it wrote all of it.
    #[serde(skip)]
    pub(super) written: Option<(Span, bool)>,
    /// The `lua.bytecode` registers of the format the job started from ([`run::dump`]).
    pub dumped: Rc<Vec<(i64, Vec<u8>)>>,
}

impl Lua {
    /// Whether a Lua state was made: no file holds it.
    pub fn live(&self) -> bool {
        self.state.is_some()
    }
}

pub(crate) use run::{UNREAD, in_step};

/// A job's fresh Lua state, as LuaTeX starts one after a format, whose registers it finds.
pub fn fresh(m: &mut Machine) {
    let dumped = Rc::new(run::dump(m));
    m.lua = Lua { dumped, ..Default::default() };
    run::fresh(m);
}

impl Lua {
    /// The Lua files read so far, in path order.
    pub fn files(&self) -> Vec<PathBuf> {
        let mut files: Vec<PathBuf> = self.read.iter().cloned().collect();
        files.sort();
        files
    }

    pub fn set_files(&mut self, files: Vec<PathBuf>) {
        self.read = files.into_iter().collect();
    }
}

/// How many `require`s deep satex follows a module into the modules it
/// loads itself.
const MODULE_DEPTH: usize = 8;

pub fn primitive(m: &mut Machine, op: LuaOp, by: Sym, span: Span) {
    match op {
        LuaOp::Direct | LuaOp::Late => {
            // Its `{` may stand behind a file's end, unlike that of a text `scan_toks` reads (tex.web § 473).
            if m.scan_left_brace() {
                m.unread_uncounted(Token::new(Tok::Chr('{', Catcode::Begin), span));
            }
            let code = run::general_text(m, true);
            let text: Vec<Span> =
                code.iter().filter(|t| !matches!(t.tok, Tok::Chr(c, _) if c.is_whitespace())).map(|t| t.span).collect();
            let of_document = text.iter().copied().find(|s| m.own_file(s.file));
            let whole = text.iter().all(|s| m.own_file(s.file));
            let code = crate::engine::tex::lua_string(&without_par(m, &code), &m.out.interner);
            let late = op == LuaOp::Late;
            m.occurrence(OccKind::Lua, code.trim().to_string(), late.then(|| "latelua".to_string()), span);
            // `\latelua` runs at shipout ([`shipped`]).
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
                        m.note_gap("lua-output", by, span);
                    }
                    put_back(m, tokens);
                }
                None => {
                    m.adds_anything();
                    unfinished(m, &code, span, 0);
                    let (_, of) = may_have_run(m, by, &run::Code::Chunk(&code), span);
                    m.note_gap("lua-output", by, span);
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
        // ltx `shorthand_def_cmd`, `lua_def_code`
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

/// The number of a catcode table, a path for each of the few it may be. One not known is a gap.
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
            m.note_gap("catcode-table", by, span);
        }
    }
    n
}

/// `\catcodetable n`: the table in force keeps its changes, and table `n`
/// comes in force. The number and every catcode the switch changes are local
/// assignments, so a group undoes both.
fn select(m: &mut Machine, n: i64, by: Sym, span: Span) {
    let slot = m.intern("catcodetable");
    m.split_values(slot, span);
    match m.int_parameter("catcodetable") {
        Some(current) => {
            let table = m.catcodes.clone();
            store(m, current, &table);
        }
        None => m.note_gap("catcode-table", by, span),
    }
    let global = m.prefixes.global;
    m.env.set_value(slot, Value::Int(n), global);
    let table = stored(m, n);
    let held = table_slot(m, n);
    if table.is_none() && m.env.get(held).is_some() {
        m.note_gap("catcode-table", by, span);
    }
    if let Some(table) = table {
        let changed = m.catcodes.disagreements(&table);
        // Saved from the table left, then given what the new one holds.
        changed.iter().for_each(|&c| m.env.save_catcode(c, &mut m.catcodes, global.then_some(true)));
        m.catcodes.take_table(table);
    }
}

/// Where table `n` is kept: a name no tokenizer produces, bound to `\relax`
/// as `\csname` would bind it anyway, with the table as its value: each
/// character whose catcode differs from LaTeX's, as a character token of each
/// catcode it may have. Tables are global (LuaTeX manual, "Catcode tables").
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

/// Table `n`, the join of those a join left.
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

/// `\luatexversion` without a `luatex` on `PATH` (a browser, a machine without
/// TeX): LuaTeX 1.24 (TeX Live 2026), whose `\pdftexversion` and `\XeTeXversion` stand in too.
const LUATEX_VERSION: i64 = 124;

/// `\luatexversion` of the installed engine, as `luatex --version` states it,
/// else [`LUATEX_VERSION`]. LaTeX's Lua code compares it at every job start, so
/// an unknown one would leave all it defines unknown.
pub fn engine_version(cfg: &crate::project::config::Config) -> i64 {
    let cache = crate::caches::format::enabled_cache_dir(cfg);
    let answer = crate::caches::distribution::probed("luatex", "version", cache.as_deref(), || {
        let Ok(output) = std::process::Command::new("luatex").arg("--version").output() else {
            return Vec::new();
        };
        String::from_utf8_lossy(&output.stdout).lines().next().map(str::to_string).into_iter().collect()
    });
    answer.first().and_then(|line| version_in(line)).unwrap_or(LUATEX_VERSION)
}

/// `\luatexversion` of the `luatex` on `PATH`, asked once per process.
pub fn installed_version() -> Option<i64> {
    version_in(&crate::caches::distribution::engine_banner("luatex")?)
}

/// The banner of the `luatex` on `PATH`, else of [`LUATEX_VERSION`].
pub fn banner() -> String {
    crate::caches::distribution::engine_banner("luatex").filter(|b| version_in(b).is_some()).unwrap_or_else(|| {
        let (major, minor) = (LUATEX_VERSION / 100, LUATEX_VERSION % 100);
        format!("This is LuaTeX, Version {major}.{minor}.0 (TeX Live 2026)")
    })
}

/// `\luatexrevision`: what follows the version in the banner, "0" of 1.24.0.
pub fn revision() -> String {
    let banner = banner();
    let version = banner.split("Version ").nth(1).and_then(|v| v.split_whitespace().next());
    version.and_then(|v| v.split('.').nth(2)).unwrap_or("0").to_string()
}

/// The version a banner names: "Version 1.24.0" is 124.
fn version_in(banner: &str) -> Option<i64> {
    let mut parts = banner.split("Version ").nth(1)?.split_whitespace().next()?.split('.');
    let (major, minor): (i64, i64) = (parts.next()?.parse().ok()?, parts.next()?.parse().ok()?);
    Some(major * 100 + minor)
}

/// `text` as LuaTeX makes a string of it for Lua (`textoken.w` `tokenlist_to_luastring`): each `\par` left out, so a
/// blank line in a chunk is no error. `\luaescapestring` and `tex.toks` keep it.
pub(super) fn without_par(m: &mut Machine, text: &[Token]) -> Vec<Token> {
    let par = Tok::Cs(m.intern("par"));
    text.iter().copied().filter(|t| t.tok != par).collect()
}

/// `\luaescapestring`: a backslash, a quote and a newline are escaped so the
/// text reads back as itself inside a Lua string.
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

/// Characters as a string conversion yields them: other, and space for a
/// space (tex.web § 464).
fn string_tokens(text: &str, span: Span) -> Vec<Token> {
    text.chars()
        .map(|c| {
            let cat = if c == ' ' { Catcode::Space } else { Catcode::Other };
            Token::new(Tok::Chr(c, cat), span)
        })
        .collect()
}

/// What one `tex.print` puts into the input: `print` makes each string a line of its own, `sprint` continues the one
/// in `state`, and a leading number picks the catcode table (-1: the one in force, -2: only other and space, and no line
/// end). `last`: the chunk prints nothing after it.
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
        // There a line feed inside a string is a character as any.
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
        // An empty line has no part.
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

/// Records a module a chunk loads and, when satex finds its file, the
/// file: its path and number.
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

/// What a chunk that did not finish may have done, as far as its text tells:
/// the names it defines through the token library may mean anything, and the
/// modules it loads are loads.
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

/// Lua `text` did not run to its end: what it and the functions it reaches may do to TeX is done, over-approximated
/// ([`reach`]). Registers, parameters and codes hold any value, names defined through the token library any meaning, and
/// the unknown text, of the type returned, that stands for what it puts back may be any of the texts it may print.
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

/// Lua `code` ran to its end and printed the text of an unknown value: that may be any of the texts it may print. The
/// type of its token.
fn may_print(m: &mut Machine, code: &run::Code, span: Span) -> Unk<'static> {
    let reached = run::reached(m, code, &[]);
    stands_for(m, &reached, span)
}

/// Unknown text Lua put back at `span` may be any of the texts and names of `reached`. The type of its token.
fn stands_for(m: &mut Machine, reached: &reach::Reached, span: Span) -> Unk<'static> {
    let mut texts = Vec::new();
    for text in &reached.texts {
        // Read with the catcodes in force, or with LaTeX's, as packages print.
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

/// The name that holds what `\latelua` may have printed: LuaTeX reads it before the output of the next Lua that prints.
const PRINTED: &str = "lua late text";

/// What Lua printed is read next, behind what a shipout's Lua may have printed before.
fn put_back(m: &mut Machine, mut tokens: Vec<Token>) {
    if !tokens.is_empty() && m.out.interner.lookup(PRINTED).is_some() {
        let slot = m.intern(PRINTED);
        let waits = m.env.read_value(slot).map(|b| b.value.clone());
        if let Some(waits) = waits.filter(|v| !matches!(v, Value::Int(0))) {
            m.env.set_value(slot, Value::Int(0), true);
            let text = match waits {
                Value::Toks(text) => text.to_vec(),
                // paths that shipped something else
                _ => vec![m.unknown_text(Unk::Code, Span::default())],
            };
            tokens.splice(..0, text);
        }
    }
    m.push_tokens(Rc::from(tokens));
}

/// A shipout may run this Lua (LuaTeX manual, "\latelua"): on nodes satex does not make, so what it reaches is done as of
/// a chunk that stopped, over-approximated.
impl LateRun for LateLua {
    fn shipped(&self, m: &mut Machine, by: Sym, span: Span) {
        let origin;
        let code = match self {
            LateLua::Chunk(code) => run::Code::Chunk(code),
            LateLua::Function(id) => {
                origin = id.and_then(|id| run::origin(m, id, false));
                match &origin {
                    Some(origin) => run::Code::Function(origin),
                    None => return m.note_gap("lua-function", by, span),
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

/// The names that the part `rest` of Lua text `code`, which did not run, defines
/// through the token library may mean anything.
pub(super) fn undefine(m: &mut Machine, code: &str, rest: &str) {
    let named: HashSet<String> =
        lex(rest).into_iter().filter_map(|t| t.strip_prefix('"').map(str::to_string)).collect();
    for name in Chunk::read(code).defines.into_iter().filter(|n| named.contains(n)) {
        let sym = m.intern_named(&name);
        m.env.set(sym, crate::engine::env::Binding::builtin(crate::engine::tex::Meaning::Unknown), true);
    }
}

/// Where a module is: `require` looks for `name.lua` (dots stand for
/// directories), and `dofile` names the file itself (Lua manual § 6.3; LuaTeX
/// searches with kpathsea, "Lua modules").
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
    // A recorded load keys on what the resolver finds.
    if near.is_some() && near != found {
        m.spoil_recording("a lookup does not find its Lua module");
    }
    near.or(found)
}

/// A module a chunk loads.
#[derive(Clone, Debug, PartialEq)]
pub struct Module {
    pub name: String,
    /// `dofile`/`loadfile` name a file; `require` names a module.
    pub file: bool,
}

/// One call of `tex.print` or `tex.sprint`: its strings, whether each is a
/// line of its own, and the catcode table they are read with.
#[derive(Clone, Debug, PartialEq)]
pub struct Print {
    pub lines: bool,
    pub table: Option<i64>,
    pub strings: Vec<String>,
}

/// What satex reads from a chunk's text, for a chunk that did not finish.
#[derive(Clone, Debug, PartialEq)]
pub struct Chunk {
    pub modules: Vec<Module>,
    /// Control sequences the chunk defines through the token library, named
    /// by a string literal.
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

/// The LuaTeX token library functions that define the control sequence named
/// by their first argument (LuaTeX manual, "The token library").
const DEFINING: [&str; 3] = ["set_lua", "set_macro", "set_char"];

fn is_name(token: &str) -> bool {
    token.chars().next().is_some_and(|c| c.is_alphabetic() || c == '_')
}

/// The first argument of a defining call at `at`: `token.set_lua(…)`, or a
/// name for one, called with parentheses or a bare string.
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
    // `token.set_macro(catcodetable, name, …)` may lead with a number.
    let first = after + 1;
    match tokens.get(first) {
        Some(n) if n.parse::<i64>().is_ok() && tokens.get(first + 1).is_some_and(|t| t == ",") => Some(first + 2),
        _ => Some(first),
    }
}

/// The names a chunk defines through the token library: literal first
/// arguments of `token.set_lua` and its relatives, of locals bound to them,
/// and of functions passing their first parameter on to one (expl3.lua's `luacmd`).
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

/// Calls Lua function `id`, or the one of bytecode register `id` ([`run::function`]).
/// When that does not run to its end, what it reads and puts back is unknown.
pub fn call(m: &mut Machine, id: Option<i64>, bytecode: bool, by: Sym, span: Span) -> bool {
    // A run that stops may leave another function under the number.
    let origin = id.and_then(|id| run::origin(m, id, bytecode));
    match id.and_then(|id| run::function(m, id, bytecode, span)) {
        Some((tokens, unknown)) => {
            if unknown {
                m.note_gap("lua-function", by, span);
            }
            put_back(m, tokens);
            true
        }
        None => {
            let of = match &origin {
                Some(origin) => may_have_run(m, by, &run::Code::Function(origin), span).1,
                None => Unk::Any,
            };
            m.note_gap("lua-function", by, span);
            m.widen_mode(true);
            let unknown = m.unknown_text(of, span);
            m.push_tokens(Rc::from(vec![unknown]));
            false
        }
    }
}

/// The `end` of the block `tokens[at]` opens: `function`, `if`, `do` (also
/// ending `while` and `for` headers) and `repeat` open one; `end` and `until` close it.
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

/// The text of the `nth` function of `text`, from 1. Not its name, which it does not set, nor the rest of its lines:
/// `register('name', function() … end)` runs none of the call around it.
fn function_text(text: &str, nth: usize) -> Option<String> {
    let chars: Vec<char> = text.chars().collect();
    let (at, tokens): (Vec<usize>, Vec<String>) = lex_at(&chars).into_iter().unzip();
    let start = (0..tokens.len()).filter(|&k| tokens[k] == "function").nth(nth.checked_sub(1)?)?;
    let end = block_end(&tokens, start)?;
    let open = (start..end).find(|&k| tokens[k] == "(")?;
    Some(format!("function{}end", chars[at[open]..at[end]].iter().collect::<String>()))
}

/// The string a `require "x"` or `require("x")` names.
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

/// Lua's tokens as far as satex reads Lua: names and numbers, strings as their
/// value behind a `"`, and punctuation. Comments are dropped (Lua manual § 3.1).
pub fn lex(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    lex_at(&chars).into_iter().map(|(_, token)| token).collect()
}

/// The tokens of [`lex`], each with where it starts.
fn lex_at(chars: &[char]) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    let mut at = 0;
    while at < chars.len() {
        let (c, from) = (chars[at], at);
        if c.is_whitespace() {
            at += 1;
        } else if c == '-' && chars.get(at + 1) == Some(&'-') {
            at += 2;
            match long_bracket(chars, at) {
                Some(level) => at = skip_long(chars, at, level),
                None => {
                    while at < chars.len() && chars[at] != '\n' {
                        at += 1;
                    }
                }
            }
        } else if c == '"' || c == '\'' {
            let mut s = String::from("\"");
            at += 1;
            while at < chars.len() && chars[at] != c {
                if chars[at] == '\\' && at + 1 < chars.len() {
                    at += 1;
                    s.push(match chars[at] {
                        'n' => '\n',
                        't' => '\t',
                        'r' => '\r',
                        other => other,
                    });
                } else {
                    s.push(chars[at]);
                }
                at += 1;
            }
            at += 1;
            out.push((from, s));
        } else if let Some(level) = long_bracket(chars, at) {
            let start = at + level + 2;
            let end = skip_long(chars, at, level);
            let stop = end.saturating_sub(level + 2).max(start);
            // A newline right after the opening bracket is not part of the
            // string (Lua manual § 3.1).
            let start = if chars.get(start) == Some(&'\n') { start + 1 } else { start };
            let body: String = chars[start.min(stop)..stop].iter().collect();
            out.push((from, format!("\"{body}")));
            at = end;
        } else if c.is_alphanumeric() || c == '_' {
            while at < chars.len() && (chars[at].is_alphanumeric() || chars[at] == '_') {
                at += 1;
            }
            out.push((from, chars[from..at].iter().collect()));
        } else if c == '.' && chars.get(at + 1) == Some(&'.') {
            out.push((from, "..".into()));
            at += 2;
        } else if c == '=' && chars.get(at + 1) == Some(&'=') {
            out.push((from, "==".into()));
            at += 2;
        } else {
            out.push((from, c.to_string()));
            at += 1;
        }
    }
    out
}

/// `[[`, `[==[`: the level of a long bracket opening at `at`.
fn long_bracket(chars: &[char], at: usize) -> Option<usize> {
    if chars.get(at) != Some(&'[') {
        return None;
    }
    let mut level = 0;
    while chars.get(at + 1 + level) == Some(&'=') {
        level += 1;
    }
    (chars.get(at + 1 + level) == Some(&'[')).then_some(level)
}

fn skip_long(chars: &[char], at: usize, level: usize) -> usize {
    let close: Vec<char> =
        std::iter::once(']').chain(std::iter::repeat_n('=', level)).chain(std::iter::once(']')).collect();
    let mut i = at + level + 2;
    while i + close.len() <= chars.len() {
        if chars[i..i + close.len()] == close[..] {
            return i + close.len();
        }
        i += 1;
    }
    chars.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Intuition: code beside a function in its lines, such as the call that registers it, does not run with it.
    #[test]
    fn the_text_of_a_function_is_its_own() {
        let text = "register('a', function(x)\n  f(function() end)\nend, 'global')\nfunction b.c() g() end";
        let of = |nth| function_text(text, nth).unwrap_or_default();
        assert_eq!(of(1), "function(x)\n  f(function() end)\nend");
        assert_eq!((of(2).as_str(), of(3).as_str()), ("function() end", "function() g() end"));
        assert_eq!(function_text(text, 0), None);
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
