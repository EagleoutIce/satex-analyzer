//! LuaTeX's Lua (LuaTeX manual, "Lua general"): one Lua 5.3 state per run, in which `\directlua` chunks, the modules
//! they `require` and the functions `token.set_lua` names run for real. The engine's libraries (`token`, `tex`, `texio`,
//! `kpse`, `lfs`, `md5`, `status`, `lua`, `callback`, `unicode`) are Rust over the machine; `string`, `table`, `math`,
//! `utf8` and `coroutine` are stock. No `io`, `os` or `debug`, and no file access beyond kpathsea lookups,
//! `lfs.attributes` and module loading: each of a file as the run finds it, a build file too.
//!
//! What satex cannot answer (an unimplemented library field, a register of unknown value, a global an unfinished earlier
//! run may lack) fails the run when it is read, `pcall` included, so no unknown value reaches a test. The TeX side reads
//! a failed run as an unknown result. The VM charges each run for its work, its coroutines', finalizers' and C loops'
//! included, and ends it past its steps or `limits.seconds` ([`limit`]). A memory limit bounds the state, and what a run
//! prints counts to it too.

use super::reach::{Place, Reached, Root, Source, Sources, Write};
use super::{Module, Print};
use crate::analysis::machine::{Machine, Unk};
use crate::engine::builtins::{CodeTable, LoadKind, OccKind, Primitive};
use crate::engine::tex::{Catcode, LineState, Meaning, RegKind, Span, Tok, Token};
use crate::engine::value::{Value, parse_dimen};
use crate::project::config::ShellEscape;
use crate::util::digest::Digest;
use mlua::chunk::ChunkMode;
use mlua::{
    AnyUserData, IntoLua, IntoLuaMulti, Lua as State, MetaMethod, MultiValue, StdLib, Table, UserData, UserDataMethods,
    Value as LV,
};
pub use satex_tex::plugins::lua::run::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

// SAFETY: the signatures are those of vendor/lua/lapi.c
unsafe extern "C" {
    /// The address that makes a light userdata the unknown value (vendor/lua/SATEX.patch). C asks for it, so it is the
    /// VM's address however the linker resolves a data symbol across the boundary.
    safe fn satex_unknown_address() -> *mut std::ffi::c_void;
    /// Whether the run read what a run its path lacks wrote.
    safe fn satex_is_stale() -> std::ffi::c_int;
}

/// The unknown value: arithmetic, concatenation, length and indexing give
/// it again; the patched VM fails the run when it is tested, compared,
/// used as a key, converted or asked its type.
fn marker(_: &State) -> R<LV> {
    Ok(LV::LightUserData(mlua::LightUserData(satex_unknown_address())))
}

fn is_unknown(v: &LV) -> bool {
    matches!(v, LV::LightUserData(p) if std::ptr::eq(p.0, satex_unknown_address()))
}

// SAFETY: `lua_CFunction`s of the vendored Lua and LPeg, with their C signature
unsafe extern "C-unwind" {
    /// LPeg's opener (vendor/lpeg, built by build.rs).
    fn luaopen_lpeg(state: *mut mlua::ffi::lua_State) -> std::ffi::c_int;
    /// `track(start)`: writes to state older than the run so far; `true` starts a run's epoch, `false` ends it
    /// (vendor/lua/SATEX.patch, `satex_write`).
    fn satex_track(state: *mut mlua::ffi::lua_State) -> std::ffi::c_int;
    /// `choices(bits, n)`: outcomes of the next run's first `n` tests of unknown values; returns whether the last run
    /// stopped past its own (`satex_choose`).
    fn satex_choices(state: *mut mlua::ffi::lua_State) -> std::ffi::c_int;
    /// `mark(bits [, table])`, `fields(table [, key])`, `upvalues(source, name, spoil)`: what a run that stopped may have
    /// written holds any value (vendor/lua/lapi.c).
    fn satex_mark(state: *mut mlua::ffi::lua_State) -> std::ffi::c_int;
    fn satex_fields(state: *mut mlua::ffi::lua_State) -> std::ffi::c_int;
    fn satex_upvalues(state: *mut mlua::ffi::lua_State) -> std::ffi::c_int;
    /// `userdata(metatable)`: a new userdata.
    fn satex_userdata(state: *mut mlua::ffi::lua_State) -> std::ffi::c_int;
    /// `held(function)`: the tables its upvalues hold.
    fn satex_held(state: *mut mlua::ffi::lua_State) -> std::ffi::c_int;
    /// `whole(...)`: the unknown value where the table may hold a key it does not show.
    fn satex_whole(state: *mut mlua::ffi::lua_State) -> std::ffi::c_int;
    /// `step(stamp, since, stale)`: which run the writes from here on are by, and the last run this path has; whether what
    /// was read since the last call is of a run the path lacks. `stampfield(table [, key])`: what a run on such a path may
    /// have written is that path's no more (vendor/lua/lapi.c).
    fn satex_step(state: *mut mlua::ffi::lua_State) -> std::ffi::c_int;
    fn satex_stampfield(state: *mut mlua::ffi::lua_State) -> std::ffi::c_int;
    /// `nth(function)`: which `function` of its text it is, from 1, 0 where that is lost.
    fn satex_nth(state: *mut mlua::ffi::lua_State) -> std::ffi::c_int;
}

/// vendor/lua/lobject.h: a table of satex's own, and one whose fields are the engine's.
const FIXED: i64 = 4;

const ENGINE: i64 = 8;

/// The registry slots of the table `lua.get_functions_table` returns and of `satex_track`.
const FUNCTIONS: &str = "satex.functions";

const TRACK: &str = "satex.track";

const CHOICES: &str = "satex.choices";

const STEP: &str = "satex.step";

const STAMP: &str = "satex.stamp";

const FIELDS_OF: &str = "satex.fields";

const UPVALUES: &str = "satex.upvalues";

const WHOLE: &str = "satex.whole";

const NTH: &str = "satex.nth";

/// Registry keys of the prelude's two functions for [`dump`]: the registers' texts, and one put back.
const DUMP: &str = "satex.dump";

const UNDUMP: &str = "satex.undump";

/// The outcomes one run is given at most: the bits `satex_choices` takes.
const MAX_CHOICES: u32 = 16;

/// What a run may still call once a test of an unknown value was given an outcome: it runs
/// once per outcome, so only what leaves the machine alone, and `token.put_next`, kept back.
const AFTER_CHOICE: &[&str] = &[
    "token.put_next",
    "token.new",
    "token.create",
    "token.is_defined",
    "token.get_macro",
    "tex.write",
    "tex.sp",
    "tex.print",
    "tex.sprint",
    "tex.tprint",
    "tex.cprint",
    "tex.getcatcode",
];

/// Names made for tokens `token.create(n, cmd)` makes without a name.
const ANONYMOUS: char = '\u{4}';

/// What the hook and the library functions share with the machine side.
#[derive(Default)]
struct Shared {
    /// The current run has met something unknown.
    failed: Cell<bool>,
    /// The VM's write count at the failure. Lua code cannot catch an unknown (the prelude's `pcall`, `xpcall`,
    /// `coroutine.resume` rethrow it), so later writes are the error's way out (mlua's pooled error userdata), not the run's.
    failed_writes: Cell<Option<i64>>,
    /// What runs satex could not finish may have written: a global missing since is unknown, not nil. `all` stands for
    /// every global.
    tainted: RefCell<std::collections::BTreeSet<Write>>,
    all: Cell<bool>,
    /// The run that last changed this state ([`LAST_RUN`]); 0 before any.
    last: Cell<i64>,
    /// The runs that changed it, in order. Only a path that has them all adds one, so each path's own are the first ones.
    chain: RefCell<Vec<i64>>,
    /// How many of them a path must have to be told by [`common`]: a state made anew keeps no stamps.
    least: Cell<usize>,
    /// The stamp of the writes and the last run the path of the run in progress has, as `satex_step` was told.
    step: Cell<(usize, Option<usize>)>,
    /// What was stamped since the chain's last run.
    stamped: RefCell<(usize, Taint)>,
    /// The dispatchers of the runs in progress, innermost last. Not in the registry: a
    /// write there would count as the run's.
    dispatch: RefCell<Vec<mlua::Function>>,
    /// The chunks that hold a function, which may run and stop later: `[\directlua ⟨index⟩]`.
    chunks: RefCell<Vec<Rc<str>>>,
    /// The files and kept chunks as [`super::reach`] reads them, by name.
    sources: RefCell<crate::fixed::HashMap<String, Rc<Source>>>,
    /// What the texts asked for so far reach, by a digest of the text and the sources there were.
    reached: RefCell<crate::fixed::HashMap<u64, Rc<Reached>>>,
    /// The runs that made the state, in order: a fresh one that runs them again stands where this one does.
    runs: RefCell<Vec<Rc<LuaRun>>>,
    /// How many runs there were, with those that left the state as it was.
    ran: Cell<u64>,
    /// What was made unknown since the run `last` names: it still is.
    settled: RefCell<(i64, Taint)>,
}

impl Shared {
    /// `last` changed the state.
    fn changed(&self, last: i64) {
        self.last.set(last);
        self.chain.borrow_mut().push(last);
    }

    fn clear_failure(&self) {
        self.failed.set(false);
        self.failed_writes.set(None);
    }
}

/// One run as a package cache keeps it. Lua is deterministic given what its library calls answer, so running
/// it again under the kept answers ([`replay`]) leaves the state it left. What it did to TeX is TeX's effect.
#[derive(serde::Serialize, serde::Deserialize)]
pub(crate) struct LuaRun {
    what: What,
    /// The library calls in order. `None` where the run left the state as it was: it is not run again.
    calls: Option<Vec<Call>>,
    failed: bool,
    taint: Taint,
    /// [`LAST_RUN`] after it.
    last: i64,
}

impl LuaRun {
    /// Whether the run was given `text`, in its code or by a library call.
    pub(crate) fn names(&self, text: &str) -> bool {
        let within = |bytes: &[u8]| String::from_utf8_lossy(bytes).contains(text);
        let code = match &self.what {
            What::Chunk(code) => within(code.as_bytes()),
            What::Function(..) | What::Lost => false,
        };
        let told = |call: &Call| match &call.answer {
            Answer::Values(values) => values.iter().any(|v| matches!(v, Kept::Text(t) if within(t))),
            Answer::Error(why) => within(why.as_bytes()),
            Answer::Module(_) | Answer::Unknown => false,
        };
        let calls = self.calls.iter().flatten();
        code || calls.into_iter().any(|call| told(call) || call.runs.iter().any(|run| run.names(text)))
    }
}

#[derive(Clone, Hash, serde::Serialize, serde::Deserialize)]
enum What {
    Chunk(String),
    /// Of the functions table, or (`true`) of `lua.bytecode`.
    Function(i64, bool),
    /// Cut by a limit, or not run by TeX's code: nothing runs it the same again.
    Lost,
}

/// A call of `OPS[op]`: a digest of its arguments, the Lua the TeX it ran ran in turn, and its answer.
#[derive(serde::Serialize, serde::Deserialize)]
struct Call {
    op: u8,
    args: u64,
    runs: Vec<Rc<LuaRun>>,
    answer: Answer,
}

#[derive(serde::Serialize, serde::Deserialize)]
enum Answer {
    Values(Vec<Kept>),
    /// The file of a module, compiled again.
    Module(Span),
    Error(String),
    Unknown,
}

/// A value a library call answers with.
#[derive(serde::Serialize, serde::Deserialize)]
enum Kept {
    Nil,
    Bool(bool),
    Int(i64),
    Text(Vec<u8>),
    Unknown,
    Token(Token),
    Tokens(Vec<Token>),
}

/// What an unfinished run may have written of the Lua state. A source stands by its file's name, a chunk by its text:
/// both are the same in the next run.
type Taint = std::collections::BTreeSet<Write>;

const CHUNK: &str = "[\\directlua";

/// Bytes of Lua's memory looked through for the price of one map entry walked ([`crate::engine::env::Env::walked`]):
/// 16 objects of 64 bytes.
const HEAP_PER_WALK: usize = 1024;

/// The error of a `\directlua` chunk as LuaTeX prints it, `None` for one satex made up.
fn own_error(trace: &str) -> Option<String> {
    let text = trace.strip_prefix("runtime error: ").or_else(|| trace.strip_prefix("syntax error: "))?;
    let (at, what) = text.lines().next()?.strip_prefix(CHUNK)?.split_once("]:")?;
    (!trace.contains("satex: ")).then(|| format!("{CHUNK}{at}]:{what}"))
}

/// The name of a `\directlua` chunk, its own if a function of it may run later.
fn chunk_name(lua: &State, code: &str) -> String {
    let Some(shared) = lua.app_data_ref::<Shared>().filter(|_| code.contains("function")) else {
        return format!("{CHUNK}]");
    };
    let mut chunks = shared.chunks.borrow_mut();
    let k = chunks.iter().position(|c| **c == *code).unwrap_or_else(|| {
        chunks.push(code.into());
        chunks.len() - 1
    });
    format!("{CHUNK} {k}]")
}

/// The text of the Lua file or the kept chunk `name`.
fn source_text(lua: &State, name: &str) -> Option<String> {
    match name.strip_prefix(CHUNK) {
        Some(k) => {
            let k: usize = k.trim().strip_suffix(']')?.parse().ok()?;
            Some(lua.app_data_ref::<Shared>()?.chunks.borrow().get(k)?.to_string())
        }
        None => crate::project::overlay::read_to_string(name.as_ref()).ok(),
    }
}

/// Lua that did not run to its end: a chunk's text, or a function.
pub(super) enum Code<'t> {
    Chunk(&'t str),
    Function(&'t Origin),
}

/// Where a function stands: its file or kept chunk, its lines, and which `function` of the text it is (0: not known).
pub(super) struct Origin {
    file: String,
    lines: (usize, usize),
    nth: usize,
}

/// What `code` that did not run may reach: the text it stands in, the files read and the chunks kept.
fn sources(m: &mut Machine, code: &Code, stopped: &[String]) -> Sources {
    // A chunk that holds a function is kept, so a state is made for it.
    let lua = match code {
        Code::Chunk(text) if !text.contains("function") => m.lua.state.clone(),
        _ => state(m),
    };
    let mut names: Vec<String> = m.lua.files().iter().map(|f| f.display().to_string()).collect();
    let mut loaded = crate::fixed::HashSet::default();
    let mut own = String::new();
    if let Some(lua) = &lua {
        if let Code::Chunk(text) = code {
            own = chunk_name(lua, text);
        }
        let kept = lua.app_data_ref::<Shared>().map_or(0, |shared| shared.chunks.borrow().len());
        names.extend((0..kept).map(|k| format!("{CHUNK} {k}]")));
        let done = || lua.globals().raw_get::<Table>("package")?.raw_get::<Table>("loaded");
        if in_step(m)
            && let Ok(done) = done()
        {
            // One cut short holds the unknown value.
            let whole = done.pairs::<String, LV>().filter_map(Result::ok).filter(|(_, v)| !is_unknown(v));
            loaded.extend(whole.map(|(name, _)| name));
        }
    }
    if let Code::Function(origin) = code {
        own.clone_from(&origin.file);
        names.retain(|name| *name != own);
    }
    let read = |name: String| {
        let shared = lua.as_ref().and_then(|lua| lua.app_data_ref::<Shared>());
        if let Some(source) = shared.as_ref().and_then(|shared| shared.sources.borrow().get(&name).cloned()) {
            return Some((name, source));
        }
        let text = match &lua {
            Some(lua) => source_text(lua, &name)?,
            None => crate::project::overlay::read_to_string(name.as_ref()).ok()?,
        };
        let source = Rc::new(Source::read(&text));
        if let Some(shared) = shared {
            shared.sources.borrow_mut().insert(name.clone(), source.clone());
        }
        Some((name, source))
    };
    let first = match code {
        Code::Chunk(text) => (own, Rc::new(Source::read(text))),
        Code::Function(_) => read(own.clone()).unwrap_or_else(|| (own, Rc::new(Source::read("")))),
    };
    let function = if let Code::Function(origin) = code { Some(origin.nth) } else { None };
    let all = std::iter::once(first).chain(names.into_iter().filter_map(read)).collect();
    Sources { all, function, loaded, stopped: stopped.to_vec() }
}

/// What `code` reaches ([`super::reach`]), `stopped` the files whose loading it began.
pub(super) fn reached(m: &mut Machine, code: &Code, stopped: &[String]) -> Rc<Reached> {
    let sources = sources(m, code, stopped);
    let mut key = Digest::new();
    let mut loaded: Vec<&String> = sources.loaded.iter().collect();
    loaded.sort();
    let code = match code {
        Code::Chunk(text) => (*text, None),
        Code::Function(origin) => (origin.file.as_str(), Some(origin.nth)),
    };
    key.put(&(code, sources.all.len(), loaded, stopped));
    let shared = m.lua.state.as_ref().and_then(|lua| lua.app_data_ref::<Shared>());
    if let Some(found) = shared.as_ref().and_then(|shared| shared.reached.borrow().get(&key.0).cloned()) {
        return found;
    }
    let found = Rc::new(super::reach::reached(&sources, library));
    if let Some(shared) = shared {
        shared.reached.borrow_mut().insert(key.0, found.clone());
    }
    found
}

/// The name of a source as [`Taint`] keeps it.
fn kept_source(lua: &State, name: &str) -> String {
    match name.starts_with(CHUNK) {
        true => format!("{CHUNK}{}", source_text(lua, name).unwrap_or_default()),
        false => name.rsplit('/').next().unwrap_or(name).to_string(),
    }
}

/// `write` with its sources named by `name`.
fn renamed(write: &Write, name: &dyn Fn(&str) -> String) -> Write {
    let mut write = write.clone();
    match &mut write {
        Write::Upvalue { source, .. } => *source = name(source),
        Write::Field { places: Some(places), .. } => {
            for place in places {
                if let Root::Upvalue(source, _) = &mut place.root {
                    *source = name(source);
                }
            }
        }
        _ => {}
    }
    write
}

/// What LuaTeX has: its globals and the fields of its libraries.
const FIELDS: &str = include_str!("../../data/luatex-fields.txt");

/// Whether LuaTeX's own `library` has `field`.
pub(super) fn library(library: &str, field: &str) -> bool {
    static KNOWN: std::sync::LazyLock<std::collections::BTreeSet<(&str, &str)>> = std::sync::LazyLock::new(|| {
        let fields = FIELDS.lines().filter_map(|line| line.strip_prefix("F ")?.split_once(' '));
        fields.map(|(library, rest)| (library, rest.split(' ').next().unwrap_or(rest))).collect()
    });
    KNOWN.contains(&(library, field))
}

/// The name that holds, per path, the last Lua run of that path: a hash of every run before it, its text and what its
/// library calls asked and got, so equal hashes are equal states, in any document. One state
/// serves all paths, checkpoints and sandboxes, and no join or rewind reaches into it. A path owns the state only while
/// this name holds its last run. As a global assignment, choices, joins, rewinds, widenings, checkpoints and caches
/// carry it: a path meeting another value (a sibling ran Lua, a join, a replayed load) does not run its Lua, so its
/// results are unknown. Only a run that changed the state moves it: the VM counts writes to state older than the run
/// (tables, userdata, upvalues, coroutines it did not make, C-side state). A run that wrote none is no change, so
/// siblings stay in step.
const LAST_RUN: &str = "lua last run";

/// The name that holds how many runs changed the state on this path. A join keeps the least, so the state's first so
/// many runs are every joined path's.
const RUNS: &str = "lua runs";

/// The name that holds a digest of the globals unfinished runs may have set ([`Shared::tainted`]). With [`LAST_RUN`] it is
/// all a run finds: a recorded load that runs Lua reads both, so its cache keys on them.
const UNFINISHED: &str = "lua unfinished";

/// Whether the one Lua state is `m`'s own, holding what this path's runs made of it and nothing else: a copy
/// of a machine (a checkpoint) whose state went on without it is not a place to go on from.
pub fn in_step(m: &Machine) -> bool {
    let slot = m.out.interner.lookup(LAST_RUN).and_then(|slot| m.env.peek(slot.0));
    let here = match slot.map(|b| &b.value) {
        None => Some(0),
        Some(Value::Int(n)) => Some(*n),
        _ => None,
    };
    let last = m.lua.state.as_ref().and_then(|lua| Some(lua.app_data_ref::<Shared>()?.last.get()));
    here == Some(last.unwrap_or(0))
}

/// How many of the state's first runs are this path's too, where it lacks later ones: what those did not write is as this
/// path has it. `None` where that is not known.
fn common(m: &Machine, shared: &Shared) -> Option<usize> {
    fn least(value: &Value) -> Option<i64> {
        match value {
            Value::Int(n) => Some(*n),
            Value::Num { num, .. } => Some(num.lo),
            Value::OneOf(values) => values.iter().map(least).min()?,
            // What a loop or a join left open: every run is at most one this path lacks.
            Value::Unknown => Some(0),
            _ => None,
        }
    }
    let value = |name: &str| m.out.interner.lookup(name).and_then(|slot| m.env.peek(slot.0)).map(|b| &b.value);
    let runs = value(RUNS).map_or(Some(0), least).and_then(|n| usize::try_from(n).ok())?;
    let chain = shared.chain.borrow();
    let own = match value(LAST_RUN) {
        Some(Value::Int(last)) => runs.checked_sub(1).map_or(*last == 0, |k| chain.get(k) == Some(last)),
        _ => true,
    };
    (own && (shared.least.get()..chain.len()).contains(&runs)).then_some(runs)
}

/// Tells the VM which run writes from here on, and which runs the path has; returns whether the run so far read stale state.
fn step(lua: &State, shared: &Shared, to: (usize, Option<usize>), stale: bool) -> R<bool> {
    shared.step.set(to);
    let since = to.1.map_or(LV::Nil, |n| LV::Integer(n as i64));
    lua.named_registry_value::<mlua::Function>(STEP)?.call((to.0 as i64, since, stale))
}

/// What `\dump` keeps of the Lua state: it runs the `pre_dump` callback. The format stores the `lua.bytecode` registers
/// (LuaTeX manual, "Lua bytecode registers"; expl3 keeps the kernel's integer arrays there, which `\everyjob` reads back),
/// each as the text it was loaded from; none when the state is not this path's own.
pub(super) fn dump(m: &mut Machine) -> Vec<(i64, Vec<u8>)> {
    if m.lua.state.is_none() {
        return Vec::new();
    }
    let kept = RefCell::new(Vec::new());
    // A run like any chunk's: the callbacks may `require` a module.
    enter(m, Span::default(), What::Lost, None, None, |lua| {
        let pairs: Vec<LV> = lua.named_registry_value::<mlua::Function>(DUMP)?.call(())?;
        let register = |[n, code]: &[LV; 2]| Some((n.as_integer()?, code.as_string()?.as_bytes().to_vec()));
        *kept.borrow_mut() = pairs.as_chunks::<2>().0.iter().filter_map(register).collect();
        Ok(())
    });
    kept.into_inner()
}

/// A job starts with a fresh state (LuaTeX dumps none): no run is its last.
pub(super) fn fresh(m: &mut Machine) {
    for name in [LAST_RUN, RUNS] {
        let slot = m.intern(name);
        if m.env.peek(slot.0).is_some() {
            m.env.set_value(slot, Value::Int(0), true);
        }
    }
}

/// Fails the run.
fn unknown<T>(lua: &State) -> R<T> {
    fail(lua);
    Err(mlua::Error::runtime("satex: unknown"))
}

/// Marks the run failed, keeping the VM's write count at its first failure.
fn fail(lua: &State) {
    let writes = lua.named_registry_value::<mlua::Function>(TRACK).and_then(|t| t.call::<i64>(())).ok();
    if let Some(shared) = lua.app_data_ref::<Shared>()
        && !shared.failed.replace(true)
    {
        shared.failed_writes.set(writes);
    }
}

/// A token object (LuaTeX manual, "The token library"); its fields are
/// read from the machine when asked for.
#[derive(Clone, Copy)]
struct LTok(Token);

impl UserData for LTok {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_meta_function(MetaMethod::Index, |lua, args: MultiValue| dispatch(lua, op("satex.field"), args));
        methods.add_meta_function(MetaMethod::Eq, |_, (a, b): (AnyUserData, AnyUserData)| {
            Ok(match (a.borrow::<LTok>(), b.borrow::<LTok>()) {
                (Ok(a), Ok(b)) => a.0.tok == b.0.tok,
                _ => false,
            })
        });
    }
}

/// The run a dispatched library function acts in.
pub(super) struct Run<'r, 'a> {
    m: &'r mut Machine<'a>,
    span: Span,
    out: Vec<Pending>,
    /// The bytes it may still print, as tokens.
    room: usize,
    /// The modules being loaded, innermost last.
    files: Vec<crate::engine::tex::FileId>,
    /// The modules whose loading stopped.
    stopped: Vec<crate::engine::tex::FileId>,
    /// What `token.put_next` puts back inside `tex.runtoks`, innermost last.
    captured: Vec<Vec<Token>>,
    /// What the first run's library calls returned, in order. A run stopping at a test of an unknown value runs again per
    /// outcome: up to that test it gets these, so the machine sees each call once.
    log: Vec<MultiValue>,
    /// The same calls as a cache keeps them, and a digest of what they asked and got.
    calls: Vec<Call>,
    digest: Digest,
    /// In such a later run, the call it is at.
    at: Option<usize>,
    /// What `token.put_next` put back after the test, kept for this outcome's text.
    put: Vec<Token>,
}

impl<'r, 'a> Run<'r, 'a> {
    fn new(m: &'r mut Machine<'a>, span: Span) -> Self {
        let room = lua_memory(m) as usize;
        Run {
            m,
            span,
            out: Vec::new(),
            room,
            files: Vec::new(),
            stopped: Vec::new(),
            captured: Vec::new(),
            log: Vec::new(),
            calls: Vec::new(),
            digest: Digest::new(),
            at: None,
            put: Vec::new(),
        }
    }
}

enum Pending {
    Print(Print),
    Tokens(Vec<Token>),
    /// The text of an unknown value.
    Unknown,
}

type Op = for<'r, 'a> fn(&RefCell<Run<'r, 'a>>, &State, MultiValue) -> R<MultiValue>;

/// The library functions that act on the machine, by `library.field`;
/// `satex.*` are the prelude's.
const OPS: &[(&str, Op)] = &[
    ("satex.field", field),
    ("satex.tex_index", tex_index),
    ("satex.register_get", register_get),
    ("satex.register_set", register_set),
    ("satex.searcher", searcher),
    ("satex.loadfile", loadfile),
    ("satex.enter_file", enter_file),
    ("satex.leave_file", leave_file),
    ("satex.capture", capture),
    ("satex.read_file", read_file),
    ("satex.random", random),
    ("satex.getenv", getenv),
    ("satex.program", program),
    ("satex.file", file),
    ("satex.note", note),
    ("satex.typesets", typesets),
    ("satex.chdir", chdir),
    ("satex.parameter_set", parameter_set),
    ("satex.font_provides", font_provides),
    ("font.id", font_id),
    ("token.scan_string", scan_string),
    ("token.scan_argument", scan_argument),
    ("token.scan_int", scan_int),
    ("token.scan_integer", scan_int),
    ("token.scan_dimen", scan_dimen),
    ("token.scan_keyword", scan_keyword),
    ("token.scan_csname", scan_csname),
    ("token.scan_token", scan_token),
    ("token.scan_toks", scan_toks),
    ("token.get_next", get_next),
    ("token.put_next", put_next),
    ("token.new", new_token),
    ("token.create", create),
    ("token.is_defined", is_defined),
    ("token.get_macro", get_macro),
    ("token.set_macro", set_macro),
    ("token.set_char", set_char),
    ("token.set_lua", set_lua),
    ("tex.write", tex_write),
    ("tex.sp", tex_sp),
    ("tex.print", |run, lua, args| print(run, lua, args, true)),
    ("tex.sprint", |run, lua, args| print(run, lua, args, false)),
    ("tex.tprint", tex_tprint),
    ("tex.cprint", tex_cprint),
    ("tex.getcatcode", get_catcode),
    ("tex.setcatcode", set_catcode),
    ("tex.setlccode", |run, lua, args| set_case_code(run, lua, args, CodeTable::Lower, CodeTable::Upper)),
    ("tex.setuccode", |run, lua, args| set_case_code(run, lua, args, CodeTable::Upper, CodeTable::Lower)),
    ("tex.setsfcode", set_space_code),
    ("tex.setmathcode", set_math_code),
    ("tex.setdelcode", set_del_code),
    ("tex.enableprimitives", enable_primitives),
    ("tex.extraprimitives", extra_primitives),
    ("kpse.find_file", find_file),
    ("satex.loader_field", loader_field),
    ("satex.loader_callbacks", loader_callbacks),
    ("os.date", os_date),
    ("pdf.getcreationdate", creation_date),
    ("status.luatex_engine", luatex_engine),
    ("satex.release", release),
    ("status.ini_version", ini_version),
    ("status.shell_escape", shell_escape),
    ("status.safer_option", safer_option),
    ("satex.argument", argument),
    ("status.kpse_used", kpse_used),
    ("status.filename", filename),
    ("callback.jobname", job_name),
    ("lfs.attributes", attributes),
    ("md5.sum", md5_sum),
];

fn op(name: &str) -> usize {
    OPS.iter().position(|(n, _)| *n == name).expect("an op")
}

/// The list a document's table holds. Rust reads it raw, past the VM's check for keys a stopped run may have added.
fn list(lua: &State, table: &Table) -> R<Vec<LV>> {
    lua.named_registry_value::<mlua::Function>(WHOLE)?.call::<()>(table)?;
    table.sequence_values().collect()
}

/// Calls library function `k` through the current run's dispatcher.
fn dispatch(lua: &State, k: usize, mut args: MultiValue) -> R<MultiValue> {
    let Some(d) = lua.app_data_ref::<Shared>().and_then(|s| s.dispatch.borrow().last().cloned()) else {
        return unknown(lua);
    };
    args.push_front(LV::Integer(k as i64));
    d.call(args)
}

/// Sets Lua's library functions, the LuaTeX globals and the prelude up.
fn new_state(memory: u64, steps: u64, jit: bool) -> R<State> {
    let lua = bounded(StdLib::UTF8 | StdLib::COROUTINE, memory, steps, 0)?;
    lua.set_app_data(Shared::default());
    lua.set_named_registry_value(FUNCTIONS, lua.create_table()?)?;
    let unknown_mt = lua.create_table()?;
    for mm in
        [MetaMethod::Call, MetaMethod::NewIndex, MetaMethod::Lt, MetaMethod::Le, MetaMethod::Eq, MetaMethod::ToString]
    {
        unknown_mt.set(mm.name(), lua.create_function(|lua, _: MultiValue| -> R<()> { unknown(lua) })?)?;
    }
    for mm in [
        MetaMethod::Index,
        MetaMethod::Add,
        MetaMethod::Sub,
        MetaMethod::Mul,
        MetaMethod::Div,
        MetaMethod::Mod,
        MetaMethod::Pow,
        MetaMethod::Unm,
        MetaMethod::IDiv,
        MetaMethod::BAnd,
        MetaMethod::BOr,
        MetaMethod::BXor,
        MetaMethod::BNot,
        MetaMethod::Shl,
        MetaMethod::Shr,
        MetaMethod::Concat,
        MetaMethod::Len,
    ] {
        unknown_mt.set(mm.name(), lua.create_function(|lua, _: MultiValue| marker(lua))?)?;
    }
    lua.set_type_metatable::<mlua::LightUserData>(Some(unknown_mt));
    let libraries = lua.create_table()?;
    for (k, (name, _)) in OPS.iter().enumerate() {
        let (library, field) = name.split_once('.').expect("library.field");
        let table: Table = match libraries.get::<Option<Table>>(library)? {
            Some(t) => t,
            None => {
                let t = lua.create_table()?;
                libraries.set(library, t.clone())?;
                t
            }
        };
        table.set(field, lua.create_function(move |lua, args: MultiValue| dispatch(lua, k, args))?)?;
    }
    let satex: Table = libraries.get("satex")?;
    satex.set("marker", marker(&lua)?)?;
    satex.set("fields", FIELDS)?;
    satex.set("jit", jit)?;
    let stop = lua.create_function(|lua, ()| -> R<()> { unknown(lua) })?;
    satex.set("file_of", file_of(&lua, &stop)?)?;
    satex.set("unknown", stop)?;
    satex.set(
        "failed",
        lua.create_function(|lua, ()| Ok(lua.app_data_ref::<Shared>().is_some_and(|s| s.failed.get())))?,
    )?;
    satex.set(
        "tainted",
        lua.create_function(|lua, name: LV| {
            Ok(lua.app_data_ref::<Shared>().is_some_and(|s| {
                s.all.get()
                    || matches!(&name, LV::String(n) if n.to_str().is_ok_and(|n| {
                        let named = |kept| s.tainted.borrow().contains(&Write::Global { name: n.to_string(), kept });
                        named(true) || named(false)
                    }))
            }))
        })?,
    )?;
    satex.set("is_token", lua.create_function(|_, v: LV| Ok(matches!(v, LV::UserData(ud) if ud.is::<LTok>())))?)?;
    satex.set("functions", lua.named_registry_value::<Table>(FUNCTIONS)?)?;
    let commands = lua.create_table()?;
    for (k, name) in COMMANDS.iter().enumerate() {
        commands.set(*name, k as i64)?;
    }
    satex.set("commands", commands)?;
    // SAFETY: `luaopen_lpeg` is LPeg's `lua_CFunction`, built against the
    // Lua 5.3 headers of the Lua this state is.
    // SAFETY: (all `create_c_function` below) each is a `lua_CFunction` built against the Lua of this state
    let lpeg = unsafe { lua.create_c_function(luaopen_lpeg) }?.call::<Table>(())?;
    // SAFETY: `satex_track` is a `lua_CFunction` of this state's Lua (vendor/lua/lapi.c).
    lua.set_named_registry_value(TRACK, unsafe { lua.create_c_function(satex_track) }?)?;
    // SAFETY: `satex_step` and `satex_stampfield` are `lua_CFunction`s of this state's Lua (vendor/lua/lapi.c).
    lua.set_named_registry_value(STEP, unsafe { lua.create_c_function(satex_step) }?)?;
    // SAFETY: as above.
    lua.set_named_registry_value(STAMP, unsafe { lua.create_c_function(satex_stampfield) }?)?;
    // SAFETY: `satex_choices` is a `lua_CFunction` of this state's Lua (vendor/lua/lapi.c).
    lua.set_named_registry_value(CHOICES, unsafe { lua.create_c_function(satex_choices) }?)?;
    // SAFETY: `lua_CFunction`s of this state's Lua (vendor/lua/lapi.c).
    satex.set("userdata", unsafe { lua.create_c_function(satex_userdata) }?)?;
    // SAFETY: as above.
    satex.set("held", unsafe { lua.create_c_function(satex_held) }?)?;
    // SAFETY: as above.
    let mark = unsafe { lua.create_c_function(satex_mark) }?;
    // SAFETY: as above.
    lua.set_named_registry_value(FIELDS_OF, unsafe { lua.create_c_function(satex_fields) }?)?;
    // SAFETY: as above.
    lua.set_named_registry_value(UPVALUES, unsafe { lua.create_c_function(satex_upvalues) }?)?;
    // SAFETY: as above.
    lua.set_named_registry_value(WHOLE, unsafe { lua.create_c_function(satex_whole) }?)?;
    // SAFETY: as above.
    lua.set_named_registry_value(NTH, unsafe { lua.create_c_function(satex_nth) }?)?;
    libraries.set("lpeg", lpeg)?;
    let (dump, undump): (mlua::Function, mlua::Function) =
        lua.load(PRELUDE).set_name("=satex").set_mode(ChunkMode::Text).call(libraries)?;
    lua.set_named_registry_value(DUMP, dump)?;
    lua.set_named_registry_value(UNDUMP, undump)?;
    // Raw fields of `tex` are its functions, the rest TeX's own ([`super::reach::Set`]).
    let tex: Table = lua.globals().raw_get("tex")?;
    for table in [tex.raw_get::<LV>("count")?, tex.raw_get("dimen")?, LV::Table(tex)] {
        mark.call::<()>((ENGINE, table))?;
    }
    mark.call::<()>(FIXED)?;
    Ok(lua)
}

/// What the state of `m` may hold, and what a run may print: `lua.memory`, at most a quarter of `limits.memory`.
fn lua_memory(m: &Machine) -> u64 {
    match m.cfg.limits.memory.as_u64() {
        0 => m.cfg.lua.memory.as_u64(),
        all => (all / 4).min(m.cfg.lua.memory.as_u64()),
    }
}

/// The state of this machine, made on first use.
fn state(m: &mut Machine) -> Option<State> {
    if m.lua.state.is_none() {
        let lua = new_state(lua_memory(m), m.cfg.lua.steps, m.out.plugins.runs_luajit()).ok()?;
        // The platform the document is built on, as kpathsea lookups assume.
        let kind = match m.out.plugins.platform {
            super::super::Platform::Linux | super::super::Platform::Macos => "unix",
            super::super::Platform::Windows => "windows",
        };
        let os: Table = lua.globals().raw_get("os").ok()?;
        os.raw_set("type", kind).ok()?;
        if m.assumes("assume_environment", |a| a.assume_environment) {
            let getenv = lua.create_function(|lua, args| dispatch(lua, op("satex.getenv"), args)).ok()?;
            os.raw_set("getenv", getenv).ok()?;
        }
        // The registers of the format the job started from.
        if let Ok(undump) = lua.named_registry_value::<mlua::Function>(UNDUMP) {
            for (n, text) in m.lua.dumped.iter() {
                undump.call::<()>((*n, lua.create_string(text).ok()?)).ok()?;
            }
        }
        m.lua.state = Some(lua);
    }
    m.lua.state.clone()
}

/// Makes what `writes` name unknown. A global that is set again (`n = 1`, not `n = n or {}`) is removed, so it reads
/// through `__index` as unknown: the stopped rest would write another value. A field or a function's local holds the
/// unknown value. `Err`: the state is not what the runs made of it any more.
fn taint(lua: &State, shared: &Shared, writes: &Taint) -> R<()> {
    let g = lua.globals();
    let fields: mlua::Function = lua.named_registry_value(FIELDS_OF)?;
    let upvalues: mlua::Function = lua.named_registry_value(UPVALUES)?;
    let source = |name: &str| match name.strip_prefix(CHUNK) {
        Some(code) => chunk_name(lua, code),
        None => name.to_string(),
    };
    let here: Vec<Write> = writes.iter().map(|w| renamed(w, &source)).collect();
    // Every table is found before the first write moves one.
    let mut tables: Vec<(Vec<Table>, &Option<String>, bool)> = Vec::new();
    for write in &here {
        if let Write::Field { places: Some(places), key, kept } = write {
            let found = places.iter().map(|p| tables_at(lua, &upvalues, p)).collect::<R<Vec<_>>>()?;
            tables.push((found.concat(), key, *kept));
        }
    }
    let set = |v: &LV| !matches!(v, LV::Nil | LV::Boolean(false)) && !is_unknown(v);
    for (found, key, kept) in tables {
        for table in found {
            if let Some(key) = key.as_ref().filter(|_| kept)
                && set(&table.raw_get::<LV>(key.as_str())?)
            {
                continue;
            }
            fields.call::<()>((table, key.as_deref(), kept))?;
        }
    }
    for write in &here {
        match write {
            Write::Global { name, kept } => {
                if !kept || !set(&g.raw_get::<LV>(name.as_str())?) {
                    g.raw_set(name.as_str(), LV::Nil)?;
                }
            }
            Write::Globals => shared.all.set(true),
            Write::Upvalue { source, name } => _ = upvalues.call::<LV>((source.as_str(), name.as_str(), true))?,
            Write::Field { places: None, key: Some(key), .. } => fields.call::<()>((LV::Nil, key.as_str()))?,
            Write::Field { .. } => {}
        }
    }
    shared.tainted.borrow_mut().extend(writes.iter().cloned());
    Ok(())
}

/// What `writes` name is no more this path's, which lacks the state's last runs: the values stay, being other paths'.
fn stamp(lua: &State, shared: &Shared, writes: &Taint) -> R<()> {
    let upvalues: mlua::Function = lua.named_registry_value(UPVALUES)?;
    let field: mlua::Function = lua.named_registry_value(STAMP)?;
    let source = |name: &str| match name.strip_prefix(CHUNK) {
        Some(code) => chunk_name(lua, code),
        None => name.to_string(),
    };
    step(lua, shared, (shared.chain.borrow().len(), None), false)?;
    for write in writes.iter().map(|w| renamed(w, &source)) {
        match &write {
            Write::Global { name, .. } => field.call::<()>((lua.globals(), name.as_str()))?,
            Write::Globals => field.call::<()>(lua.globals())?,
            Write::Upvalue { source, name } => {
                upvalues.call::<LV>((source.as_str(), name.as_str(), false, true)).map(drop)?;
            }
            Write::Field { places: None, key, .. } => field.call::<()>((LV::Nil, key.as_deref()))?,
            Write::Field { places: Some(places), key, .. } => {
                for place in places {
                    for table in tables_at(lua, &upvalues, place)? {
                        field.call::<()>((table, key.as_deref()))?;
                    }
                }
            }
        }
    }
    Ok(())
}

/// The tables at `place` in the state as it stands.
fn tables_at(lua: &State, upvalues: &mlua::Function, place: &Place) -> R<Vec<Table>> {
    let mut found: Vec<LV> = match &place.root {
        Root::Global(name) => vec![lua.globals().raw_get(name.as_str())?],
        Root::Functions => vec![LV::Table(functions(lua, false)?)],
        Root::Upvalue(source, name) => {
            let held: Table = upvalues.call((source.as_str(), name.as_str(), false))?;
            held.sequence_values().collect::<R<_>>()?
        }
    };
    let tables = |found: Vec<LV>| found.into_iter().filter_map(|v| if let LV::Table(t) = v { Some(t) } else { None });
    for step in &place.path {
        let mut next = Vec::new();
        for table in tables(found) {
            match step {
                Some(key) => next.push(table.raw_get(key.as_str())?),
                None => next.extend(table.pairs::<LV, LV>().filter_map(Result::ok).map(|(_, v)| v)),
            }
        }
        found = next;
    }
    Ok(tables(found).collect())
}

/// The line of `source` the innermost frame of `trace` stopped at: 1 when
/// none tells.
fn stopped_at(trace: &str, source: &str) -> usize {
    trace
        .lines()
        .filter_map(|line| {
            let (src, rest) = line.trim().rsplit_once(": in ").map(|(a, _)| a)?.rsplit_once(':')?;
            let src = src.trim_start_matches("...");
            (source.ends_with(src) && !src.is_empty()).then(|| rest.parse().ok()).flatten()
        })
        .next()
        .unwrap_or(1)
}

/// `text` from line `from` on.
fn after(text: &str, from: usize) -> String {
    text.lines().skip(from.saturating_sub(1)).collect::<Vec<_>>().join("\n")
}

/// The text of lines `from..=to` of a Lua file or kept chunk.
fn lines(lua: &State, path: &str, from: usize, to: usize) -> Option<String> {
    let text = source_text(lua, path)?;
    Some(text.lines().skip(from.saturating_sub(1)).take((to + 1).saturating_sub(from)).collect::<Vec<_>>().join("\n"))
}

/// What a run puts into the input, and whether the text of an unknown value stands in it.
pub(super) type Printed = (Vec<Token>, bool);

/// Runs `work` with the libraries acting on `m`: the tokens it puts into the input, or `None` if it did not finish or met
/// an unknown.
fn enter(
    m: &mut Machine,
    span: Span,
    what: What,
    text: Option<String>,
    origin: Option<Origin>,
    work: impl Fn(&State) -> R<()>,
) -> Option<Printed> {
    let starts = m.lua.depth < m.cfg.lua.depth && m.cfg.lua.run;
    let written = m.lua.written.take();
    let lua = state(m)?;
    let outer = m.lua.depth == 0;
    // The state's runs this path has, where it lacks some.
    let mut lacks = None;
    let (failed_before, failed_writes_before) = {
        if !in_step(m) {
            m.spoil_recording("its Lua state is another path's");
            lacks = common(m, &*lua.app_data_ref::<Shared>()?);
        }
        if !in_step(m) && lacks.is_none() {
            if m.cfg.verbose >= 3 {
                let at = (m.out.file_name(span.file).to_string(), span.line);
                let value = |name: &str| m.out.interner.lookup(name).map(|slot| m.env.value(slot));
                let least = lua.app_data_ref::<Shared>().map_or(0, |shared| shared.least.get());
                let (last, runs) = (value(LAST_RUN), value(RUNS));
                crate::util::progress::note!(
                    "satex: Lua at {}:{} not run: the state is not this path's ({last:?}, {runs:?}, least {least})",
                    at.0,
                    at.1
                );
            }
            return None;
        }
        for name in [LAST_RUN, UNFINISHED] {
            let slot = m.intern(name);
            m.env.note_read(slot, crate::engine::env::ReadKind::Value);
        }
        let shared = lua.app_data_ref::<Shared>()?;
        shared.ran.set(shared.ran.get() + 1);
        (shared.failed.replace(false), shared.failed_writes.take())
    };
    let steps = m.cfg.limits.steps.saturating_sub(m.out.steps).min(m.cfg.lua.steps);
    let seconds = match m.cfg.limits.seconds {
        0 => 0,
        all => all.saturating_sub(m.clocked().as_secs()).max(1),
    };
    let began = std::time::Instant::now();
    if outer {
        limit(&lua, steps, seconds).ok()?;
    }
    let track: mlua::Function = lua.named_registry_value(TRACK).ok()?;
    // Whether the run wrote state it found: unless the VM's count says it did not, it did.
    let mut wrote = true;
    // An outcome's run wrote: the state is then no path's, this one's neither.
    let mut spoiled = false;
    // A run inside one on a path that lacks runs lacks them too.
    let (step_before, since) = {
        let before = lua.app_data_ref::<Shared>()?.step.get();
        (before, before.1.filter(|_| !outer).into_iter().chain(lacks).min())
    };
    let mut stale = false;
    m.lua.depth += 1;
    let outcomes = m.cfg.lua.outcomes;
    let run = RefCell::new(Run::new(m, span));
    // The texts of the runs per outcome, where the first run stopped at a test of an unknown.
    let mut texts: Vec<(Vec<Pending>, Vec<Token>)> = Vec::new();
    let result = lua.scope(|scope| {
        let d = scope.create_function(|lua, mut args: MultiValue| {
            let Some(LV::Integer(k)) = args.pop_front() else { return unknown(lua) };
            let Some((name, f)) = usize::try_from(k).ok().and_then(|k| OPS.get(k)) else { return unknown(lua) };
            // What it asks for may be no value of this path.
            if satex_is_stale() != 0 {
                return unknown(lua);
            }
            let again = {
                let mut run = run.borrow_mut();
                let at = run.at;
                run.at = at.map(|i| i + 1);
                at.map(|i| run.log.get(i).cloned())
            };
            match again {
                Some(Some(result)) => return Ok(result),
                Some(None) if !AFTER_CHOICE.contains(name) => {
                    deed(&mut run.borrow_mut(), lua, name, &args);
                    return unknown(lua);
                }
                _ => {}
            }
            if again.is_some() {
                return f(&run, lua, args);
            }
            // What the calls keep is the run's own memory: past `limits.memory` it ends here.
            if crate::analysis::budget::over() {
                return unknown(lua);
            }
            let shared = lua.app_data_ref::<Shared>().ok_or_else(|| mlua::Error::runtime("satex: no state"))?;
            let (asked, before) = (asked(&*run.borrow().m, name, &args), shared.runs.borrow().len());
            let result = f(&run, lua, args);
            let runs = shared.runs.borrow_mut().split_off(before);
            let mut run = run.borrow_mut();
            let answer = answered(&result, shared.failed.get());
            if result.is_ok() && matches!(answer, Answer::Unknown) {
                run.m.spoil_recording("its Lua got an answer no cache keeps");
            }
            run.digest.put(&(k, asked));
            let Run { m, digest, .. } = &mut *run;
            put_answer(digest, m, &answer);
            run.calls.push(Call { op: k as u8, args: asked, runs, answer });
            if let Ok(result) = &result {
                run.log.push(result.clone());
            }
            result
        })?;
        lua.app_data_ref::<Shared>()
            .ok_or_else(|| mlua::Error::runtime("satex: no state"))?
            .dispatch
            .borrow_mut()
            .push(d);
        let shared = lua.app_data_ref::<Shared>().ok_or_else(|| mlua::Error::runtime("satex: no state"))?;
        let stamp = shared.chain.borrow().len() + 1;
        let stale_before = step(&lua, &shared, (stamp, since), false)?;
        // The outermost run is one epoch: what it makes is fresh, writing it is no change.
        let before = track.call::<i64>(outer.then_some(true));
        // Code that may not run stops where it starts.
        let mut result = if starts { work(&lua) } else { unknown(&lua) };
        let mut after = track.call::<i64>(outer.then_some(false));
        // Stopped at a test of an unknown with no write: a run per outcome, each from the start with its tests' outcomes so
        // far; their prints are one of their texts. A run that writes or acts on the machine after a test ends them all.
        let choices: mlua::Function = lua.named_registry_value(CHOICES)?;
        let asked = choices.call::<bool>((0, 0)).unwrap_or(false);
        let clean = |before: &R<i64>, after: &R<i64>| matches!((before, after), (Ok(b), Ok(a)) if a == b);
        if outer && asked && result.is_err() && clean(&before, &after) {
            let (out, calls) = {
                let run = run.borrow();
                (run.out.len(), run.log.len())
            };
            let mut open: Vec<(u32, u32)> = vec![(1, 1), (0, 1)];
            let mut runs = 1;
            let mut done = Vec::new();
            while let Some((bits, n)) = open.pop() {
                runs += 1;
                if runs > outcomes {
                    done.clear();
                    break;
                }
                if let Some(shared) = lua.app_data_ref::<Shared>() {
                    shared.clear_failure();
                }
                {
                    let mut run = run.borrow_mut();
                    run.out.truncate(out);
                    run.log.truncate(calls);
                    run.put.clear();
                    run.at = Some(0);
                }
                choices.call::<bool>((bits, n))?;
                let start = track.call::<i64>(true);
                let one = work(&lua);
                let end = track.call::<i64>(false);
                let asked = choices.call::<bool>((0, 0)).unwrap_or(false);
                // Counted where the run failed: later writes are the error's way out.
                let at_failure = lua.app_data_ref::<Shared>().and_then(|shared| shared.failed_writes.take());
                if !clean(&start, &at_failure.map_or(end.clone(), Ok)) {
                    // A store the VM does not stop (a raw set) was one outcome's: no path's state.
                    after = end;
                    spoiled = true;
                    done.clear();
                    break;
                }
                match one {
                    Ok(()) => {
                        let mut run = run.borrow_mut();
                        let put = std::mem::take(&mut run.put);
                        done.push((run.out.split_off(out), put));
                    }
                    Err(_) if asked && n < MAX_CHOICES => open.extend([(bits | 1 << n, n + 1), (bits, n + 1)]),
                    Err(_) => {
                        done.clear();
                        break;
                    }
                }
            }
            run.borrow_mut().at = None;
            if !done.is_empty() {
                if let Some(shared) = lua.app_data_ref::<Shared>() {
                    shared.clear_failure();
                }
                result = Ok(());
                texts = done;
            }
        }
        // The writes that follow a run inside another are the outer one's again.
        stale = {
            let stamp = shared.chain.borrow().len() + 1;
            step(&lua, &shared, if outer { (0, None) } else { (stamp, step_before.1) }, stale_before)?
        };
        if let Some(shared) = lua.app_data_ref::<Shared>() {
            shared.dispatch.borrow_mut().pop();
            let at_failure = shared.failed_writes.replace(failed_writes_before);
            if let (Ok(before), Ok(after)) = (before, after) {
                wrote = at_failure.unwrap_or(after) != before;
            }
        }
        result
    });
    let Run { m, out, room, stopped, calls, digest, .. } = run.into_inner();
    m.lua.depth -= 1;
    let memory = |e: &mlua::Error| ["memory error", "not enough memory"].iter().any(|w| e.to_string().contains(w));
    let (left, full) = if outer { limit(&lua, m.cfg.lua.steps, 0).ok()? } else { (0, false) };
    let cut = if left < 0 {
        // The one of the three it was held to that is used up.
        Some(if seconds > 0 && began.elapsed().as_secs() >= seconds {
            ("limits.seconds", m.cfg.limits.seconds.to_string())
        } else if steps < m.cfg.lua.steps {
            ("limits.steps", m.cfg.limits.steps.to_string())
        } else {
            ("lua.steps", m.cfg.lua.steps.to_string())
        })
    } else if full || room == 0 || result.as_ref().is_err_and(memory) {
        Some(match lua_memory(m) < m.cfg.lua.memory.as_u64() {
            true => ("limits.memory", m.cfg.limits.memory.display().iec().to_string()),
            false => ("lua.memory", m.cfg.lua.memory.display().iec().to_string()),
        })
    } else {
        None
    };
    let lost = spoiled || cut.is_some();
    let failed = {
        let shared = lua.app_data_ref::<Shared>()?;
        if outer {
            m.out.steps += steps.saturating_sub(left.max(0) as u64);
        }
        // A `pcall` may have caught the limit's error: what ran on is no result.
        let failed = result.is_err() || cut.is_some() || shared.failed.replace(failed_before) || stale;
        // A run that changed the state is now the state's last, and this path's. A run that wrote nothing leaves both,
        // failed or not: its taint only makes missing globals unknown, over-approximating them for siblings too, so forked
        // paths stay in step.
        if wrote {
            use std::hash::BuildHasher;
            let h = crate::engine::tex::NameHash.hash_one((shared.last.get(), &what, &text, digest.0));
            shared.changed((h >> 1) as i64 | 1);
            // A path that lacks runs stores nothing, so what the count tells of is the host's: no path has it.
            if !spoiled && lacks.is_none() {
                let runs = shared.chain.borrow().len() as i64;
                for (name, value) in [(LAST_RUN, shared.last.get()), (RUNS, runs)] {
                    let slot = m.intern(name);
                    m.env.set_value(slot, Value::Int(value), true);
                }
            }
        }
        failed
    };
    if lost {
        m.spoil_recording(if spoiled { "an outcome of its Lua changed the state" } else { "a limit cut its Lua" });
    }
    if let Some((key, value)) = &cut {
        let what = format!("{key} ({value}) was reached. The result of this Lua is unknown");
        m.diagnose(crate::analysis::facts::Code::LimitReached, span, what);
    }
    let mut unfinished = Taint::default();
    let mut lost = lost;
    if failed {
        // What did not run: the chunk or function from where it stopped,
        // and the modules whose loading stopped, from where they did.
        let trace = result.as_ref().err().map(ToString::to_string).unwrap_or_default();
        if failed && m.cfg.verbose >= 3 {
            crate::util::progress::note!("satex: Lua at {}:{} stopped: {trace}", m.out.file_name(span.file), span.line);
        }
        // Lua's own error in a chunk the document wrote, or a package around its text (`\luaexec`): LuaTeX stops
        // with the same text. A library's own Lua is assumed to run, so an error of a mixed chunk counts where it
        // is one of syntax.
        if cut.is_none()
            && !spoiled
            && let Some(at) = match written {
                _ if m.own_file(span.file) => Some(span),
                Some((at, whole)) if whole || trace.starts_with("syntax error: ") => Some(at),
                _ => None,
            }
            && let What::Chunk(code) = &what
            && !code.chars().any(crate::engine::tex::is_unknown_char)
            && let Some(error) = own_error(&trace)
        {
            m.tex_error(&error, at);
        }
        // A chunk Lua cannot parse ran nothing.
        if cut.is_none()
            && !spoiled
            && let (What::Chunk(code), Err(mlua::Error::SyntaxError { .. })) = (&what, &result)
            && !code.chars().any(|c| crate::engine::tex::is_unknown_char(c) || matches!(c, '\u{1}'..='\u{8}'))
        {
            return Some(Printed::default());
        }
        let line = text.as_ref().map_or(1, |text| stopped_at(&trace, &chunk_name(&lua, text)));
        let mut texts = vec![(text, line)];
        let paths: Vec<String> =
            stopped.iter().map(|&f| m.out.files.get(f as usize).map(|f| f.path.clone()).unwrap_or_default()).collect();
        for path in &paths {
            texts.push((crate::project::overlay::read_to_string(path.as_ref()).ok(), stopped_at(&trace, path)));
        }
        // A function's definers may sit anywhere in its file.
        if let Some(Origin { file: path, lines: span, .. }) = &origin
            && let Some(file) = source_text(&lua, path)
        {
            let (from, to) = *span;
            // From where the body stopped.
            let line = stopped_at(&trace, path).clamp(from, to.max(from));
            let whole = texts[0].0.clone().filter(|_| line == from);
            let own = whole.or_else(|| lines(&lua, path, line, to)).unwrap_or_default();
            super::undefine(m, &file, &own);
        }
        for (text, line) in &texts {
            if let Some(text) = text {
                super::undefine(m, text, &after(text, *line));
            }
        }
        match &texts[0].0 {
            Some(text) => {
                let reached = reached(m, &origin.as_ref().map_or(Code::Chunk(text), Code::Function), &paths);
                unfinished = reached.writes.iter().map(|w| renamed(w, &|name| kept_source(&lua, name))).collect();
            }
            // Code satex has no text of.
            None => _ = unfinished.insert(Write::Globals),
        }
    }
    if lacks.is_some() {
        if failed && let Some(shared) = lua.app_data_ref::<Shared>() {
            may_lack(m, &lua, &shared, &unfinished);
        }
    } else if let Some(shared) = lua.app_data_ref::<Shared>() {
        lost |= failed && !mark_unfinished(m, &lua, &shared, &unfinished);
        // A run inside another may write what only that one made, which is no change by the VM's count.
        let kept = wrote || !outer || calls.iter().any(|c| !c.runs.is_empty());
        if kept || failed {
            let what = if lost { What::Lost } else { what.clone() };
            let calls = kept.then_some(calls);
            shared.runs.borrow_mut().push(Rc::new(LuaRun {
                what,
                calls,
                failed,
                taint: unfinished,
                last: shared.last.get(),
            }));
        }
    }
    if failed {
        return None;
    }
    let mut unknown = false;
    let lacks = |out: &[Pending]| out.iter().any(|p| matches!(p, Pending::Unknown));
    let of = match lacks(&out) || texts.iter().any(|(out, _)| lacks(out)) {
        true => match (&what, &origin) {
            (What::Chunk(code), _) => super::may_print(m, &Code::Chunk(code), span),
            (_, Some(origin)) => super::may_print(m, &Code::Function(origin), span),
            _ => Unk::Any,
        },
        false => Unk::Any,
    };
    let mut spell = |m: &mut Machine, out: Vec<Pending>, ends: bool| {
        let (mut tokens, mut state, n) = (Vec::new(), LineState::New, out.len());
        for (i, pending) in out.into_iter().enumerate() {
            match pending {
                Pending::Print(print) => {
                    tokens.extend(super::print_tokens(m, &print, ends && i + 1 == n, &mut state, span))
                }
                Pending::Tokens(t) => tokens.extend(t),
                Pending::Unknown => {
                    unknown = true;
                    tokens.push(m.unknown_text(of, span));
                }
            }
        }
        tokens
    };
    let mut tokens = spell(m, out, texts.is_empty());
    if !texts.is_empty() {
        let texts: Vec<Rc<[Token]>> = texts
            .into_iter()
            .map(|(out, put)| {
                let mut text = spell(m, out, true);
                text.extend(put);
                Rc::from(text)
            })
            .collect();
        tokens.push(m.one_of(texts, span));
    }
    Some((tokens, unknown))
}

/// Lua a path that lacks the state's last runs did not finish may have made `writes`.
fn may_lack(m: &mut Machine, lua: &State, shared: &Shared, writes: &Taint) {
    let runs = shared.chain.borrow().len();
    let done = {
        let stamped = shared.stamped.borrow();
        stamped.0 == runs && writes.is_subset(&stamped.1)
    };
    if done {
        return;
    }
    walk(m, lua, writes);
    // A run inside another goes on with its own stamp.
    let before = shared.step.get();
    let whole = stamp(lua, shared, writes).is_ok();
    let back = step(lua, shared, before, satex_is_stale() != 0).is_ok();
    if whole && back {
        let mut stamped = shared.stamped.borrow_mut();
        if stamped.0 != runs {
            *stamped = (runs, Taint::default());
        }
        stamped.1.extend(writes.iter().cloned());
    } else {
        lose(m, shared);
    }
}

/// Which runs this path has is not known from here on.
fn lose(m: &mut Machine, shared: &Shared) {
    // A path that has no more than the runs before it can not count on them either: a loop may leave the count open.
    shared.least.set(shared.chain.borrow().len());
    for name in [LAST_RUN, RUNS] {
        let slot = m.intern(name);
        m.env.set_value(slot, Value::Unknown, true);
    }
}

/// A function's local is looked for through every object Lua holds: the line pays for the walk.
fn walk(m: &mut Machine, lua: &State, writes: &Taint) {
    let local = |p: &Place| matches!(p.root, Root::Upvalue(..));
    let walks = writes.iter().map(|w| match w {
        Write::Upvalue { .. } => 1,
        Write::Field { places: Some(places), .. } => places.iter().filter(|p| local(p)).count(),
        _ => 0,
    });
    m.env.walked.add(walks.sum::<usize>() * (lua.used_memory() / HEAP_PER_WALK));
}

/// Makes what `writes` name unknown for this path. `false`: this state is no path's from here on.
fn mark_unfinished(m: &mut Machine, lua: &State, shared: &Shared, writes: &Taint) -> bool {
    // Inside a run, what it wrote so far is no run's yet.
    let outer = m.lua.depth == 0;
    let settled = outer && {
        let settled = shared.settled.borrow();
        settled.0 == shared.last.get() && writes.is_subset(&settled.1)
    };
    let whole = settled || taint(lua, shared, writes).is_ok();
    if !settled {
        walk(m, lua, writes);
    }
    if !whole {
        shared.changed(-1);
        lose(m, shared);
    } else if outer && !settled {
        let mut settled = shared.settled.borrow_mut();
        if settled.0 != shared.last.get() {
            *settled = (shared.last.get(), Taint::default());
        }
        settled.1.extend(writes.iter().cloned());
    }
    let mut hash = Digest::new();
    hash.put(&(shared.all.get(), &*shared.tainted.borrow()));
    let slot = m.intern(UNFINISHED);
    m.env.set_value(slot, Value::Int((hash.0 >> 1) as i64), true);
    whole
}

/// Lua that satex did not run may have made `writes`.
pub(super) fn may_have_written(m: &mut Machine, writes: &Taint) {
    if writes.is_empty() || !m.cfg.lua.run {
        return;
    }
    let Some(lua) = state(m) else { return };
    let Some(shared) = lua.app_data_ref::<Shared>() else { return };
    let here = in_step(m);
    if !here && common(m, &shared).is_none() {
        return;
    }
    m.side_effects += 1;
    let taint = writes.iter().map(|w| renamed(w, &|name| kept_source(&lua, name))).collect();
    shared.ran.set(shared.ran.get() + 1);
    if !here {
        return may_lack(m, &lua, &shared, &taint);
    }
    mark_unfinished(m, &lua, &shared, &taint);
    let last = shared.last.get();
    shared.runs.borrow_mut().push(Rc::new(LuaRun { what: What::Lost, calls: None, failed: true, taint, last }));
}

/// Runs a `\directlua` chunk.
pub(super) fn chunk(m: &mut Machine, code: &str, span: Span) -> Option<Printed> {
    // Lua's own state: no kept effect holds it.
    m.side_effects += 1;
    let what = What::Chunk(code.to_string());
    enter(m, span, what.clone(), Some(code.to_string()), None, |lua| what.run(lua))
}

impl What {
    fn run(&self, lua: &State) -> R<()> {
        match self {
            What::Chunk(code) => {
                lua.load(code).set_name(format!("={}", chunk_name(lua, code))).set_mode(ChunkMode::Text).exec()
            }
            What::Function(id, bytecode) => {
                let table = functions(lua, *bytecode)?;
                match table.raw_get::<LV>(*id)? {
                    LV::Function(f) => f.call::<()>(*id),
                    LV::Nil if !bytecode => lua.named_registry_value::<mlua::Function>(WHOLE)?.call(table),
                    _ => unknown(lua),
                }
            }
            What::Lost => unknown(lua),
        }
    }
}

fn functions(lua: &State, bytecode: bool) -> R<Table> {
    match bytecode {
        false => lua.named_registry_value::<Table>(FUNCTIONS),
        true => lua.globals().get::<Table>("lua")?.get::<Table>("bytecode"),
    }
}

/// Where the function at `id` stands.
pub(super) fn origin(m: &mut Machine, id: i64, bytecode: bool) -> Option<Origin> {
    let lua = state(m)?;
    let LV::Function(f) = functions(&lua, bytecode).ok()?.raw_get::<LV>(id).ok()? else { return None };
    origin_of(&lua, f)
}

fn origin_of(lua: &State, f: mlua::Function) -> Option<Origin> {
    let info = f.info();
    let file = info.source?.strip_prefix(['@', '='])?.to_string();
    source_text(lua, &file)?;
    let nth = lua.named_registry_value::<mlua::Function>(NTH).ok()?.call(f).ok()?;
    Some(Origin { file, lines: (info.line_defined?, info.last_line_defined?), nth })
}

/// Calls the function at `id` in `lua.get_functions_table()`, as a
/// command `token.set_lua` made does, with `id` as its argument.
///
/// An empty slot of the table calls nothing; one of `lua.bytecode` ends LuaTeX.
pub(super) fn function(m: &mut Machine, id: i64, bytecode: bool, span: Span) -> Option<Printed> {
    // Lua's own state: no kept effect holds it.
    m.side_effects += 1;
    // What the function may assign when it stops: its own text, else its lines.
    let origin = origin(m, id, bytecode);
    let text = origin.as_ref().and_then(|o| {
        let lua = m.lua.state.as_ref()?;
        super::function_text(&source_text(lua, &o.file)?, o.nth).or_else(|| lines(lua, &o.file, o.lines.0, o.lines.1))
    });
    let what = What::Function(id, bytecode);
    enter(m, span, what.clone(), text, origin, |lua| what.run(lua))
}

// ---- a cache's replay --------------------------------------------------

/// Where the kept runs stand, for [`since`].
pub(crate) fn mark(m: &Machine) -> (usize, u64) {
    let shared = m.lua.state.as_ref().and_then(|lua| lua.app_data_ref::<Shared>());
    shared.map_or((0, 0), |shared| (shared.runs.borrow().len(), shared.ran.get()))
}

/// The runs since `from` that a replay runs again: `Some(None)` if no Lua ran, `None` if the state is not what they made
/// of it for this path.
pub(crate) fn since(m: &Machine, from: (usize, u64)) -> Option<Option<Vec<Rc<LuaRun>>>> {
    if mark(m).1 == from.1 {
        return Some(None);
    }
    let shared = m.lua.state.as_ref()?.app_data_ref::<Shared>()?;
    let runs = shared.runs.borrow().get(from.0..)?.to_vec();
    in_step(m).then_some(Some(runs))
}

/// Runs a cached load's runs again, on the state they were recorded on ([`LAST_RUN`]). Nothing here touches TeX: each
/// library call gets its kept answer, provided it asks what it asked then. `false` if one went another way: the state is
/// then made anew from the runs before.
pub(crate) fn replay(m: &mut Machine, runs: &[Rc<LuaRun>]) -> bool {
    let Some(lua) = state(m).filter(|_| in_step(m)) else { return false };
    let Some(shared) = lua.app_data_ref::<Shared>() else { return false };
    shared.ran.set(shared.ran.get() + 1);
    let before = shared.runs.borrow().len();
    if rerun(m, &lua, &shared, runs) {
        return true;
    }
    // This state is no path's from here on.
    let (last, ran) = (shared.last.replace(-1), shared.ran.get());
    let kept = shared.runs.borrow()[..before].to_vec();
    if m.lua.depth == 0 {
        m.lua.state = None;
        if let Some(lua) = state(m)
            && let Some(shared) = lua.app_data_ref::<Shared>()
        {
            shared.ran.set(ran);
            if !rerun(m, &lua, &shared, &kept) || shared.last.get() != last {
                shared.last.set(-1);
                shared.chain.borrow_mut().clear();
            }
            shared.least.set(shared.chain.borrow().len());
        }
    }
    false
}

fn rerun(m: &Machine, lua: &State, shared: &Shared, runs: &[Rc<LuaRun>]) -> bool {
    runs.iter().all(|run| {
        let same = run_again(m, lua, shared, run, m.lua.depth == 0);
        shared.runs.borrow_mut().push(run.clone());
        same
    })
}

/// Runs `run` again as [`enter`] ran it. Whether it went the same way.
fn run_again(m: &Machine, lua: &State, shared: &Shared, run: &LuaRun, outer: bool) -> bool {
    if let Some(calls) = &run.calls {
        let (at, same) = (Cell::new(0), Cell::new(true));
        let (failed_before, writes_before) = (shared.failed.replace(false), shared.failed_writes.take());
        if outer {
            let _ = limit(lua, m.cfg.lua.steps, m.cfg.limits.seconds);
        }
        let result = lua.scope(|scope| {
            let d = scope.create_function(|lua, mut args: MultiValue| {
                let k = args.pop_front().and_then(|k| k.as_i64()).and_then(|k| usize::try_from(k).ok());
                let call = calls.get(at.replace(at.get() + 1)).filter(|c| {
                    let name = OPS.get(usize::from(c.op)).map_or("", |(name, _)| name);
                    k == Some(c.op.into()) && asked(m, name, &args) == c.args
                });
                match call.filter(|c| c.runs.iter().all(|run| run_again(m, lua, shared, run, false))) {
                    Some(call) => given(m, lua, &call.answer),
                    None => {
                        same.set(false);
                        unknown(lua)
                    }
                }
            })?;
            let track: mlua::Function = lua.named_registry_value(TRACK)?;
            shared.dispatch.borrow_mut().push(d);
            let before = shared.step.get();
            step(lua, shared, (shared.chain.borrow().len() + 1, None), false)?;
            let _ = track.call::<i64>(outer.then_some(true));
            let result = run.what.run(lua);
            let _ = track.call::<i64>(outer.then_some(false));
            let stamp = shared.chain.borrow().len() + 1;
            step(lua, shared, if outer { (0, None) } else { (stamp, before.1) }, false)?;
            shared.dispatch.borrow_mut().pop();
            // A stop at a test of an unknown value asked for its outcomes: the TeX side has them.
            let _ = lua.named_registry_value::<mlua::Function>(CHOICES)?.call::<bool>((0, 0));
            result
        });
        shared.failed_writes.set(writes_before);
        let failed = result.is_err() || shared.failed.replace(failed_before);
        if !same.get() || at.get() != calls.len() || failed != run.failed {
            return false;
        }
    }
    // A chunk that did not run again may hold the text of a function called later.
    if let What::Chunk(code) = &run.what {
        chunk_name(lua, code);
    }
    let whole = taint(lua, shared, &run.taint).is_ok();
    if shared.last.get() != run.last {
        shared.changed(run.last);
    }
    whole
}

/// A digest of what the call of library function `name` asks, the same in every run: tokens by name.
fn asked(m: &Machine, name: &str, args: &MultiValue) -> u64 {
    fn put(hash: &mut Digest, m: &Machine, v: &LV, depth: usize) {
        // each with its kind: `true`, -1 and "\u{1}" are three values
        match v {
            LV::Boolean(b) => hash.put(&(1u8, b)),
            LV::Integer(n) => hash.put(&(2u8, n)),
            LV::Number(n) => hash.put(&(3u8, n.to_bits())),
            LV::String(s) => hash.put(&(4u8, &*s.as_bytes())),
            LV::Table(t) if depth < 8 => {
                let n = t.raw_len();
                hash.put(&(5u8, n));
                (1..=n).for_each(|i| put(hash, m, &t.raw_get(i).unwrap_or(LV::Nil), depth + 1));
            }
            v => match token_of(v) {
                Some(t) => put_token(hash, m, t),
                None => hash.put(&(6u8, v.type_name())),
            },
        }
    }
    let mut hash = Digest::new();
    // A file's number is the run's own.
    if name != "satex.enter_file" {
        args.iter().for_each(|v| put(&mut hash, m, v, 0));
    }
    hash.0
}

fn put_token(hash: &mut Digest, m: &Machine, t: Token) {
    match t.tok {
        Tok::Cs(sym) => hash.put(&(7u8, m.out.interner.name(sym))),
        Tok::Chr(c, cat) => hash.put(&(8u8, c, cat as u8)),
        Tok::Param(n) => hash.put(&(9u8, n)),
    }
}

fn put_answer(hash: &mut Digest, m: &Machine, answer: &Answer) {
    match answer {
        Answer::Module(at) => {
            let path = m.out.file_name(at.file);
            hash.put(&(m.cache_roots().canonical(path), crate::caches::format::content_hash(path.as_ref())));
        }
        Answer::Error(text) => hash.put(&(10u8, text)),
        Answer::Unknown => hash.put(&11u8),
        Answer::Values(values) => {
            hash.put(&(12u8, values.len()));
            values.iter().for_each(|v| match v {
                Kept::Nil => hash.put(&13u8),
                Kept::Unknown => hash.put(&14u8),
                Kept::Bool(b) => hash.put(&(1u8, b)),
                Kept::Int(n) => hash.put(&(2u8, n)),
                Kept::Text(s) => hash.put(&(4u8, s)),
                Kept::Token(t) => put_token(hash, m, *t),
                Kept::Tokens(list) => {
                    hash.put(&(5u8, list.len()));
                    list.iter().for_each(|t| put_token(hash, m, *t));
                }
            })
        }
    }
}

/// What a library call answered, as a cache keeps it.
fn answered(result: &R<MultiValue>, failed: bool) -> Answer {
    let values = match result {
        Ok(values) => values,
        Err(_) if failed => return Answer::Unknown,
        Err(e) => return Answer::Error(e.to_string()),
    };
    // `compile`'s: the function, its file's name and number.
    if let (Some(LV::Function(_)), Some(LV::Integer(file))) = (values.front(), values.back()) {
        return Answer::Module(Span::new(*file as crate::engine::tex::FileId, 1, 1));
    }
    let kept = |v: &LV| {
        Some(match v {
            LV::Nil => Kept::Nil,
            LV::Boolean(b) => Kept::Bool(*b),
            LV::Integer(n) => Kept::Int(*n),
            LV::String(s) => Kept::Text(s.as_bytes().to_vec()),
            LV::Table(t) => Kept::Tokens(t.sequence_values::<LV>().map(|v| token_of(&v.ok()?)).collect::<Option<_>>()?),
            v if is_unknown(v) => Kept::Unknown,
            v => Kept::Token(token_of(v)?),
        })
    };
    // A value no answer holds makes the replay stop here, which the recording did not: it is refused.
    values.iter().map(kept).collect::<Option<_>>().map_or(Answer::Unknown, Answer::Values)
}

/// `answer` as the call gives it again.
fn given(m: &Machine, lua: &State, answer: &Answer) -> R<MultiValue> {
    match answer {
        Answer::Unknown => unknown(lua),
        Answer::Error(text) => Err(mlua::Error::runtime(text)),
        Answer::Module(at) => {
            let path = m.out.files.get(at.file as usize).map_or("", |f| &f.path);
            ret(lua, (loaded(lua, path)?, path, at.file))
        }
        Answer::Values(values) => values
            .iter()
            .map(|v| {
                Ok(match v {
                    Kept::Nil => LV::Nil,
                    Kept::Bool(b) => LV::Boolean(*b),
                    Kept::Int(n) => LV::Integer(*n),
                    Kept::Text(s) => LV::String(lua.create_string(s)?),
                    Kept::Unknown => marker(lua)?,
                    Kept::Token(t) => token_value(lua, *t)?,
                    Kept::Tokens(list) => LV::Table(
                        lua.create_sequence_from(list.iter().map(|t| token_value(lua, *t)).collect::<R<Vec<_>>>()?)?,
                    ),
                })
            })
            .collect(),
    }
}

// ---- values ------------------------------------------------------------

fn arg(args: &MultiValue, k: usize) -> LV {
    args.get(k).cloned().unwrap_or(LV::Nil)
}

fn ret(lua: &State, v: impl IntoLuaMulti) -> R<MultiValue> {
    v.into_lua_multi(lua)
}

/// A string or number argument as text.
fn text(lua: &State, v: &LV) -> R<String> {
    if is_unknown(v) {
        return unknown(lua);
    }
    match lua.coerce_string(v.clone())? {
        Some(s) => match s.to_str() {
            Ok(s) if !s.chars().any(crate::engine::tex::reserved) => Ok(s.to_string()),
            _ => unknown(lua),
        },
        None => Err(mlua::Error::runtime("string expected")),
    }
}

fn int(lua: &State, v: &LV) -> R<i64> {
    if is_unknown(v) {
        return unknown(lua);
    }
    match lua.coerce_integer(v.clone())? {
        Some(n) => Ok(n),
        None => Err(mlua::Error::runtime("number expected")),
    }
}

fn known<T>(lua: &State, v: Option<T>) -> R<T> {
    match v {
        Some(v) => Ok(v),
        None => unknown(lua),
    }
}

/// `v`, or the unknown value: the run goes on, and ends only where it looks at it.
fn value<T: IntoLua>(lua: &State, v: Option<T>) -> R<MultiValue> {
    match v {
        Some(v) => ret(lua, v.into_lua(lua)?),
        None => ret(lua, marker(lua)?),
    }
}

fn token_value(lua: &State, t: Token) -> R<LV> {
    Ok(LV::UserData(lua.create_userdata(LTok(t))?))
}

fn token_of(v: &LV) -> Option<Token> {
    match v {
        LV::UserData(ud) => ud.borrow::<LTok>().ok().map(|t| t.0),
        _ => None,
    }
}

fn char_of(lua: &State, code: i64) -> R<char> {
    known(lua, crate::engine::tex::char_of(code))
}

/// A category a character token can have on its own.
fn plain_catcode(lua: &State, cat: i64) -> R<Catcode> {
    match u8::try_from(cat).ok().and_then(Catcode::from_u8) {
        Some(
            Catcode::Escape | Catcode::Eol | Catcode::Ignored | Catcode::Active | Catcode::Comment | Catcode::Invalid,
        )
        | None => unknown(lua),
        Some(cat) => Ok(cat),
    }
}

/// The category of a character TeX reads: an active one too, whose number is another command's
/// (LuaTeX: `token.create(126)` and `tex.cprint(13, "~")` give the active `~`).
fn read_catcode(lua: &State, cat: i64) -> R<Catcode> {
    if cat == Catcode::Active as i64 { Ok(Catcode::Active) } else { plain_catcode(lua, cat) }
}

/// The flags after a definition's operands: `"global"`, `"protected"`, …
fn flags(lua: &State, args: &MultiValue, from: usize) -> R<Vec<String>> {
    args.iter().skip(from).map(|v| text(lua, v)).collect()
}

// ---- token objects -----------------------------------------------------

/// LuaTeX's command names, numbered as `token.commands()` numbers them
/// (LuaTeX 1.x); a character's command is its category code.
#[rustfmt::skip]
const COMMANDS: &[&str] = &[
    "relax", "left_brace", "right_brace", "math_shift", "tab_mark", "car_ret", "mac_param", "sup_mark",
    "sub_mark", "endv", "spacer", "letter", "other_char", "par_end", "stop", "delim_num", "char_num",
    "math_char_num", "mark", "node", "xray", "make_box", "hmove", "vmove", "un_hbox", "un_vbox",
    "remove_item", "hskip", "vskip", "mskip", "kern", "mkern", "leader_ship", "halign", "valign", "no_align",
    "vrule", "hrule", "novrule", "nohrule", "insert", "vadjust", "ignore_spaces", "after_assignment",
    "after_group", "partoken_name", "break_penalty", "start_par", "ital_corr", "accent", "math_accent",
    "discretionary", "eq_no", "left_right", "math_comp", "limit_switch", "above", "math_style", "math_choice",
    "non_script", "vcenter", "case_shift", "message", "normal", "extension", "option", "lua_function_call",
    "lua_bytecode_call", "lua_call", "in_stream", "begin_group", "end_group", "omit", "ex_space", "boundary",
    "radical", "super_sub_script", "no_super_sub_script", "math_shift_cs", "end_cs_name", "char_ghost",
    "assign_local_box", "char_given", "math_given", "xmath_given", "last_item", "toks_register",
    "assign_toks", "assign_int", "assign_attr", "assign_dimen", "assign_glue", "assign_mu_glue",
    "assign_font_dimen", "assign_font_int", "assign_hang_indent", "set_aux", "set_prev_graf",
    "set_page_dimen", "set_page_int", "set_box_dimen", "set_tex_shape", "set_etex_shape", "def_char_code",
    "def_del_code", "extdef_math_code", "extdef_del_code", "def_family", "set_math_param", "set_font",
    "def_font", "register", "assign_box_direction", "assign_box_dir", "assign_direction", "assign_dir",
    "combinetoks", "advance", "multiply", "divide", "prefix", "let", "shorthand_def", "def_lua_call",
    "read_to_cs", "def", "set_box", "hyph_data", "set_interaction", "letterspace_font", "expand_font",
    "copy_font", "set_font_id", "undefined_cs", "expand_after", "no_expand", "input", "lua_expandable_call",
    "lua_local_call", "if_test", "fi_or_else", "cs_name", "convert", "variable", "feedback", "the",
    "top_bot_mark", "call", "long_call", "outer_call", "long_outer_call", "end_template", "dont_expand",
    "glue_ref", "shape_ref", "box_ref", "data",
];

fn command(name: &str) -> i64 {
    COMMANDS.iter().position(|c| *c == name).expect("a command") as i64
}

/// What a token is to the engine: its command, its `mode` (the character
/// code, register number, constant or function number) and whether it is
/// expandable and protected.  `None` for a meaning satex has no command for.
fn classify(m: &mut Machine, t: Token) -> Option<(&'static str, Option<i64>, bool, bool)> {
    let meaning = match t.tok {
        Tok::Chr(c, Catcode::Active) => {
            let sym = m.active_sym(c);
            m.env.meaning(sym)
        }
        Tok::Chr(c, cat) => return Some((COMMANDS[cat as usize], Some(c as i64), false, false)),
        Tok::Cs(sym) => m.env.meaning(sym),
        Tok::Param(_) => return None,
    };
    Some(match meaning {
        Meaning::Undefined => ("undefined_cs", Some(0), false, false),
        Meaning::Macro(d) => {
            let name = match (d.long, d.outer) {
                (false, false) => "call",
                (true, false) => "long_call",
                (false, true) => "outer_call",
                (true, true) => "long_outer_call",
            };
            (name, None, true, d.protected)
        }
        Meaning::Char(c, cat) if !matches!(cat, Catcode::Active | Catcode::Escape) => {
            (COMMANDS[cat as usize], Some(c as i64), false, false)
        }
        Meaning::Register(kind, n) if n != crate::engine::tex::UNNUMBERED => {
            let name = match kind {
                RegKind::Count => "assign_int",
                RegKind::Dimen => "assign_dimen",
                RegKind::Skip => "assign_skip",
                RegKind::MuSkip => "assign_mu_skip",
                RegKind::Toks => "assign_toks",
                RegKind::Attribute => "assign_attr",
                RegKind::Char => "char_given",
                RegKind::MathChar => "math_given",
                RegKind::UMathChar => "xmath_given",
                _ => return None,
            };
            (name, Some(n.into()), false, false)
        }
        Meaning::Primitive(Primitive::LuaCall { id, protected }) => {
            (if protected { "lua_call" } else { "lua_expandable_call" }, Some(id.into()), !protected, false)
        }
        _ => return None,
    })
}

fn field<'r, 'a>(run: &RefCell<Run<'r, 'a>>, lua: &State, args: MultiValue) -> R<MultiValue> {
    let Some(t) = token_of(&arg(&args, 0)) else { return unknown(lua) };
    let key = text(lua, &arg(&args, 1))?;
    let mut run = run.borrow_mut();
    let m = &mut *run.m;
    let class = classify(m, t);
    match key.as_str() {
        "csname" => {
            let cs = match t.tok {
                Tok::Cs(sym) => Some(m.name(sym).to_string()).filter(|name| !name.starts_with(ANONYMOUS)),
                Tok::Chr(c, Catcode::Active) => Some(c.to_string()),
                _ => None,
            };
            return ret(lua, cs);
        }
        "active" => return ret(lua, matches!(t.tok, Tok::Chr(_, Catcode::Active))),
        _ => {}
    }
    let Some((cmd, mode, expandable, protected)) = class else { return ret(lua, marker(lua)?) };
    match key.as_str() {
        "command" => ret(lua, command(cmd)),
        "cmdname" => ret(lua, cmd),
        "expandable" => ret(lua, expandable),
        "protected" => ret(lua, protected),
        "mode" => match mode {
            Some(n) => ret(lua, n),
            None => ret(lua, marker(lua)?),
        },
        "index" => match (cmd, mode) {
            (
                "assign_int"
                | "assign_dimen"
                | "assign_skip"
                | "assign_mu_skip"
                | "assign_toks"
                | "char_given"
                | "math_given"
                | "lua_call"
                | "lua_expandable_call",
                Some(n),
            ) => ret(lua, n),
            ("undefined_cs" | "letter" | "other_char" | "spacer", _) => ret(lua, LV::Nil),
            _ => ret(lua, marker(lua)?),
        },
        _ => ret(lua, marker(lua)?),
    }
}

// ---- the token library ---------------------------------------------------

fn scan_string<'r, 'a>(run: &RefCell<Run<'r, 'a>>, lua: &State, _: MultiValue) -> R<MultiValue> {
    let mut run = run.borrow_mut();
    let body = general_text(run.m, true);
    text_value(run.m, lua, &body)
}

fn scan_argument<'r, 'a>(run: &RefCell<Run<'r, 'a>>, lua: &State, args: MultiValue) -> R<MultiValue> {
    let expand = !matches!(arg(&args, 0), LV::Boolean(false));
    let mut run = run.borrow_mut();
    let body = general_text(run.m, expand);
    run.m.ambient_pin(std::slice::from_ref(&body));
    text_value(run.m, lua, &body)
}

/// The general text the input holds, expanded if `expand`.
pub(super) fn general_text(m: &mut Machine, expand: bool) -> Vec<Token> {
    let body = m.read_general_text();
    if expand { m.expand_tokens(Rc::from(body)) } else { body }
}

fn text_value(m: &mut Machine, lua: &State, body: &[Token]) -> R<MultiValue> {
    // Comparing unknown text is a test with two outcomes.
    let body = super::without_par(m, body);
    match m.text_known(&body) {
        Some(text) => ret(lua, text),
        None => ret(lua, marker(lua)?),
    }
}

/// `tex.sp(n|s)`: a number rounded, a dimension's text in scaled points (LuaTeX manual, "The tex library").
fn tex_sp<'r, 'a>(_: &RefCell<Run<'r, 'a>>, lua: &State, args: MultiValue) -> R<MultiValue> {
    match arg(&args, 0) {
        LV::Integer(n) => ret(lua, n),
        LV::Number(n) => ret(lua, (n + 0.5).floor() as i64),
        v => match parse_dimen(&text(lua, &v)?) {
            Some(sp) => ret(lua, sp),
            None => unknown(lua),
        },
    }
}

fn scan_int<'r, 'a>(run: &RefCell<Run<'r, 'a>>, lua: &State, _: MultiValue) -> R<MultiValue> {
    let n = run.borrow_mut().m.scan_int();
    value(lua, n)
}

fn scan_dimen<'r, 'a>(run: &RefCell<Run<'r, 'a>>, lua: &State, _: MultiValue) -> R<MultiValue> {
    let n = run.borrow_mut().m.scan_dimen();
    value(lua, n)
}

fn scan_keyword<'r, 'a>(run: &RefCell<Run<'r, 'a>>, lua: &State, args: MultiValue) -> R<MultiValue> {
    let keyword = text(lua, &arg(&args, 0))?;
    ret(lua, run.borrow_mut().m.scan_keyword(&keyword))
}

fn scan_csname<'r, 'a>(run: &RefCell<Run<'r, 'a>>, lua: &State, _: MultiValue) -> R<MultiValue> {
    let mut run = run.borrow_mut();
    let Some(t) = run.m.next_token() else { return unknown(lua) };
    match t.tok {
        Tok::Cs(sym) => ret(lua, run.m.name(sym).to_string()),
        _ => unknown(lua),
    }
}

fn scan_token<'r, 'a>(run: &RefCell<Run<'r, 'a>>, lua: &State, _: MultiValue) -> R<MultiValue> {
    let t = run.borrow_mut().m.next_x_token();
    ret(lua, token_value(lua, known(lua, t)?)?)
}

fn scan_toks<'r, 'a>(run: &RefCell<Run<'r, 'a>>, lua: &State, args: MultiValue) -> R<MultiValue> {
    if !matches!(arg(&args, 0), LV::Nil | LV::Boolean(false)) {
        return unknown(lua);
    }
    let expand = matches!(arg(&args, 1), LV::Boolean(true));
    let mut run = run.borrow_mut();
    let body = general_text(run.m, expand);
    run.m.ambient_pin(std::slice::from_ref(&body));
    if run.m.has_unknown(&body) {
        return unknown(lua);
    }
    let list = lua.create_table()?;
    for t in body {
        list.raw_push(token_value(lua, t)?)?;
    }
    ret(lua, list)
}

fn get_next<'r, 'a>(run: &RefCell<Run<'r, 'a>>, lua: &State, _: MultiValue) -> R<MultiValue> {
    let t = run.borrow_mut().m.next_token();
    ret(lua, token_value(lua, known(lua, t)?)?)
}

fn put_next<'r, 'a>(run: &RefCell<Run<'r, 'a>>, lua: &State, args: MultiValue) -> R<MultiValue> {
    let mut tokens = Vec::new();
    for v in args.iter() {
        match v {
            LV::Table(table) => {
                for v in list(lua, table)? {
                    tokens.push(known(lua, token_of(&v))?);
                }
            }
            v => tokens.push(known(lua, token_of(v))?),
        }
    }
    let mut run = run.borrow_mut();
    let kept = run.at.is_some();
    match run.captured.last_mut() {
        Some(captured) => {
            tokens.append(captured);
            *captured = tokens;
        }
        None if kept => {
            tokens.append(&mut run.put);
            run.put = tokens;
        }
        None => run.m.push_tokens(Rc::from(tokens)),
    }
    ret(lua, ())
}

/// `tex.runtoks(f)`: `satex.capture(true)` before `f` runs, and
/// `satex.capture(false)` after, which executes what it put back as a
/// local main loop does.
fn capture<'r, 'a>(run: &RefCell<Run<'r, 'a>>, lua: &State, args: MultiValue) -> R<MultiValue> {
    let mut run = run.borrow_mut();
    if matches!(arg(&args, 0), LV::Boolean(true)) {
        run.captured.push(Vec::new());
        return ret(lua, ());
    }
    let Some(tokens) = run.captured.pop() else { return unknown(lua) };
    run.m.run_tokens(Rc::from(tokens));
    ret(lua, ())
}

/// `token.new(code, cmd)`: a token of the command `cmd`.
fn new_token<'r, 'a>(run: &RefCell<Run<'r, 'a>>, lua: &State, args: MultiValue) -> R<MultiValue> {
    let (n, cmd) = (int(lua, &arg(&args, 0))?, int(lua, &arg(&args, 1))?);
    let tok = of_command(&mut run.borrow_mut(), lua, n, cmd)?;
    let span = run.borrow().span;
    ret(lua, token_value(lua, Token::new(tok, span))?)
}

/// The token of the command `cmd` with the code `n`: a character, or a constant or Lua function without a name.
fn of_command(run: &mut Run, lua: &State, n: i64, cmd: i64) -> R<Tok> {
    let name = usize::try_from(cmd).ok().and_then(|cmd| COMMANDS.get(cmd)).copied().unwrap_or_default();
    let (meaning, value) = match name {
        "char_given" | "math_given" => {
            let kind = if name == "char_given" { RegKind::Char } else { RegKind::MathChar };
            let Ok(index) = u16::try_from(n) else { return unknown(lua) };
            (Meaning::Register(kind, index), Some(Value::Int(n)))
        }
        "lua_call" | "lua_expandable_call" => {
            let Ok(id) = u32::try_from(n) else { return unknown(lua) };
            (Meaning::Primitive(Primitive::LuaCall { id, protected: name == "lua_call" }), None)
        }
        _ => return Ok(Tok::Chr(char_of(lua, n)?, plain_catcode(lua, cmd)?)),
    };
    let sym = run.m.intern(&format!("{ANONYMOUS}luatoken.{name}.{n}"));
    run.m.env.set(sym, crate::engine::env::Binding::builtin(meaning), true);
    if let Some(value) = value {
        run.m.env.set_value(sym, value, true);
    }
    Ok(Tok::Cs(sym))
}

/// `token.create("name")`, `token.create(code)` in the current category,
/// `token.create(code, cmd)`.
fn create<'r, 'a>(run: &RefCell<Run<'r, 'a>>, lua: &State, args: MultiValue) -> R<MultiValue> {
    let mut run = run.borrow_mut();
    let span = run.span;
    let first = arg(&args, 0);
    if let LV::String(_) = first {
        let name = text(lua, &first)?;
        let sym = run.m.intern_named(&name);
        return ret(lua, token_value(lua, Token::new(Tok::Cs(sym), span))?);
    }
    let n = int(lua, &first)?;
    let tok = match arg(&args, 1) {
        LV::Nil => {
            let c = char_of(lua, n)?;
            let Some(cat) = run.m.catcodes.cat(c) else { return unknown(lua) };
            Tok::Chr(c, read_catcode(lua, cat as i64)?)
        }
        cmd => of_command(&mut run, lua, n, int(lua, &cmd)?)?,
    };
    ret(lua, token_value(lua, Token::new(tok, span))?)
}

fn is_defined<'r, 'a>(run: &RefCell<Run<'r, 'a>>, lua: &State, args: MultiValue) -> R<MultiValue> {
    let name = text(lua, &arg(&args, 0))?;
    let mut run = run.borrow_mut();
    let sym = run.m.intern_named(&name);
    match run.m.env.meaning(sym) {
        Meaning::Undefined => ret(lua, false),
        Meaning::Unknown => unknown(lua),
        _ => ret(lua, true),
    }
}

fn get_macro<'r, 'a>(run: &RefCell<Run<'r, 'a>>, lua: &State, args: MultiValue) -> R<MultiValue> {
    let name = text(lua, &arg(&args, 0))?;
    let mut run = run.borrow_mut();
    let sym = run.m.intern_named(&name);
    match run.m.env.meaning(sym) {
        Meaning::Macro(d) if d.parameter_text.items.is_empty() => {
            let body = super::without_par(run.m, &d.replacement_text);
            let text = run.m.text_known(&body);
            ret(lua, known(lua, text)?)
        }
        Meaning::Macro(_) | Meaning::Unknown => unknown(lua),
        _ => ret(lua, LV::Nil),
    }
}

/// `token.set_macro([table,] name, [body,] flags…)`: a macro without
/// parameters whose body is `body` read with catcode table `table`.
fn set_macro<'r, 'a>(run: &RefCell<Run<'r, 'a>>, lua: &State, args: MultiValue) -> R<MultiValue> {
    let mut k = 0;
    let table = match arg(&args, 0) {
        LV::Integer(_) | LV::Number(_) => {
            k = 1;
            Some(int(lua, &arg(&args, 0))?)
        }
        _ => None,
    };
    let name = text(lua, &arg(&args, k))?;
    let body = match arg(&args, k + 1) {
        LV::Nil => String::new(),
        v => text(lua, &v)?,
    };
    let flags = flags(lua, &args, k + 2)?;
    if flags.iter().any(|f| !matches!(f.as_str(), "global" | "protected" | "long" | "outer")) {
        return unknown(lua);
    }
    let mut run = run.borrow_mut();
    let span = run.span;
    let print = Print { lines: false, table, strings: vec![body] };
    let body = super::print_tokens(run.m, &print, true, &mut LineState::New, span);
    let def = crate::engine::tex::MacroDef {
        parameter_text: Default::default(),
        arg_spec: None,
        replacement_text: crate::engine::tex::parameterize(body, 9, |sym| run.m.means_param(sym)).into(),
        long: flags.iter().any(|f| f == "long"),
        outer: flags.iter().any(|f| f == "outer"),
        protected: flags.iter().any(|f| f == "protected"),
    };
    let sym = run.m.intern_named(&name);
    let global = flags.iter().any(|f| f == "global");
    run.m.env.set(sym, crate::engine::env::Binding::builtin(Meaning::Macro(Rc::new(def))), global);
    ret(lua, ())
}

/// `token.set_char(name, n, flags…)`: `\chardef`.
fn set_char<'r, 'a>(run: &RefCell<Run<'r, 'a>>, lua: &State, args: MultiValue) -> R<MultiValue> {
    let name = text(lua, &arg(&args, 0))?;
    let n = int(lua, &arg(&args, 1))?;
    let Ok(index) = u16::try_from(n) else { return unknown(lua) };
    let flags = flags(lua, &args, 2)?;
    let global = flags.iter().any(|f| f == "global");
    let mut run = run.borrow_mut();
    let sym = run.m.intern_named(&name);
    run.m.env.set(sym, crate::engine::env::Binding::builtin(Meaning::Register(RegKind::Char, index)), global);
    run.m.env.set_value(sym, Value::Int(n), global);
    ret(lua, ())
}

/// `token.set_lua(name, id, flags…)`: a command that calls function `id`.
fn set_lua<'r, 'a>(run: &RefCell<Run<'r, 'a>>, lua: &State, args: MultiValue) -> R<MultiValue> {
    let name = text(lua, &arg(&args, 0))?;
    let Ok(id) = u32::try_from(int(lua, &arg(&args, 1))?) else { return unknown(lua) };
    let flags = flags(lua, &args, 2)?;
    if flags.iter().any(|f| !matches!(f.as_str(), "global" | "protected")) {
        return unknown(lua);
    }
    let protected = flags.iter().any(|f| f == "protected");
    let global = flags.iter().any(|f| f == "global");
    let mut run = run.borrow_mut();
    let sym = run.m.intern_named(&name);
    let meaning = Meaning::Primitive(Primitive::LuaCall { id, protected });
    run.m.env.set(sym, crate::engine::env::Binding::builtin(meaning), global);
    ret(lua, ())
}

// ---- the tex library -----------------------------------------------------

/// The strings, tokens and unknown values `v` prints, in order. Each byte is a token once read, and counts to `room`
/// as one. A table nested deeper than `nesting` may hold itself: unknown.
fn printed(lua: &State, v: &LV, room: &mut usize, nesting: u32, out: &mut Vec<LV>) -> R<()> {
    let size = if let LV::String(s) = v { s.as_bytes().len() } else { 1 };
    *room = room.saturating_sub(size.saturating_mul(size_of::<Token>()));
    if *room == 0 || nesting == 0 {
        return unknown(lua);
    }
    match v {
        LV::Table(table) => {
            for v in list(lua, table)? {
                printed(lua, &v, room, nesting - 1, out)?;
            }
        }
        LV::UserData(_) => {
            known(lua, token_of(v))?;
            out.push(v.clone());
        }
        v if is_unknown(v) => out.push(v.clone()),
        v => out.push(LV::String(lua.create_string(text(lua, v)?)?)),
    }
    Ok(())
}

/// Puts `v` into the input, each run of its strings as `strings` gives it. An unknown value leaves unknown text there.
fn put(run: &mut Run, lua: &State, v: &LV, strings: impl Fn(Vec<String>, Span) -> Pending) -> R<()> {
    let mut leaves = Vec::new();
    printed(lua, v, &mut run.room, run.m.cfg.limits.nesting, &mut leaves)?;
    let is_text = |v: &LV| matches!(v, LV::String(_));
    for same in leaves.chunk_by(|a, b| is_text(a) && is_text(b)) {
        let pending = match &same[0] {
            v if is_text(v) => strings(same.iter().map(|v| text(lua, v)).collect::<R<_>>()?, run.span),
            v => token_of(v).map_or(Pending::Unknown, |t| Pending::Tokens(vec![t])),
        };
        run.out.push(pending);
    }
    Ok(())
}

/// `tex.print` and `tex.sprint`: a leading number picks the catcode table.
fn print(run: &RefCell<Run>, lua: &State, args: MultiValue, lines: bool) -> R<MultiValue> {
    let mut rest = args.iter().peekable();
    let table = match rest.peek() {
        Some(LV::Integer(n)) if args.len() > 1 => Some(*n),
        Some(LV::Number(n)) if args.len() > 1 => Some(*n as i64),
        _ => None,
    };
    if table.is_some() {
        rest.next();
    }
    let mut run = run.borrow_mut();
    for v in rest {
        put(&mut run, lua, v, |strings, _| Pending::Print(Print { lines, table, strings }))?;
        if lines && matches!(run.out.last(), Some(Pending::Tokens(_))) {
            return unknown(lua);
        }
    }
    ret(lua, ())
}

/// `tex.tprint({n, s…}, …)`: `tex.sprint` for each table.
fn tex_tprint<'r, 'a>(run: &RefCell<Run<'r, 'a>>, lua: &State, args: MultiValue) -> R<MultiValue> {
    for v in args.iter() {
        let LV::Table(t) = v else { return Err(mlua::Error::runtime("table expected")) };
        print(run, lua, list(lua, t)?.into_iter().collect(), false)?;
    }
    ret(lua, ())
}

/// `tex.write`: other characters and spaces, tokens as they are.
fn tex_write<'r, 'a>(run: &RefCell<Run<'r, 'a>>, lua: &State, args: MultiValue) -> R<MultiValue> {
    let chars = |strings: Vec<String>, span| Pending::Tokens(super::string_tokens(&strings.concat(), span));
    args.iter().try_for_each(|v| put(&mut run.borrow_mut(), lua, v, chars))?;
    ret(lua, ())
}

/// `tex.cprint(cat, …)`: every character in category `cat`.
fn tex_cprint<'r, 'a>(run: &RefCell<Run<'r, 'a>>, lua: &State, args: MultiValue) -> R<MultiValue> {
    let cat = match arg(&args, 0) {
        cat if is_unknown(&cat) => None,
        cat => Some(read_catcode(lua, int(lua, &cat)?)?),
    };
    let chars = |strings: Vec<String>, span| match cat {
        Some(cat) => {
            let text = strings.concat();
            Pending::Tokens(text.chars().map(|c| Token::new(Tok::Chr(c, cat), span)).collect())
        }
        None => Pending::Unknown,
    };
    args.iter().skip(1).try_for_each(|v| put(&mut run.borrow_mut(), lua, v, chars))?;
    ret(lua, ())
}

/// `tex.inputlineno`, `tex.luatexversion` and the other fields that are
/// not functions.
fn tex_index<'r, 'a>(run: &RefCell<Run<'r, 'a>>, lua: &State, args: MultiValue) -> R<MultiValue> {
    let key = text(lua, &arg(&args, 0))?;
    let mut run = run.borrow_mut();
    match key.as_str() {
        "inputlineno" => ret(lua, known(lua, run.m.input_line())?),
        "luatexversion" => ret(lua, run.m.release(crate::project::config::Engine::LuaTeX).version),
        // An integer parameter by its name (`tex.outputmode`, which iftex's `\ifpdf` reads).
        _ => {
            let sym = run.m.intern_named(&key);
            match run.m.env.meaning(sym) {
                Meaning::Primitive(crate::engine::builtins::Primitive::IntegerParameter) => {
                    let v = run.m.int_parameter(&key);
                    value(lua, v)
                }
                _ => ret(lua, marker(lua)?),
            }
        }
    }
}

/// `tex.hsize = v`: a local assignment to an integer or dimension parameter. `false` for a name that is none.
fn parameter_set<'r, 'a>(run: &RefCell<Run<'r, 'a>>, lua: &State, args: MultiValue) -> R<MultiValue> {
    use crate::engine::builtins::Primitive;
    let LV::String(_) = arg(&args, 0) else { return ret(lua, false) };
    let name = text(lua, &arg(&args, 0))?;
    let mut run = run.borrow_mut();
    let span = run.span;
    let sym = run.m.intern_named(&name);
    let meaning = run.m.env.meaning(sym);
    let value = match (meaning.prim(), arg(&args, 1)) {
        (Some(Primitive::IntegerParameter), LV::Integer(n)) => Value::Int(n),
        (Some(Primitive::DimenParameter), LV::Integer(n)) => Value::Dimen(n),
        (Some(p), _) if p.is_parameter() => return unknown(lua),
        _ if matches!(meaning, Meaning::Unknown) => return unknown(lua),
        _ => return ret(lua, false),
    };
    run.m.assign(sym, value, false, span);
    ret(lua, true)
}

/// The register `tex.count[key]` and relatives name: a number, or the name
/// of a register control sequence of that kind.
fn register(run: &mut Run, lua: &State, kind: RegKind, key: &LV) -> R<crate::engine::tex::Sym> {
    match key {
        LV::String(_) => {
            let name = text(lua, key)?;
            let sym = run.m.intern_named(&name);
            match run.m.env.meaning(sym) {
                Meaning::Register(k, _) if k == kind => Ok(run.m.storage(sym)),
                Meaning::Unknown => unknown(lua),
                _ => Err(mlua::Error::runtime("incorrect register")),
            }
        }
        _ => {
            let n = int(lua, key)?;
            Ok(run.m.register_sym(kind, n))
        }
    }
}

fn kind_of(lua: &State, name: &LV) -> R<RegKind> {
    match text(lua, name)?.as_str() {
        "count" => Ok(RegKind::Count),
        "dimen" => Ok(RegKind::Dimen),
        "toks" => Ok(RegKind::Toks),
        _ => unknown(lua),
    }
}

/// `tex.count[k]`, `tex.getcount(k)`, and the same for `dimen`.
fn register_get<'r, 'a>(run: &RefCell<Run<'r, 'a>>, lua: &State, args: MultiValue) -> R<MultiValue> {
    let kind = kind_of(lua, &arg(&args, 0))?;
    let mut run = run.borrow_mut();
    let sym = register(&mut run, lua, kind, &arg(&args, 1))?;
    let value = run.m.register_contents(sym, kind);
    let n = match kind {
        RegKind::Count => value.as_int(),
        _ => value.as_dimen(),
    };
    self::value(lua, n)
}

/// `tex.count[k] = v`, `tex.setcount(["global",] k, v)`, and `dimen`.
fn register_set<'r, 'a>(run: &RefCell<Run<'r, 'a>>, lua: &State, args: MultiValue) -> R<MultiValue> {
    let kind = kind_of(lua, &arg(&args, 0))?;
    let global = matches!(arg(&args, 1), LV::Boolean(true));
    let mut run = run.borrow_mut();
    let span = run.span;
    // `tex.settoks`: a string's characters as `tex.write` gives them.
    let value = match (kind, arg(&args, 3)) {
        (RegKind::Toks, v @ LV::String(_)) => Value::Toks(super::string_tokens(&text(lua, &v)?, span).into()),
        (RegKind::Count | RegKind::Dimen, v @ (LV::Integer(_) | LV::Number(_))) => match kind {
            RegKind::Count => Value::Int(int(lua, &v)?),
            _ => Value::Dimen(int(lua, &v)?),
        },
        _ => return unknown(lua),
    };
    let sym = register(&mut run, lua, kind, &arg(&args, 2))?;
    run.m.write_shared(sym, &value, global);
    run.m.assign(sym, value, global, span);
    ret(lua, ())
}

fn get_catcode<'r, 'a>(run: &RefCell<Run<'r, 'a>>, lua: &State, args: MultiValue) -> R<MultiValue> {
    if args.len() > 1 {
        return unknown(lua);
    }
    let c = char_of(lua, int(lua, &arg(&args, 0))?)?;
    let Some(cat) = run.borrow().m.catcodes.cat(c) else { return unknown(lua) };
    ret(lua, cat as i64)
}

/// `tex.setcatcode([global,] c, cat)`, in the current table.
fn set_catcode<'r, 'a>(run: &RefCell<Run<'r, 'a>>, lua: &State, args: MultiValue) -> R<MultiValue> {
    let numbers: Vec<LV> = args.iter().filter(|v| !matches!(v, LV::String(_))).cloned().collect();
    let scope: Vec<_> = args.iter().filter_map(|v| v.as_string()).map(|s| s.to_string_lossy()).collect();
    let global = scope.iter().any(|s| s == "global");
    // With a catcode table's number, or another word, it is not followed.
    if numbers.len() != 2 || scope.len() > usize::from(global) {
        return unknown(lua);
    }
    let c = char_of(lua, int(lua, &numbers[0])?)?;
    let Some(cat) = u8::try_from(int(lua, &numbers[1])?).ok().and_then(Catcode::from_u8) else {
        return Err(mlua::Error::runtime("invalid catcode"));
    };
    run.borrow_mut().m.set_catcode(c, cat, global.then_some(true));
    ret(lua, ())
}

/// `([global,] c, …)`: the scope, the character and what follows it, a table's entries spread out.
fn code_args(lua: &State, args: MultiValue) -> R<(bool, char, Vec<i64>)> {
    let mut args: Vec<LV> = args.into_iter().collect();
    let global = matches!(args.first(), Some(LV::String(s)) if s.as_bytes() == b"global");
    args.drain(..usize::from(global));
    if let Some(LV::Table(t)) = args.get(1) {
        let entries = list(lua, t)?;
        args.splice(1.., entries);
    }
    let mut numbers = args.iter().map(|v| int(lua, v));
    let c = char_of(lua, known(lua, numbers.next())??)?;
    Ok((global, c, numbers.collect::<R<_>>()?))
}

/// `tex.setlccode([global,] c, code [, other])`, and `setuccode`: `other` is the second table's code.
fn set_case_code<'r, 'a>(
    run: &RefCell<Run<'r, 'a>>,
    lua: &State,
    args: MultiValue,
    table: CodeTable,
    second: CodeTable,
) -> R<MultiValue> {
    let (global, c, codes) = code_args(lua, args)?;
    if !matches!(codes.len(), 1 | 2) || codes.iter().any(|&n| crate::engine::tex::char_of(n).is_none()) {
        return unknown(lua);
    }
    let mut run = run.borrow_mut();
    let span = run.span;
    for (table, code) in [table, second].into_iter().zip(codes) {
        run.m.write_code(table, c, Value::Int(code), global, span);
    }
    ret(lua, ())
}

/// `tex.setsfcode([global,] c, code)`.
fn set_space_code<'r, 'a>(run: &RefCell<Run<'r, 'a>>, lua: &State, args: MultiValue) -> R<MultiValue> {
    let (global, c, codes) = code_args(lua, args)?;
    let [code @ 0..=0x7fff] = codes[..] else { return unknown(lua) };
    let mut run = run.borrow_mut();
    let span = run.span;
    run.m.write_code(CodeTable::Space, c, Value::Int(code), global, span);
    ret(lua, ())
}

/// `tex.setmathcode([global,] c, class, family, char)` (LuaTeX manual, "Math"), or the three in a table.
fn set_math_code<'r, 'a>(run: &RefCell<Run<'r, 'a>>, lua: &State, args: MultiValue) -> R<MultiValue> {
    let (global, c, codes) = code_args(lua, args)?;
    let [class @ 0..=7, family @ 0..=255, slot] = codes[..] else { return unknown(lua) };
    if crate::engine::tex::char_of(slot).is_none() {
        return unknown(lua);
    }
    let mut run = run.borrow_mut();
    let span = run.span;
    run.m.write_code(CodeTable::Math, c, Value::Int(family << 24 | class << 21 | slot), global, span);
    ret(lua, ())
}

/// `tex.setdelcode([global,] c, smallfam, smallchar, largefam, largechar)`. Only what TeX82's number holds is kept.
fn set_del_code<'r, 'a>(run: &RefCell<Run<'r, 'a>>, lua: &State, args: MultiValue) -> R<MultiValue> {
    let (global, c, codes) = code_args(lua, args)?;
    let [a, b, x, y] = codes[..] else { return unknown(lua) };
    let fits = [a, x].iter().all(|f| (0..16).contains(f)) && [b, y].iter().all(|s| (0..256).contains(s));
    let value = if fits { Value::Int(a << 20 | b << 12 | x << 8 | y) } else { Value::Unknown };
    let mut run = run.borrow_mut();
    let span = run.span;
    run.m.write_code(CodeTable::Delimiter, c, value, global, span);
    ret(lua, ())
}

/// `tex.enableprimitives(prefix, names)` (LuaTeX manual,
/// "tex.enableprimitives"): each primitive under the prefixed name too, where that means nothing yet. A name that
/// starts with the prefix gets no second one (ltexlib.c). A parameter keeps its value, whatever its name meant between.
fn enable_primitives<'r, 'a>(run: &RefCell<Run<'r, 'a>>, lua: &State, args: MultiValue) -> R<MultiValue> {
    let prefix = text(lua, &arg(&args, 0))?;
    let LV::Table(names) = arg(&args, 1) else { return unknown(lua) };
    let names = list(lua, &names)?;
    let mut run = run.borrow_mut();
    let known = crate::engine::builtins::primitive_names(run.m.out.plugins.engine);
    for name in names {
        let name = text(lua, &name)?;
        let Some(&p) = known.get(&name).filter(|_| prefix.is_empty() || !name.starts_with(&prefix)) else { continue };
        let target = run.m.intern_named(&format!("{prefix}{name}"));
        match run.m.env.meaning(target) {
            Meaning::Undefined => {}
            Meaning::Unknown => return unknown(lua),
            _ => continue,
        }
        let value = run.m.env.slot(target).map_or(Value::Unknown, |b| b.value.clone());
        let enabled =
            crate::engine::env::Binding { value, ..crate::engine::env::Binding::builtin(Meaning::Primitive(p)) };
        run.m.env.set(target, enabled, true);
        if !prefix.is_empty() {
            let original = run.m.intern_named(&name);
            run.m.env.aliases.insert(target, original);
        }
    }
    ret(lua, ())
}

/// `tex.extraprimitives(sets…)` (LuaTeX manual, "tex.extraprimitives"): the primitives of the named sets, what the engine
/// adds to TeX (`etex` and `luatex`) when none is named. `omega` and `aleph` are empty.
fn extra_primitives<'r, 'a>(run: &RefCell<Run<'r, 'a>>, lua: &State, args: MultiValue) -> R<MultiValue> {
    let sets = args.iter().map(|a| text(lua, a)).collect::<R<Vec<_>>>()?;
    let engine = run.borrow().m.out.plugins.engine;
    let mut names: Vec<&str> = crate::engine::builtins::primitive_names(engine).keys().map(String::as_str).collect();
    names.retain(|n| match crate::engine::builtins::luatex_set(n) {
        "etex" | "luatex" if sets.is_empty() => true,
        set => sets.iter().any(|s| s == set),
    });
    names.sort_unstable();
    ret(lua, lua.create_sequence_from(names)?)
}

/// `status.ini_version`: true in an `-ini` run, which is what reading the
/// kernel (or no format) is.
fn ini_version<'r, 'a>(run: &RefCell<Run<'r, 'a>>, lua: &State, _: MultiValue) -> R<MultiValue> {
    let run = run.borrow();
    ret(lua, run.m.out.format.is_none() || run.m.in_format())
}

/// `status.shell_escape`: what `\shellescape` gives (LuaTeX manual, "status").
fn shell_escape<'r, 'a>(run: &RefCell<Run<'r, 'a>>, lua: &State, _: MultiValue) -> R<MultiValue> {
    ret(lua, run.borrow().m.shell_escape().level())
}

/// `status.filename`: the file TeX reads, named as kpathsea found it: a name relative to
/// the working directory starts with `./` (LuaTeX manual, "status").
fn filename<'r, 'a>(run: &RefCell<Run<'r, 'a>>, lua: &State, _: MultiValue) -> R<MultiValue> {
    let run = run.borrow();
    let Some(file) = run.m.input_file() else { return ret(lua, marker(lua)?) };
    let name = run.m.out.file_name(file);
    let relative = !(name.starts_with('/') || name.starts_with("./") || name.starts_with("../"));
    ret(lua, if relative { format!("./{name}") } else { name.to_string() })
}

/// The job's name as LuaTeX hands it to `process_jobname`, and as `\jobname` prints it.
fn job_name<'r, 'a>(run: &RefCell<Run<'r, 'a>>, lua: &State, _: MultiValue) -> R<MultiValue> {
    let run = run.borrow();
    ret(lua, (crate::engine::source::recode(&run.m.job_name()).into_owned(), run.m.job_name_text()))
}

/// `arg[i]`, the command line (LuaTeX manual, "Command line options"): the output directory the build is known to have,
/// then the document, as `\jobname` and the files read take the run to be. The program's own name, `arg[0]`, is not known.
fn argument<'r, 'a>(run: &RefCell<Run<'r, 'a>>, lua: &State, args: MultiValue) -> R<MultiValue> {
    let index = match arg(&args, 0) {
        LV::Integer(n) => n,
        LV::String(_) | LV::Boolean(_) => return ret(lua, LV::Nil),
        _ => return unknown(lua),
    };
    let mut run = run.borrow_mut();
    run.m.spoil_recording("its Lua reads the command line");
    let output = run.m.resolver_mut().output().map(|dir| format!("-output-directory={}", dir.display()));
    let name = run.m.out.file_name(run.m.out.main_file);
    let document = (name != crate::analysis::machine::NO_FILE).then(|| name.to_string());
    let line: Vec<String> = output.into_iter().chain(document).collect();
    match usize::try_from(index) {
        Ok(0) => ret(lua, marker(lua)?),
        Ok(n) => ret(lua, line.get(n - 1).cloned()),
        Err(_) => ret(lua, LV::Nil),
    }
}

/// `status.safer_option`: 0, as without `--safer`, the command line of TeX Live's
/// `lualatex`, latexmk's and satex's own builds.
fn safer_option<'r, 'a>(_: &RefCell<Run<'r, 'a>>, lua: &State, _: MultiValue) -> R<MultiValue> {
    ret(lua, 0)
}

/// `status.kpse_used`: 1 in a run of TeX, whose file searches are kpathsea's (`luatex`, TeX Live 2026).
fn kpse_used<'r, 'a>(_: &RefCell<Run<'r, 'a>>, lua: &State, _: MultiValue) -> R<MultiValue> {
    ret(lua, 1)
}

/// `status.luatex_engine`: LuaTeX's builds name themselves (luatex's `luainit.c`).
fn luatex_engine<'r, 'a>(run: &RefCell<Run<'r, 'a>>, lua: &State, _: MultiValue) -> R<MultiValue> {
    let engine = run.borrow().m.out.plugins.build_of_engine();
    ret(lua, known(lua, engine.map(crate::project::config::Engine::as_str))?)
}

/// `status.banner`, `status.luatex_version`, `status.luatex_revision`: as `\luatexbanner` and its kin have them.
fn release<'r, 'a>(run: &RefCell<Run<'r, 'a>>, lua: &State, _: MultiValue) -> R<MultiValue> {
    let release = run.borrow_mut().m.release(crate::project::config::Engine::LuaTeX);
    ret(lua, (known(lua, release.banner.clone())?, release.version, release.revision.clone()))
}

/// `os.date("%z")`: the local offset from UTC; any other date is unknown.
fn os_date<'r, 'a>(run: &RefCell<Run<'r, 'a>>, lua: &State, args: MultiValue) -> R<MultiValue> {
    if args.len() != 1 || text(lua, &arg(&args, 0))? != "%z" {
        return unknown(lua);
    }
    run.borrow_mut().m.spoil_recording("its Lua reads the time zone");
    let Some(offset) = crate::project::overlay::zone() else { return unknown(lua) };
    let (h, m, _) = offset.as_hms();
    let sign = if offset.is_negative() { '-' } else { '+' };
    ret(lua, format!("{sign}{:02}{:02}", h.unsigned_abs(), m.unsigned_abs()))
}

/// `pdf.getcreationdate()`: the text of `\\pdfcreationdate` (LuaTeX manual, "The pdf library").
fn creation_date<'r, 'a>(run: &RefCell<Run<'r, 'a>>, lua: &State, _: MultiValue) -> R<MultiValue> {
    let mut run = run.borrow_mut();
    let span = run.span;
    let date = run.m.creation_date(span);
    run.m.ambient_pin(std::slice::from_ref(&date));
    text_value(run.m, lua, &date)
}

/// `math.random` draws a number: the C library's generator is no state a cache knows.
fn random<'r, 'a>(run: &RefCell<Run<'r, 'a>>, lua: &State, _: MultiValue) -> R<MultiValue> {
    run.borrow_mut().m.spoil_recording("its Lua draws random numbers");
    ret(lua, ())
}

fn getenv<'r, 'a>(run: &RefCell<Run<'r, 'a>>, lua: &State, args: MultiValue) -> R<MultiValue> {
    let name = text(lua, &arg(&args, 0))?;
    if !run.borrow().m.cfg.lua.shows(&name) {
        return ret(lua, marker(lua)?);
    }
    run.borrow_mut().m.spoil_recording("its Lua reads the environment");
    ret(lua, crate::project::overlay::variable(&name))
}

// ---- files -------------------------------------------------------------

/// Where Lua's running call comes from: the innermost line of a file of the project, else the chunk's `\directlua`.
fn called_at(run: &Run, lua: &State) -> Span {
    let place = |level| {
        lua.inspect_stack(level, |d| {
            let path = d.source().source.and_then(|s| s.strip_prefix('@').map(str::to_string));
            path.zip(d.current_line())
        })
    };
    let own = |(path, line): (String, usize)| {
        let file = run.m.out.files.iter().position(|f| f.path == path)? as crate::engine::tex::FileId;
        run.m.out.project_file(file).then(|| Span::new(file, line as u32, 1))
    };
    (0..).map_while(place).flatten().find_map(own).unwrap_or(run.span)
}

/// A word of a command, or a file name, the run does not know.
const UNNAMED: char = '…';

/// The kinds of a `satex.note`: a function handed to a callback, which satex does not run, and a call of LuaTeX's
/// `socket` library.
pub const UNREAD: [&str; 2] = ["callback", "socket"];

/// Records what a call of `satex.program`, `satex.note` or `satex.file` asks for: the function's Lua name, then the command or file.
fn deed(run: &mut Run, lua: &State, op: &str, args: &MultiValue) -> Option<(String, String, Span)> {
    let kind = match op {
        "satex.program" => OccKind::ShellEscape,
        "satex.file" | "satex.note" => OccKind::Lua,
        _ => return None,
    };
    let word = |v: &LV| match v {
        LV::String(s) => s.to_string_lossy(),
        LV::Integer(n) => n.to_string(),
        _ => UNNAMED.to_string(),
    };
    let how = word(&arg(args, 0));
    // `os.spawn` and `os.exec` take the words of the command apart
    let what = match arg(args, 1) {
        LV::Table(t) => list(lua, &t)
            .map_or_else(|_| UNNAMED.to_string(), |words| words.iter().map(&word).collect::<Vec<_>>().join(" ")),
        v => word(&v),
    };
    let span = called_at(run, lua);
    // One outcome of a test of an unknown value: only some runs get here.
    let certain = run.at.is_none() && run.m.exact();
    let context = crate::analysis::observe::OccContext { certain, ..run.m.occurrence_context() };
    run.m.occurrence_in(kind, what.clone(), Some(how.clone()), span, &context);
    Some((how, what, span))
}

/// `satex.program(function, command)`: Lua runs a program, or loads native code.
fn program<'r, 'a>(run: &RefCell<Run<'r, 'a>>, lua: &State, args: MultiValue) -> R<MultiValue> {
    let mut run = run.borrow_mut();
    if let Some((_, command, _)) = deed(&mut run, lua, "satex.program", &args) {
        run.m.run_shell(&command);
    }
    ret(lua, ())
}

/// `satex.note(what, name)`: Lua does something satex cannot follow ([`UNREAD`]).
fn note<'r, 'a>(run: &RefCell<Run<'r, 'a>>, lua: &State, args: MultiValue) -> R<MultiValue> {
    deed(&mut run.borrow_mut(), lua, "satex.note", &args);
    ret(lua, ())
}

/// `satex.typesets(function)`: LuaTeX calls the function on the lists it makes, any number of times from here on. What it
/// may do to TeX's state is done once, over-approximated; what it does to the lists is a finding (`unread-lua`).
fn typesets<'r, 'a>(run: &RefCell<Run<'r, 'a>>, lua: &State, args: MultiValue) -> R<MultiValue> {
    let LV::Function(f) = arg(&args, 0) else { return ret(lua, ()) };
    let Some(origin) = origin_of(lua, f) else { return ret(lua, ()) };
    let mut run = run.borrow_mut();
    let (span, by) = (run.span, run.m.intern("callback.register"));
    super::may_have_run(run.m, by, &Code::Function(&origin), span);
    ret(lua, ())
}

/// `lfs.chdir`: files are looked up elsewhere from here on.
fn chdir<'r, 'a>(run: &RefCell<Run<'r, 'a>>, lua: &State, _: MultiValue) -> R<MultiValue> {
    let mut run = run.borrow_mut();
    let (span, by) = (run.span, run.m.intern("lfs.chdir"));
    run.m.change_directory(by, span);
    ret(lua, ())
}

/// `font.id(name)`: the number of the font control sequence `name` selects, as `\fontid` counts, -1 for any other name.
fn font_id<'r, 'a>(run: &RefCell<Run<'r, 'a>>, lua: &State, args: MultiValue) -> R<MultiValue> {
    let name = text(lua, &arg(&args, 0))?;
    let mut run = run.borrow_mut();
    let sym = run.m.intern_named(&name);
    let meaning = run.m.env.meaning(sym);
    let id = match meaning {
        _ if matches!(meaning, Meaning::Unknown) || run.m.font_may_be_null(&meaning) => None,
        Meaning::Primitive(crate::engine::builtins::Primitive::FontIdent(font)) => {
            run.m.font_order(font).map(i64::from)
        }
        _ => Some(-1),
    };
    ret(lua, known(lua, id)?)
}

/// `satex.font_provides(id, script [, language [, feature]])`: what luaotfload answers of the font's file.
fn font_provides<'r, 'a>(run: &RefCell<Run<'r, 'a>>, lua: &State, args: MultiValue) -> R<MultiValue> {
    let id = int(lua, &arg(&args, 0))?;
    let asked: Vec<String> = args.iter().skip(1).map(|v| text(lua, v)).collect::<R<_>>()?;
    let answer = run.borrow_mut().m.font_provides(id, &asked);
    ret(lua, known(lua, answer)?)
}

/// `satex.file(function, name)`: Lua writes, moves or removes a file, which holds unknown text from here on. Whether a
/// file opened so is surely there to write: not one TeX Live may refuse (`openout_any`), nor in a missing folder.
fn file<'r, 'a>(run: &RefCell<Run<'r, 'a>>, lua: &State, args: MultiValue) -> R<MultiValue> {
    let mut run = run.borrow_mut();
    let Some((_, name, _)) = deed(&mut run, lua, "satex.file", &args) else { return unknown(lua) };
    if name.contains(UNNAMED) {
        return unknown(lua);
    }
    run.m.lua_wrote(&name);
    let path = std::path::Path::new(&name);
    let hidden = path.file_name().is_none_or(|f| f.to_string_lossy().starts_with('.'));
    let up = path.is_absolute() || path.components().any(|c| c == std::path::Component::ParentDir);
    #[allow(clippy::disallowed_methods)] // a folder is no read of a file
    let there = crate::project::paths::dir_of(&run.m.base().join(path)).is_dir();
    ret(lua, !hidden && !up && there)
}

/// What the `\latelua` chunk `code` of the document would hand to programs or do to files, run for those facts alone in a
/// state of its own: it runs at shipout, on whatever the state is then.
pub(super) fn late(m: &mut Machine, code: &str, span: Span) {
    if !m.cfg.lua.run {
        return;
    }
    let memory = (m.cfg.limits.memory.as_u64() / 4).min(m.cfg.lua.memory.as_u64());
    let Ok(lua) = new_state(memory, m.cfg.lua.steps, m.out.plugins.runs_luajit()) else { return };
    let run = RefCell::new(Run::new(m, span));
    let _ = lua.scope(|scope| {
        let d = scope.create_function(|lua, mut args: MultiValue| {
            let k = args.pop_front().and_then(|k| k.as_i64()).and_then(|k| usize::try_from(k).ok());
            let name = k.and_then(|k| OPS.get(k)).map_or("", |(name, _)| name);
            deed(&mut run.borrow_mut(), lua, name, &args).map_or_else(|| unknown(lua), |_| ret(lua, false))
        })?;
        if let Some(shared) = lua.app_data_ref::<Shared>() {
            shared.dispatch.borrow_mut().push(d);
        }
        let result = lua.load(code).set_mode(ChunkMode::Text).exec();
        if let Some(shared) = lua.app_data_ref::<Shared>() {
            shared.dispatch.borrow_mut().pop();
        }
        result
    });
}

/// The luaotfload a job of this installation loads.
fn installed_loader(m: &mut Machine) -> std::sync::Arc<super::loader::Loader> {
    let base = m.base().to_path_buf();
    let path = m.resolver_mut().resolve("luaotfload", LoadKind::Lua, &base);
    let cache = crate::caches::format::enabled_cache_dir(&m.cfg);
    path.as_deref()
        .and_then(std::path::Path::parent)
        .map(|dir| super::loader::Loader::installed(dir, cache.as_deref()))
        .unwrap_or_default()
}

/// `satex.loader_field(table, name)`: `nil`, `true`, `false` or the type of a field luaotfload sets, "maybe" where it may.
fn loader_field<'r, 'a>(run: &RefCell<Run<'r, 'a>>, lua: &State, args: MultiValue) -> R<MultiValue> {
    use super::loader::Field;
    let (table, name) = (text(lua, &arg(&args, 0))?, text(lua, &arg(&args, 1))?);
    match installed_loader(run.borrow_mut().m).field(&table, &name) {
        Field::Absent => ret(lua, ()),
        Field::Maybe => ret(lua, "maybe"),
        Field::Set(kind) => match kind.as_str() {
            "true" | "false" => ret(lua, kind == "true"),
            kind => ret(lua, kind),
        },
    }
}

/// `satex.loader_callbacks()`: the callbacks luaotfload creates, each name by its type.
fn loader_callbacks<'r, 'a>(run: &RefCell<Run<'r, 'a>>, lua: &State, _: MultiValue) -> R<MultiValue> {
    let table = lua.create_table()?;
    for (name, kind) in &installed_loader(run.borrow_mut().m).callbacks {
        table.set(name.as_str(), kind.as_str())?;
    }
    ret(lua, table)
}

/// `kpse.find_file(name, format)`: the path satex's resolver finds, as the run names it. The
/// run's directory is the document's: a file there is named from there, as every path the
/// code then hands back is read ([`attributes`]).
fn find_file<'r, 'a>(run: &RefCell<Run<'r, 'a>>, lua: &State, args: MultiValue) -> R<MultiValue> {
    let name = text(lua, &arg(&args, 0))?;
    let kind = match arg(&args, 1) {
        LV::String(s) if s.to_str().is_ok_and(|s| s == "lua") => LoadKind::Lua,
        _ => LoadKind::Input,
    };
    let mut run = run.borrow_mut();
    if let Some((whole, _)) = run.m.written_entry(&name) {
        return ret(lua, crate::engine::source::as_written(&whole).into_owned());
    }
    let base = run.m.base().to_path_buf();
    // An input is the file TeX finds by that name, a build file too; one the run may have written is not known.
    let path = match kind {
        LoadKind::Lua => {
            let found = run.m.resolver_mut().resolve(&name, kind, &base);
            if found.as_ref().is_some_and(|path| run.m.elsewhere(path)) {
                return unknown(lua);
            }
            found
        }
        _ => known(lua, run.m.find_input(&name))?,
    };
    ret(lua, path.map(|p| p.strip_prefix(&base).unwrap_or(&p).display().to_string()))
}

/// `lfs.attributes(path [, name])`: size, modification time and mode. The time of a file on disk is read and kept with the
/// caches ([`Machine::file_time`]).
fn attributes<'r, 'a>(run: &RefCell<Run<'r, 'a>>, lua: &State, args: MultiValue) -> R<MultiValue> {
    let name = text(lua, &arg(&args, 0))?;
    let written = run.borrow().m.written_entry(&name);
    let (size, mode, time) = match written {
        // a file this run wrote, as `whole` names it: satex writes none to the disk
        Some((whole, text)) if whole == name.strip_prefix("./").unwrap_or(&name) => {
            (text.and_then(|t| i64::try_from(crate::engine::source::as_written(&t).len()).ok()), "file", None)
        }
        // one the run may have written, or not
        None if run.borrow().m.written_text(&name).is_some() => return unknown(lua),
        _ => {
            let path = run.borrow().m.base().join(&name);
            // The file as the run reads it: a build file, or one under edit, is the overlay's, at no time known.
            let held = crate::project::overlay::len(&path);
            let meta = (!crate::project::overlay::holds(&path)).then(|| std::fs::metadata(&path).ok()).flatten();
            if held.is_none() && meta.is_none() {
                // The lookup keys a recorded load on the file staying away.
                let mut run = run.borrow_mut();
                let base = run.m.base().to_path_buf();
                if run.m.resolver_mut().resolve(&name, LoadKind::Input, &base).is_some() {
                    run.m.spoil_recording("its Lua finds no file where another folder has one");
                }
                return ret(lua, LV::Nil);
            }
            run.borrow_mut().m.note_opened(&path.display().to_string());
            let size = held.or(meta.as_ref().map(std::fs::Metadata::len)).and_then(|n| i64::try_from(n).ok());
            let time = run.borrow_mut().m.file_time(&path).map(time::OffsetDateTime::unix_timestamp);
            (size, if held.is_some() { "file" } else { "directory" }, time)
        }
    };
    match arg(&args, 1) {
        LV::Nil => {
            let t = lua.create_table()?;
            t.set("size", size.map_or_else(|| marker(lua), |n| Ok(LV::Integer(n)))?)?;
            t.set("modification", time.map_or_else(|| marker(lua), |n| Ok(LV::Integer(n)))?)?;
            t.set("mode", mode)?;
            ret(lua, t)
        }
        v => match text(lua, &v)?.as_str() {
            "size" => value(lua, size),
            "modification" => value(lua, time),
            "mode" => ret(lua, mode),
            _ => unknown(lua),
        },
    }
}

/// `md5.sum(text)`: the digest's 16 bytes (LuaTeX manual, "Lua modules"), what pdftexcmds makes `\pdfmdfivesum` of.
fn md5_sum<'r, 'a>(_: &RefCell<Run<'r, 'a>>, lua: &State, args: MultiValue) -> R<MultiValue> {
    let LV::String(text) = arg(&args, 0) else { return unknown(lua) };
    ret(lua, lua.create_string(<md5::Md5 as md5::Digest>::digest(text.as_bytes()))?)
}

/// The bytes of a file the resolver finds, for the read-only `io.open`:
/// a relative name as the resolver finds it, an absolute path when the
/// resolver finds its file name there.
fn read_file<'r, 'a>(run: &RefCell<Run<'r, 'a>>, lua: &State, args: MultiValue) -> R<MultiValue> {
    let name = text(lua, &arg(&args, 0))?;
    let mut run = run.borrow_mut();
    // a file this run wrote stands before the disk's of that name
    match run.m.written_named(&name) {
        Some(Some(text)) => {
            return ret(lua, lua.create_string(crate::engine::source::as_written(&text).as_bytes())?);
        }
        Some(None) => return unknown(lua),
        None => {}
    }
    let base = run.m.base().to_path_buf();
    let given = std::path::Path::new(&name);
    let path = match given.file_name().and_then(|f| f.to_str()) {
        Some(file) if given.is_absolute() => run
            .m
            .resolver_mut()
            .resolve(file, LoadKind::Input, &base)
            .filter(|found| found.canonicalize().ok() == given.canonicalize().ok()),
        _ => known(lua, run.m.find_input(&name))?,
    };
    let Some(path) = path else {
        // One the resolver does not name is there all the same: noted as read, what it holds not looked at.
        if given.is_absolute() && crate::project::overlay::is_file(given) {
            run.m.note_found(given);
            return unknown(lua);
        }
        return ret(lua, (LV::Nil, format!("{name}: No such file or directory")));
    };
    match crate::project::overlay::len(&path) {
        Some(len) if len <= run.m.cfg.lua.memory.as_u64() / 4 => {}
        _ => return unknown(lua),
    }
    match run.m.read_for_bytes(&path) {
        Ok(bytes) => ret(lua, lua.create_string(bytes)?),
        Err(_) => unknown(lua),
    }
}

/// A module file satex finds, recorded as a load, compiled.
fn compile(
    run: &RefCell<Run>,
    lua: &State,
    module: Module,
) -> R<Option<(mlua::Function, String, crate::engine::tex::FileId)>> {
    let mut run = run.borrow_mut();
    let span = match run.files.last() {
        Some(&file) => Span::new(file, 1, 1),
        None => run.span,
    };
    let Some((path, file)) = super::load(run.m, &module, span) else { return Ok(None) };
    let name = path.display().to_string();
    Ok(Some((loaded(lua, &name)?, name, file)))
}

fn loaded(lua: &State, name: &str) -> R<mlua::Function> {
    let Ok(source) = crate::project::overlay::read_to_string(name.as_ref()) else { return unknown(lua) };
    // Lua manual § 7: a file's first line is skipped where it starts with `#`, the lines keep their numbers.
    let source = match source.find('\n') {
        Some(end) if source.starts_with('#') => &source[end..],
        None if source.starts_with('#') => "",
        _ => &source,
    };
    lua.load(source).set_name(format!("@{name}")).set_mode(ChunkMode::Text).into_function()
}

/// The searcher `require` asks after `package.preload`. A module neither the run nor the installation has is
/// missing, as LuaTeX says it, unless the run may have written it or a program it may run may bring it.
fn searcher<'r, 'a>(run: &RefCell<Run<'r, 'a>>, lua: &State, args: MultiValue) -> R<MultiValue> {
    let name = text(lua, &arg(&args, 0))?;
    if let Some((f, path, file)) = compile(run, lua, Module { name: name.clone(), file: false })? {
        return ret(lua, (f, path, file));
    }
    let run = run.borrow();
    let files = [format!("{name}.lua"), format!("{}.lua", name.replace('.', "/"))];
    if run.m.shell_escape() == ShellEscape::Full || files.iter().any(|f| run.m.written_text(f).is_some()) {
        return unknown(lua);
    }
    ret(lua, format!("\n\t[kpse lua searcher] file not found: '{name}'"))
}

/// `loadfile(name)`, which `dofile` runs.
fn loadfile<'r, 'a>(run: &RefCell<Run<'r, 'a>>, lua: &State, args: MultiValue) -> R<MultiValue> {
    let name = text(lua, &arg(&args, 0))?;
    match compile(run, lua, Module { name, file: true })? {
        Some(found) => ret(lua, found),
        None => unknown(lua),
    }
}

fn enter_file<'r, 'a>(run: &RefCell<Run<'r, 'a>>, lua: &State, args: MultiValue) -> R<MultiValue> {
    let file = int(lua, &arg(&args, 0))?;
    let mut run = run.borrow_mut();
    if run.files.len() >= run.m.cfg.lua.modules {
        return unknown(lua);
    }
    run.files.push(file as crate::engine::tex::FileId);
    ret(lua, ())
}

fn leave_file<'r, 'a>(run: &RefCell<Run<'r, 'a>>, lua: &State, args: MultiValue) -> R<MultiValue> {
    let mut run = run.borrow_mut();
    let file = run.files.pop();
    if let (Some(file), LV::Boolean(false)) = (file, arg(&args, 0)) {
        run.stopped.push(file);
    }
    ret(lua, ())
}

/// Lua's side of the set-up: the LuaTeX globals, `require` over satex's
/// searcher, `pcall` that does not catch an unknown, `load` of text only.
const PRELUDE: &str = include_str!("prelude.lua");
