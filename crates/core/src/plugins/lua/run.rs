//! LuaTeX's Lua (LuaTeX manual, "Lua general"): one Lua 5.3 state per run really runs `\directlua` chunks, modules and
//! `token.set_lua` functions, with the engine's libraries in Rust over the machine.
//! Reading what satex cannot answer fails the run, `pcall` included, so no unknown value reaches a test. Each run is
//! limited in steps, seconds and memory ([`limit`]).

use super::reach::{Place, Reached, Root, Source, Sources, Write};
use super::{Module, Print};
use crate::analysis::machine::{LateLua, LuaKey, Machine, Unk, Whatsit};
use crate::engine::builtins::{CodeTable, LoadKind, OccKind, Primitive};
use crate::engine::tex::{Catcode, LineState, Meaning, RegKind, Span, Tok, Token};
use crate::engine::value::{Value, parse_dimen};
use crate::project::config::ShellEscape;
use crate::util::digest::Digest;
use crate::util::kpathsea::{CMAP, Format, HEADER};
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
    safe fn satex_unknown_address() -> *mut std::ffi::c_void;
    safe fn satex_is_stale() -> std::ffi::c_int;
}

/// Arithmetic, concatenation, length and indexing give it again. The patched VM fails the run when it is tested,
/// compared, used as a key or converted.
fn marker(_: &State) -> R<LV> {
    Ok(unknown_of(Lacks::Any))
}

/// What is known of an unknown value: its offset from the VM's tag.
#[derive(Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub(super) enum Lacks {
    Any,
    Whole,
    Natural,
    Text,
    /// The digits of such a number, as `tostring` gives them.
    WholeText,
    NaturalText,
    /// A string that starts with `luaotfload`.
    LoaderText,
    /// A path, or a list of them as in `PATH`: not empty.
    PathText,
}

const LACKS: [Lacks; 8] = [
    Lacks::Any,
    Lacks::Whole,
    Lacks::Natural,
    Lacks::Text,
    Lacks::WholeText,
    Lacks::NaturalText,
    Lacks::LoaderText,
    Lacks::PathText,
];

impl Lacks {
    /// Whether it prints as a number, and if so whether one not negative.
    fn digits(self) -> Option<bool> {
        match self {
            Lacks::Whole | Lacks::WholeText => Some(false),
            Lacks::Natural | Lacks::NaturalText => Some(true),
            Lacks::Any | Lacks::Text | Lacks::LoaderText | Lacks::PathText => None,
        }
    }
}

fn unknown_of(kind: Lacks) -> LV {
    LV::LightUserData(mlua::LightUserData(satex_unknown_address().cast::<u8>().wrapping_add(kind as usize).cast()))
}

fn lacks(v: &LV) -> Option<Lacks> {
    let LV::LightUserData(p) = v else { return None };
    LACKS.into_iter().find(|&kind| matches!(unknown_of(kind), LV::LightUserData(of) if std::ptr::eq(of.0, p.0)))
}

/// A number the machine holds, with its sign where it is not known.
fn number(lua: &State, n: Option<i64>, num: Option<crate::engine::value::Num>) -> R<MultiValue> {
    match n {
        Some(n) => ret(lua, n),
        None => ret(lua, unknown_of(if num.is_some_and(|num| num.lo >= 0) { Lacks::Natural } else { Lacks::Whole })),
    }
}

impl IntoLua for &LuaKey {
    fn into_lua(self, lua: &State) -> R<LV> {
        match self {
            LuaKey::Name(name) => name.as_str().into_lua(lua),
            LuaKey::Number(n) => Ok(LV::Integer(*n)),
        }
    }
}

fn is_unknown(v: &LV) -> bool {
    lacks(v).is_some()
}

// SAFETY: `lua_CFunction`s of the vendored Lua and LPeg, with their C signature
unsafe extern "C-unwind" {
    fn luaopen_lpeg(state: *mut mlua::ffi::lua_State) -> std::ffi::c_int;
    /// `true` starts a run's epoch of writes to older state, `false` ends it (vendor/lua/SATEX.patch).
    fn satex_track(state: *mut mlua::ffi::lua_State) -> std::ffi::c_int;
    /// Sets the outcomes of the next run's first `n` tests of unknown values, and returns whether the last run stopped
    /// past its own.
    fn satex_choices(state: *mut mlua::ffi::lua_State) -> std::ffi::c_int;
    fn satex_mark(state: *mut mlua::ffi::lua_State) -> std::ffi::c_int;
    fn satex_fields(state: *mut mlua::ffi::lua_State) -> std::ffi::c_int;
    fn satex_upvalues(state: *mut mlua::ffi::lua_State) -> std::ffi::c_int;
    fn satex_closures(state: *mut mlua::ffi::lua_State) -> std::ffi::c_int;
    fn satex_userdata(state: *mut mlua::ffi::lua_State) -> std::ffi::c_int;
    fn satex_pure(state: *mut mlua::ffi::lua_State) -> std::ffi::c_int;
    fn satex_held(state: *mut mlua::ffi::lua_State) -> std::ffi::c_int;
    fn satex_whole(state: *mut mlua::ffi::lua_State) -> std::ffi::c_int;
    fn satex_step(state: *mut mlua::ffi::lua_State) -> std::ffi::c_int;
    fn satex_stampfield(state: *mut mlua::ffi::lua_State) -> std::ffi::c_int;
    fn satex_nth(state: *mut mlua::ffi::lua_State) -> std::ffi::c_int;
}

const FIXED: i64 = 4;

const ENGINE: i64 = 8;

const FUNCTIONS: &str = "satex.functions";

const TRACK: &str = "satex.track";

const CHOICES: &str = "satex.choices";

const STEP: &str = "satex.step";

const STAMP: &str = "satex.stamp";

const FIELDS_OF: &str = "satex.fields";

const UPVALUES: &str = "satex.upvalues";
const CLOSURES: &str = "satex.closures";

const WHOLE: &str = "satex.whole";

const NTH: &str = "satex.nth";

const DUMP: &str = "satex.dump";

const UNDUMP: &str = "satex.undump";

const MAX_CHOICES: u32 = 16;

/// A run is repeated once per outcome of a test of an unknown value, so after the test it may only call what leaves the
/// machine alone (`token.put_next` is held back).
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

/// Calls that only answer: about something unknown, the answer is unknown.
const ANSWERS: &[&str] = &[
    "font.id",
    "satex.current_font",
    "satex.font_provides",
    "satex.font_has_glyph",
    "satex.font_slot_of_name",
    "satex.register_get",
    "tex.sp",
    "md5.sum",
];

const ANONYMOUS: char = '\u{4}';

#[derive(Default)]
struct Shared {
    failed: Cell<bool>,
    /// The VM's write count at the failure. Lua cannot catch an unknown, so later writes are mlua's error handling, not
    /// the run's.
    failed_writes: Cell<Option<i64>>,
    /// What unfinished runs may have written: a global missing since is unknown, not nil. `all` covers every global.
    tainted: RefCell<std::collections::BTreeSet<Write>>,
    all: Cell<bool>,
    last: Cell<i64>,
    /// A path only adds a run if it has all earlier ones, so each path has a prefix of this list.
    chain: RefCell<Vec<i64>>,
    least: Cell<usize>,
    step: Cell<(usize, Option<usize>)>,
    stamped: RefCell<(usize, Taint)>,
    /// Not kept in the registry, where a write would count as the run's.
    dispatch: RefCell<Vec<mlua::Function>>,
    chunks: RefCell<Vec<Rc<str>>>,
    sources: RefCell<crate::fixed::HashMap<String, Rc<Source>>>,
    reached: RefCell<crate::fixed::HashMap<u64, Rc<Reached>>>,
    record: Rc<Record>,
    ran: Cell<u64>,
    settled: RefCell<(i64, Taint)>,
    /// A file's text and its functions' texts by number.
    #[allow(clippy::type_complexity)]
    functions: RefCell<crate::fixed::HashMap<String, (String, crate::fixed::HashMap<usize, Option<String>>)>>,
    /// The names of all tokens Lua was given, which it may still hold.
    given: RefCell<crate::fixed::HashSet<crate::engine::tex::Sym>>,
}

/// What a run's Lua state is made of, kept with its [`Analysis`](crate::analysis::machine::Analysis), so that a sandbox
/// can make the state again.
#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct Record {
    pub dumped: Rc<Vec<(i64, Vec<u8>)>>,
    /// Running them again on a fresh state gives this state.
    #[serde(with = "shared_runs")]
    runs: RefCell<Vec<Rc<LuaRun>>>,
    /// Inside an outermost run, whose own writes no entry of `runs` tells yet.
    #[serde(skip)]
    open: Cell<bool>,
    /// The states sandboxes made, by the runs each stands after. `None`: the runs did not go the same way again.
    #[serde(skip)]
    made: RefCell<Vec<(usize, Option<State>)>>,
}

mod shared_runs {
    use super::{LuaRun, Rc, RefCell};
    use crate::fixed::shared::all;

    pub fn serialize<S: serde::Serializer>(runs: &RefCell<Vec<Rc<LuaRun>>>, s: S) -> Result<S::Ok, S::Error> {
        all::serialize(&runs.borrow(), s)
    }

    pub fn deserialize<'de, D: serde::Deserializer<'de>>(d: D) -> Result<RefCell<Vec<Rc<LuaRun>>>, D::Error> {
        all::deserialize(d).map(RefCell::new)
    }
}

/// One for each state a probe starts from.
const MADE: usize = 3;

impl Record {
    pub(crate) fn of(dumped: Rc<Vec<(i64, Vec<u8>)>>) -> Rc<Record> {
        Rc::new(Record { dumped, ..Default::default() })
    }

    /// The runs behind a path whose last one is `last`.
    fn behind(&self, last: i64) -> Option<usize> {
        let at = self.runs.borrow().iter().rposition(|run| run.last == last).map(|i| i + 1);
        at.or((last == 0).then_some(0)).filter(|_| !self.open.get())
    }

    /// Sandboxes share the state while no trial changed it.
    fn state(&self, m: &Machine, last: i64) -> Option<State> {
        let n = self.behind(last)?;
        let whole = |lua: &State| {
            let Some(shared) = lua.app_data_ref::<Shared>() else { return false };
            let runs = shared.record.runs.borrow();
            let same = runs[n..].iter().all(|run| run.last == last && run.taint.is_empty());
            same && shared.last.get() == last && shared.dispatch.borrow().is_empty()
        };
        if let Some((_, lua)) = self.made.borrow().iter().find(|(at, lua)| *at == n && lua.as_ref().is_none_or(whole)) {
            return lua.clone();
        }
        let past = Past { runs: self.runs.borrow()[..n].to_vec(), ran: 0, last, ahead: None };
        let lua = fresh_state(m, &self.dumped).filter(|lua| {
            lua.app_data_ref::<Shared>().is_some_and(|shared| {
                past.give(m, lua, &shared);
                shared.last.get() == last
            })
        });
        let mut made = self.made.borrow_mut();
        made.retain(|(at, _)| *at != n);
        if made.len() == MADE {
            made.remove(0);
        }
        made.push((n, lua.clone()));
        lua
    }
}

impl Shared {
    fn changed(&self, last: i64) {
        self.last.set(last);
        self.chain.borrow_mut().push(last);
    }

    fn clear_failure(&self) {
        self.failed.set(false);
        self.failed_writes.set(None);
    }
}

/// One run as a package cache keeps it. Lua is deterministic given its library calls' answers, so [`replay`] restores
/// the state.
#[derive(serde::Serialize, serde::Deserialize)]
pub(crate) struct LuaRun {
    what: What,
    calls: Option<Vec<Call>>,
    failed: bool,
    taint: Taint,
    last: i64,
}

impl LuaRun {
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
    Function(i64, bool),
    Lost,
}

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
    Module(Span),
    Error(String),
    Unknown,
}

#[derive(serde::Serialize, serde::Deserialize)]
enum Kept {
    Nil,
    Bool(bool),
    Int(i64),
    Text(Vec<u8>),
    Unknown(Lacks),
    Token(Token),
    Tokens(Vec<Token>),
    /// By name.
    Fields(Vec<(Vec<u8>, Kept)>),
}

/// A source stands by its file's name and a chunk by its text, which are the same in the next run.
type Taint = std::collections::BTreeSet<Write>;

const CHUNK: &str = "[\\directlua";

const HEAP_PER_WALK: usize = 1024;

fn own_error(trace: &str) -> Option<String> {
    let text = trace.strip_prefix("runtime error: ").or_else(|| trace.strip_prefix("syntax error: "))?;
    let (at, what) = text.lines().next()?.strip_prefix(CHUNK)?.split_once("]:")?;
    (!trace.contains("satex: ")).then(|| format!("{CHUNK}{at}]:{what}"))
}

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

fn source_text(lua: &State, name: &str) -> Option<String> {
    match name.strip_prefix(CHUNK) {
        Some(k) => {
            let k: usize = k.trim().strip_suffix(']')?.parse().ok()?;
            Some(lua.app_data_ref::<Shared>()?.chunks.borrow().get(k)?.to_string())
        }
        None => crate::project::overlay::read_to_string(name.as_ref()).ok(),
    }
}

fn function_text(lua: &State, of: &Origin) -> Option<String> {
    let text = source_text(lua, &of.file)?;
    let shared = lua.app_data_ref::<Shared>()?;
    let mut files = shared.functions.borrow_mut();
    let (was, functions) = files.entry(of.file.clone()).or_default();
    if *was != text {
        (*was, *functions) = (text, Default::default());
    }
    functions.entry(of.nth).or_insert_with(|| super::function_text(was, of.nth)).clone()
}

pub(super) enum Code<'t> {
    Chunk(&'t str),
    Function(&'t Origin),
}

pub(super) struct Origin {
    file: String,
    lines: (usize, usize),
    nth: usize,
}

fn sources(m: &mut Machine, code: &Code, stopped: &[String]) -> Sources {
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

fn kept_source(lua: &State, name: &str) -> String {
    match name.starts_with(CHUNK) {
        true => format!("{CHUNK}{}", source_text(lua, name).unwrap_or_default()),
        false => name.rsplit('/').next().unwrap_or(name).to_string(),
    }
}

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

const FIELDS: &str = include_str!("../../data/luatex-fields.txt");

pub(super) fn library(library: &str, field: &str) -> bool {
    static KNOWN: std::sync::LazyLock<std::collections::BTreeSet<(&str, &str)>> = std::sync::LazyLock::new(|| {
        let fields = FIELDS.lines().filter_map(|line| line.strip_prefix("F ")?.split_once(' '));
        fields.map(|(library, rest)| (library, rest.split(' ').next().unwrap_or(rest))).collect()
    });
    KNOWN.contains(&(library, field))
}

/// A hash of every Lua run of this path, its text, calls and answers, so equal hashes are equal states. All paths share
/// one state, and a path owns it only while this name holds its last run. As a global assignment it follows choices,
/// joins and caches: a path with another value runs no Lua, so its results are unknown. Only a run that wrote state
/// older than itself changes it.
const LAST_RUN: &str = "lua last run";

/// A join keeps the least, so the state's first that many runs are on every joined path.
const RUNS: &str = "lua runs";

/// A recorded load that runs Lua reads this and [`LAST_RUN`], so its cache keys on both.
const UNFINISHED: &str = "lua unfinished";

/// False for a checkpoint copy whose state went on without it.
pub fn in_step(m: &Machine) -> bool {
    let last = m.lua.state.as_ref().and_then(|lua| Some(lua.app_data_ref::<Shared>()?.last.get()));
    last_run(m) == Some(last.or(m.lua.past.as_ref().map(|past| past.last)).unwrap_or(0))
}

fn last_run(m: &Machine) -> Option<i64> {
    let slot = m.out.interner.lookup(LAST_RUN).and_then(|slot| m.env.peek(slot.0));
    match slot.map(|b| &b.value) {
        None => Some(0),
        Some(Value::Int(n)) => Some(*n),
        _ => None,
    }
}

/// Whether both paths are known to be behind the same runs.
pub(crate) fn alike(a: &Machine, b: &Machine) -> bool {
    last_run(a).is_some() && last_run(a) == last_run(b)
}

/// This path did what no entry of [`Record`] tells, so it is no longer behind the runs up to its last one.
fn strayed(m: &mut Machine) {
    let slot = m.intern(LAST_RUN);
    m.env.set_value(slot, Value::Unknown, true);
}

fn common(m: &Machine, shared: &Shared) -> Option<usize> {
    fn least(value: &Value) -> Option<i64> {
        match value {
            Value::Int(n) => Some(*n),
            Value::Num { num, .. } => Some(num.lo),
            Value::OneOf(values) => values.iter().map(least).min()?,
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

fn step(lua: &State, shared: &Shared, to: (usize, Option<usize>), stale: bool) -> R<bool> {
    shared.step.set(to);
    let since = to.1.map_or(LV::Nil, |n| LV::Integer(n as i64));
    lua.named_registry_value::<mlua::Function>(STEP)?.call((to.0 as i64, since, stale))
}

pub(super) fn dump(m: &mut Machine) -> Vec<(i64, Vec<u8>)> {
    if m.lua.state.is_none() {
        return Vec::new();
    }
    let kept = RefCell::new(Vec::new());
    enter(m, Span::default(), What::Lost, None, None, |lua| {
        let pairs: Vec<LV> = lua.named_registry_value::<mlua::Function>(DUMP)?.call(())?;
        let register = |[n, code]: &[LV; 2]| Some((n.as_integer()?, code.as_string()?.as_bytes().to_vec()));
        *kept.borrow_mut() = pairs.as_chunks::<2>().0.iter().filter_map(register).collect();
        Ok(())
    });
    kept.into_inner()
}

pub(super) fn fresh(m: &mut Machine) {
    for name in [LAST_RUN, RUNS] {
        let slot = m.intern(name);
        if m.env.peek(slot.0).is_some() {
            m.env.set_value(slot, Value::Int(0), true);
        }
    }
}

fn unknown<T>(lua: &State) -> R<T> {
    fail(lua);
    Err(mlua::Error::runtime("satex: unknown"))
}

fn fail(lua: &State) {
    let writes = lua.named_registry_value::<mlua::Function>(TRACK).and_then(|t| t.call::<i64>(())).ok();
    if let Some(shared) = lua.app_data_ref::<Shared>()
        && !shared.failed.replace(true)
    {
        shared.failed_writes.set(writes);
    }
}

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

pub(super) struct Run<'r, 'a> {
    m: &'r mut Machine<'a>,
    span: Span,
    out: Vec<Pending>,
    room: usize,
    files: Vec<crate::engine::tex::FileId>,
    stopped: Vec<crate::engine::tex::FileId>,
    captured: Vec<Vec<Token>>,
    log: Vec<MultiValue>,
    calls: Vec<Call>,
    digest: Digest,
    at: Option<usize>,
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
    /// The digits of a number, `line` as `tex.print` ends one.
    Number {
        natural: bool,
        line: bool,
    },
    Unknown,
}

type Op = for<'r, 'a> fn(&RefCell<Run<'r, 'a>>, &State, MultiValue) -> R<MultiValue>;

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
    ("satex.current_font", current_font),
    ("satex.font_provides", font_provides),
    ("satex.font_has_glyph", font_has_glyph),
    ("satex.font_slot_of_name", font_slot_of_name),
    ("satex.new_font", new_font),
    ("satex.append", append),
    ("satex.mode", mode),
    ("satex.void", void),
    ("satex.forcehmode", force_hmode),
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
    ("kpse.var_value", var_value),
    ("satex.unheard", unheard),
    ("satex.loader_field", loader_field),
    ("satex.loader_callbacks", loader_callbacks),
    ("satex.loader_added", loader_added),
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
    (NAMES_JOB, names_job),
    ("lfs.attributes", attributes),
    ("md5.sum", md5_sum),
];

fn op(name: &str) -> usize {
    OPS.iter().position(|(n, _)| *n == name).expect("an op")
}

fn list(lua: &State, table: &Table) -> R<Vec<LV>> {
    lua.named_registry_value::<mlua::Function>(WHOLE)?.call::<()>(table)?;
    table.sequence_values().collect()
}

fn dispatch(lua: &State, k: usize, mut args: MultiValue) -> R<MultiValue> {
    let Some(d) = lua.app_data_ref::<Shared>().and_then(|s| s.dispatch.borrow().last().cloned()) else {
        return unknown(lua);
    };
    args.push_front(LV::Integer(k as i64));
    d.call(args)
}

fn new_state(memory: u64, steps: u64, jit: bool, record: Rc<Record>) -> R<State> {
    let lua = bounded(StdLib::UTF8 | StdLib::COROUTINE, memory, steps, 0)?;
    lua.set_app_data(Shared { record, ..Default::default() });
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
        MetaMethod::Len,
    ] {
        unknown_mt.set(mm.name(), lua.create_function(|lua, _: MultiValue| marker(lua))?)?;
    }
    // Joining numbers and strings gives a string. Another value may have its own way to join.
    let joined = lua.create_function(|_, args: MultiValue| {
        let plain = |v: &LV| match lacks(v) {
            Some(kind) => kind != Lacks::Any,
            None => matches!(v, LV::String(_) | LV::Integer(_) | LV::Number(_)),
        };
        Ok(unknown_of(if args.iter().all(plain) { Lacks::Text } else { Lacks::Any }))
    })?;
    unknown_mt.set(MetaMethod::Concat.name(), joined)?;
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
    for (kind, name) in LACKS.into_iter().zip(HOLES) {
        lua.globals().raw_set(name, unknown_of(kind))?;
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
    // SAFETY: Lua's own `luaopen_debug`. Only the prelude sees the library, for `module`.
    satex.set("debug", unsafe { lua.create_c_function(mlua::ffi::luaopen_debug) }?.call::<Table>(())?)?;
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
    satex.set("pure", unsafe { lua.create_c_function(satex_pure) }?)?;
    // SAFETY: as above.
    satex.set("held", unsafe { lua.create_c_function(satex_held) }?)?;
    // SAFETY: as above.
    let mark = unsafe { lua.create_c_function(satex_mark) }?;
    // SAFETY: as above.
    lua.set_named_registry_value(FIELDS_OF, unsafe { lua.create_c_function(satex_fields) }?)?;
    // SAFETY: as above.
    lua.set_named_registry_value(UPVALUES, unsafe { lua.create_c_function(satex_upvalues) }?)?;
    // SAFETY: as above.
    lua.set_named_registry_value(CLOSURES, unsafe { lua.create_c_function(satex_closures) }?)?;
    // SAFETY: as above.
    lua.set_named_registry_value(WHOLE, unsafe { lua.create_c_function(satex_whole) }?)?;
    // SAFETY: as above.
    lua.set_named_registry_value(NTH, unsafe { lua.create_c_function(satex_nth) }?)?;
    libraries.set("lpeg", lpeg)?;
    let (dump, undump): (mlua::Function, mlua::Function) =
        lua.load(PRELUDE).set_name("=satex").set_mode(ChunkMode::Text).call(libraries)?;
    lua.set_named_registry_value(DUMP, dump)?;
    lua.set_named_registry_value(UNDUMP, undump)?;
    let tex: Table = lua.globals().raw_get("tex")?;
    for table in [tex.raw_get::<LV>("count")?, tex.raw_get("dimen")?, LV::Table(tex)] {
        mark.call::<()>((ENGINE, table))?;
    }
    mark.call::<()>(FIXED)?;
    Ok(lua)
}

fn lua_memory(m: &Machine) -> u64 {
    match m.cfg.limits.memory.as_u64() {
        0 => m.cfg.lua.memory.as_u64(),
        all => (all / 4).min(m.cfg.lua.memory.as_u64()),
    }
}

fn state(m: &mut Machine) -> Option<State> {
    if m.lua.state.is_none() {
        let record = m.out.lua.clone();
        let lua = match m.lua.past.take() {
            None if m.lua.sandboxed => record.state(m, last_run(m)?)?,
            past => {
                let lua = fresh_state(m, &record.dumped)?;
                if let Some(past) = past {
                    past.give(m, &lua, &*lua.app_data_ref::<Shared>()?);
                }
                lua
            }
        };
        m.out.lua = lua.app_data_ref::<Shared>()?.record.clone();
        m.lua.state = Some(lua);
    }
    m.lua.state.clone()
}

fn fresh_state(m: &Machine, dumped: &Rc<Vec<(i64, Vec<u8>)>>) -> Option<State> {
    let record = Record::of(dumped.clone());
    let lua = new_state(lua_memory(m), m.cfg.lua.steps, m.out.plugins.runs_luajit(), record).ok()?;
    let kind = match m.out.plugins.platform {
        super::super::Platform::Linux | super::super::Platform::Macos => "unix",
        super::super::Platform::Windows => "windows",
    };
    let os: Table = lua.globals().raw_get("os").ok()?;
    os.raw_set("type", kind).ok()?;
    if m.assumes("assume_environment", |a| a.assume_environment) {
        let (name, system, arm) = match m.out.plugins.platform {
            super::super::Platform::Linux => ("linux", "Linux", "aarch64"),
            super::super::Platform::Macos => ("macosx", "Darwin", "arm64"),
            super::super::Platform::Windows => ("windows", "Windows", "arm64"),
        };
        os.raw_set("name", name).ok()?;
        let program = m.out.distribution.program(m.out.plugins.engine.as_str());
        let own = program.and_then(|path| path.canonicalize().ok()).and_then(|path| Some(path.parent()?.to_owned()));
        let trees = m.out.distribution.roots.iter().filter_map(|root| root.parent()?.canonicalize().ok());
        if let Some(dir) = own.filter(|dir| trees.into_iter().any(|tree| dir.starts_with(tree))) {
            os.raw_set("selfdir", dir.display().to_string()).ok()?;
        }
        let machine = if cfg!(target_arch = "aarch64") { arm } else { "x86_64" };
        let uname = lua.create_function(move |lua, ()| {
            let parts = lua.create_table()?;
            parts.raw_set("sysname", system)?;
            parts.raw_set("machine", machine)?;
            for name in ["nodename", "release", "version"] {
                parts.raw_set(name, unknown_of(Lacks::Text))?;
            }
            Ok(parts)
        });
        os.raw_set("uname", uname.ok()?).ok()?;
        let getenv = lua.create_function(|lua, args| dispatch(lua, op("satex.getenv"), args)).ok()?;
        let (shown, reader) = (lua.create_table().ok()?, lua.create_table().ok()?);
        let read = getenv.clone();
        let field = lua.create_function(move |_, (_, name): (LV, LV)| read.call::<LV>(name)).ok()?;
        reader.raw_set("__index", field).ok()?;
        reader.raw_set("__pairs", lua.create_function(|lua, _: MultiValue| unknown::<LV>(lua)).ok()?).ok()?;
        shown.set_metatable(Some(reader)).ok()?;
        os.raw_set("env", shown).ok()?;
        os.raw_set("getenv", getenv).ok()?;
    }
    if let Ok(undump) = lua.named_registry_value::<mlua::Function>(UNDUMP) {
        for (n, text) in dumped.iter() {
            undump.call::<()>((*n, lua.create_string(text).ok()?)).ok()?;
        }
    }
    Some(lua)
}

/// The runs that made a state, for a copy that goes on without the run's own.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub(in crate::plugins) struct Past {
    #[serde(with = "crate::fixed::shared::all")]
    runs: Vec<Rc<LuaRun>>,
    ran: u64,
    last: i64,
    /// The state of a run that went on from here, which this one follows.
    #[serde(skip)]
    ahead: Option<State>,
}

impl Past {
    /// A state its runs do not give again is no path's.
    fn give(&self, m: &Machine, lua: &State, shared: &Shared) {
        shared.ran.set(self.ran);
        if !rerun(m, lua, shared, &self.runs) || shared.last.get() != self.last {
            shared.last.set(-1);
            shared.chain.borrow_mut().clear();
        }
        shared.least.set(shared.chain.borrow().len());
    }
}

/// A checkpoint also keeps what gives its state again, as the run changes the one state.
pub(crate) fn keep(m: &mut Machine) {
    if let Some(lua) = m.lua.state.as_ref().filter(|_| in_step(m)) {
        m.lua.past = lua.app_data_ref::<Shared>().map(|shared| {
            let runs = shared.record.runs.borrow().clone();
            Rc::new(Past { runs, ran: shared.ran.get(), last: shared.last.get(), ahead: None })
        });
    }
}

/// The state is one for all copies of a run. Afterwards this one has its own, made when Lua next runs.
pub(crate) fn part(m: &mut Machine) {
    keep(m);
    if m.lua.past.is_some() {
        m.lua.state = None;
    }
}

/// Whether this run of a checkpoint can go on: it has the state it was taken with, or its runs give it again.
pub(crate) fn resumes(m: &mut Machine) -> bool {
    if m.lua.past.is_none() || m.lua.state.is_some() && in_step(m) {
        m.lua.past = None;
        return in_step(m);
    }
    m.lua.state = None;
    let kept = m.lua.past.clone();
    let stands = state(m).is_some() && in_step(m);
    if !stands {
        (m.lua.state, m.lua.past) = (None, kept);
    }
    stands
}

/// `m` was copied from `of` earlier and is about to run what `of` has run since.
pub(crate) fn follow(m: &mut Machine, of: &Machine) {
    if let Some(past) = &mut m.lua.past {
        Rc::make_mut(past).ahead = of.lua.state.clone();
    }
}

/// Whether the state followed has run these runs next. Equal hashes are equal states.
fn followed(m: &mut Machine, runs: &[Rc<LuaRun>]) -> bool {
    let Some(past) = m.lua.past.as_ref().filter(|past| past.ahead.is_some() && in_step(m)) else { return false };
    let alike = past.ahead.as_ref().and_then(|lua| lua.app_data_ref::<Shared>()).is_some_and(|shared| {
        let theirs = shared.record.runs.borrow();
        let theirs = theirs.get(past.runs.len()..past.runs.len() + runs.len());
        theirs.is_some_and(|theirs| theirs.iter().zip(runs).all(|(a, b)| a.last == b.last))
    });
    if alike && let Some(past) = &mut m.lua.past {
        let past = Rc::make_mut(past);
        past.runs.extend_from_slice(runs);
        past.ran += 1;
        past.last = runs.last().map_or(past.last, |run| run.last);
    }
    alike
}

/// `m` followed `of` to here and takes its state, unless they number a token's name or a file apart.
pub(crate) fn hand_over(m: &mut Machine, of: &Machine) {
    let Some(past) = &mut m.lua.past else { return };
    let past = Rc::make_mut(past);
    let Some(lua) = past.ahead.take() else { return };
    let Some(shared) = lua.app_data_ref::<Shared>() else { return };
    let files = |(a, b): (&crate::analysis::machine::FileInfo, &crate::analysis::machine::FileInfo)| a.path == b.path;
    let (ours, theirs) = (&m.out.interner, &of.out.interner);
    let named = |sym: &crate::engine::tex::Sym| (sym.0 as usize) < ours.len() && ours.name(*sym) == theirs.name(*sym);
    if shared.last.get() == past.last
        && m.out.files.iter().zip(&of.out.files).all(files)
        && shared.given.borrow().iter().all(named)
    {
        *shared.record.runs.borrow_mut() = std::mem::take(&mut past.runs);
        shared.ran.set(past.ran);
        m.out.lua = shared.record.clone();
        drop(shared);
        (m.lua.state, m.lua.past) = (Some(lua), None);
    }
}

/// A global set again (`n = 1`, not `n = n or {}`) is removed so that `__index` reads it as unknown. A field or local
/// holds the unknown value. `Err`: the state is not what the runs made it.
fn taint(lua: &State, shared: &Shared, writes: &Taint) -> R<()> {
    let g = lua.globals();
    let fields: mlua::Function = lua.named_registry_value(FIELDS_OF)?;
    let mut upvalues = Upvalues::of(lua)?;
    let source = |name: &str| match name.strip_prefix(CHUNK) {
        Some(code) => chunk_name(lua, code),
        None => name.to_string(),
    };
    let here: Vec<Write> = writes.iter().map(|w| renamed(w, &source)).collect();
    let mut tables: Vec<(Vec<Table>, &Option<LuaKey>, bool)> = Vec::new();
    for write in &here {
        if let Write::Field { places: Some(places), key, kept } = write {
            let found = places.iter().map(|p| tables_at(lua, &mut upvalues, p)).collect::<R<Vec<_>>>()?;
            tables.push((found.concat(), key, *kept));
        }
    }
    let set = |v: &LV| !matches!(v, LV::Nil | LV::Boolean(false)) && !is_unknown(v);
    let anywhere = lua.create_table()?;
    for (found, key, kept) in tables {
        for table in found {
            if let Some(key) = key.as_ref().filter(|_| kept)
                && set(&table.raw_get::<LV>(key)?)
            {
                continue;
            }
            fields.call::<()>((table, key.as_ref(), kept))?;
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
            Write::Upvalue { source, name } => upvalues.mark(source, name, true)?,
            Write::Field { places: None, key: Some(key), .. } => anywhere.raw_set(key, true)?,
            Write::Field { .. } => {}
        }
    }
    fields.call::<()>((LV::Nil, anywhere))?;
    shared.tainted.borrow_mut().extend(writes.iter().cloned());
    Ok(())
}

fn stamp(lua: &State, shared: &Shared, writes: &Taint) -> R<()> {
    let mut upvalues = Upvalues::of(lua)?;
    let field: mlua::Function = lua.named_registry_value(STAMP)?;
    let source = |name: &str| match name.strip_prefix(CHUNK) {
        Some(code) => chunk_name(lua, code),
        None => name.to_string(),
    };
    step(lua, shared, (shared.chain.borrow().len(), None), false)?;
    let anywhere = lua.create_table()?;
    for write in writes.iter().map(|w| renamed(w, &source)) {
        match &write {
            Write::Global { name, .. } => field.call::<()>((lua.globals(), name.as_str()))?,
            Write::Globals => field.call::<()>(lua.globals())?,
            Write::Upvalue { source, name } => upvalues.mark(source, name, false)?,
            Write::Field { places: None, key: Some(key), .. } => anywhere.raw_set(key, true)?,
            Write::Field { places: None, key: None, .. } => {}
            Write::Field { places: Some(places), key, kept } => {
                for place in places {
                    for table in tables_at(lua, &mut upvalues, place)? {
                        field.call::<()>((table, key.as_ref(), *kept))?;
                    }
                }
            }
        }
    }
    field.call::<()>((LV::Nil, anywhere))
}

/// The upvalues of a source's functions, found by one walk of the heap a source: no function is made while it is used.
struct Upvalues {
    ask: mlua::Function,
    closures: mlua::Function,
    of: crate::fixed::HashMap<String, Table>,
    held: crate::fixed::HashMap<(String, String), Vec<LV>>,
}

impl Upvalues {
    fn of(lua: &State) -> R<Self> {
        let (ask, closures) = (lua.named_registry_value(UPVALUES)?, lua.named_registry_value(CLOSURES)?);
        Ok(Self { ask, closures, of: Default::default(), held: Default::default() })
    }

    fn of_source(&mut self, source: &str) -> R<Table> {
        if let Some(found) = self.of.get(source) {
            return Ok(found.clone());
        }
        let found: Table = self.closures.call(source)?;
        self.of.insert(source.to_string(), found.clone());
        Ok(found)
    }

    fn held(&mut self, source: &str, name: &str) -> R<Vec<LV>> {
        let key = (source.to_string(), name.to_string());
        if let Some(held) = self.held.get(&key) {
            return Ok(held.clone());
        }
        let of = self.of_source(source)?;
        let held: Table = self.ask.call((of, name))?;
        let held = held.sequence_values().collect::<R<Vec<LV>>>()?;
        self.held.insert(key, held.clone());
        Ok(held)
    }

    /// Any value from here on, or on the path that runs.
    fn mark(&mut self, source: &str, name: &str, spoil: bool) -> R<()> {
        let of = self.of_source(source)?;
        self.ask.call((of, name, spoil, !spoil))
    }
}

fn tables_at(lua: &State, upvalues: &mut Upvalues, place: &Place) -> R<Vec<Table>> {
    let mut found: Vec<LV> = match &place.root {
        Root::Global(name) => vec![lua.globals().raw_get(name.as_str())?],
        Root::Functions => vec![LV::Table(functions(lua, false)?)],
        Root::Upvalue(source, name) => upvalues.held(source, name)?,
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

fn after(text: &str, from: usize) -> String {
    text.lines().skip(from.saturating_sub(1)).collect::<Vec<_>>().join("\n")
}

fn lines(lua: &State, path: &str, from: usize, to: usize) -> Option<String> {
    let text = source_text(lua, path)?;
    Some(text.lines().skip(from.saturating_sub(1)).take((to + 1).saturating_sub(from)).collect::<Vec<_>>().join("\n"))
}

pub(super) type Printed = (Vec<Token>, bool);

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
    for name in [LAST_RUN, UNFINISHED] {
        let slot = m.intern(name);
        m.env.note_read(slot, crate::engine::env::ReadKind::Value);
    }
    let lua = state(m)?;
    let outer = m.lua.depth == 0;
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
        let shared = lua.app_data_ref::<Shared>()?;
        shared.ran.set(shared.ran.get() + 1);
        shared.record.open.set(true);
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
    let mut wrote = true;
    // After an outcome's run wrote, the state is no path's.
    let mut spoiled = false;
    let (step_before, since) = {
        let before = lua.app_data_ref::<Shared>()?.step.get();
        (before, before.1.filter(|_| !outer).into_iter().chain(lacks).min())
    };
    let mut stale = false;
    m.lua.depth += 1;
    let outcomes = m.cfg.lua.outcomes;
    let run = RefCell::new(Run::new(m, span));
    let mut texts: Vec<(Vec<Pending>, Vec<Token>)> = Vec::new();
    let result = lua.scope(|scope| {
        let d = scope.create_function(|lua, mut args: MultiValue| {
            let Some(LV::Integer(k)) = args.pop_front() else { return unknown(lua) };
            let Some((name, f)) = usize::try_from(k).ok().and_then(|k| OPS.get(k)) else { return unknown(lua) };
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
            let f = |lua, args: MultiValue| match args.iter().any(is_unknown) && ANSWERS.contains(name) {
                true => ret(lua, marker(lua)?),
                false => f(&run, lua, args),
            };
            if again.is_some() {
                return f(lua, args);
            }
            if crate::analysis::budget::over() {
                return unknown(lua);
            }
            let shared = lua.app_data_ref::<Shared>().ok_or_else(|| mlua::Error::runtime("satex: no state"))?;
            let (asked, before) = (asked(&*run.borrow().m, name, &args), shared.record.runs.borrow().len());
            let result = f(lua, args);
            let runs = shared.record.runs.borrow_mut().split_off(before);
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
        // The outermost run is one epoch: writing what it made is no change.
        let before = track.call::<i64>(outer.then_some(true));
        let mut result = if starts { work(&lua) } else { unknown(&lua) };
        let mut after = track.call::<i64>(outer.then_some(false));
        // Stopped at a test of an unknown before any write: one run per outcome, and the text is one of their outputs.
        // A run that writes or acts on the machine after a test ends them.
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
                let at_failure = lua.app_data_ref::<Shared>().and_then(|shared| shared.failed_writes.take());
                if !clean(&start, &at_failure.map_or(end.clone(), Ok)) {
                    // A raw set the VM does not stop wrote one outcome's value, so the state is no path's.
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
        // A `pcall` may have caught the limit's error, so what ran on is no result.
        let failed = result.is_err() || cut.is_some() || shared.failed.replace(failed_before) || stale;
        // A run that wrote becomes the state's and this path's last. One that wrote nothing changes neither, even if it
        // failed, so forked paths stay in step.
        if wrote {
            use std::hash::BuildHasher;
            let h = crate::engine::tex::NameHash.hash_one((shared.last.get(), &what, &text, digest.0));
            shared.changed((h >> 1) as i64 | 1);
            if !spoiled && lacks.is_none() {
                let runs = shared.chain.borrow().len() as i64;
                for (name, value) in [(LAST_RUN, shared.last.get()), (RUNS, runs)] {
                    let slot = m.intern(name);
                    m.env.set_value(slot, Value::Int(value), true);
                }
            }
        }
        if wrote && spoiled || lacks.is_some() && (wrote || failed) {
            strayed(m);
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
        let trace = result.as_ref().err().map(ToString::to_string).unwrap_or_default();
        if failed && m.cfg.verbose >= 3 {
            crate::util::progress::note!("satex: Lua at {}:{} stopped: {trace}", m.out.file_name(span.file), span.line);
        }
        // Lua's own error in document code: LuaTeX stops with the same text. A library's Lua is assumed to run, so in a
        // mixed chunk only syntax errors count.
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
        if let Some(Origin { file: path, lines: span, .. }) = &origin
            && let Some(file) = source_text(&lua, path)
        {
            let (from, to) = *span;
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
            None => _ = unfinished.insert(Write::Globals),
        }
    }
    if lacks.is_some() {
        if failed && let Some(shared) = lua.app_data_ref::<Shared>() {
            may_lack(m, &lua, &shared, &unfinished);
        }
    } else if let Some(shared) = lua.app_data_ref::<Shared>() {
        lost |= failed && !mark_unfinished(m, &lua, &shared, &unfinished);
        let kept = wrote || !outer || calls.iter().any(|c| !c.runs.is_empty());
        if kept || failed {
            let what = if lost { What::Lost } else { what.clone() };
            let calls = kept.then_some(calls);
            shared.record.runs.borrow_mut().push(Rc::new(LuaRun {
                what,
                calls,
                failed,
                taint: unfinished,
                last: shared.last.get(),
            }));
        }
    }
    if outer && let Some(shared) = lua.app_data_ref::<Shared>() {
        shared.record.open.set(false);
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
                Pending::Number { natural, line } if m.catcodes.cat('0') == Some(Catcode::Other) => {
                    let hi = crate::engine::value::WORD_MAX;
                    let lo = if natural { 0 } else { -hi };
                    tokens.extend(m.digits_in(crate::engine::value::Num::range(lo, hi), span));
                    if line && !(ends && i + 1 == n) {
                        tokens.push(Token::new(Tok::Chr(' ', Catcode::Space), span));
                    }
                    state = LineState::New;
                }
                Pending::Unknown | Pending::Number { .. } => {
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

fn lose(m: &mut Machine, shared: &Shared) {
    shared.least.set(shared.chain.borrow().len());
    for name in [LAST_RUN, RUNS] {
        let slot = m.intern(name);
        m.env.set_value(slot, Value::Unknown, true);
    }
}

fn walk(m: &mut Machine, lua: &State, writes: &Taint) {
    let local = |p: &Place| matches!(p.root, Root::Upvalue(..));
    let walks = writes.iter().map(|w| match w {
        Write::Upvalue { .. } => 1,
        Write::Field { places: Some(places), .. } => places.iter().filter(|p| local(p)).count(),
        _ => 0,
    });
    m.env.walked.add(walks.sum::<usize>() * (lua.used_memory() / HEAP_PER_WALK));
}

fn mark_unfinished(m: &mut Machine, lua: &State, shared: &Shared, writes: &Taint) -> bool {
    let outer = m.lua.depth == 0;
    let settled = outer && {
        let settled = shared.settled.borrow();
        settled.0 == shared.last.get() && writes.is_subset(&settled.1)
    };
    let whole = settled || taint(lua, shared, writes).is_ok();
    if !settled && m.cfg.verbose >= 4 {
        crate::util::progress::note!("satex: what the stopped Lua may have written: {writes:?}, all told: {whole}");
    }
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
        strayed(m);
        return may_lack(m, &lua, &shared, &taint);
    }
    mark_unfinished(m, &lua, &shared, &taint);
    let last = shared.last.get();
    shared.record.runs.borrow_mut().push(Rc::new(LuaRun { what: What::Lost, calls: None, failed: true, taint, last }));
}

pub(super) fn chunk(m: &mut Machine, code: &str, span: Span) -> Option<Printed> {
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

pub(super) fn function(m: &mut Machine, id: i64, bytecode: bool, span: Span) -> Option<Printed> {
    m.side_effects += 1;
    let origin = origin(m, id, bytecode);
    let text = origin.as_ref().and_then(|o| {
        let lua = m.lua.state.as_ref()?;
        function_text(lua, o).or_else(|| lines(lua, &o.file, o.lines.0, o.lines.1))
    });
    let what = What::Function(id, bytecode);
    enter(m, span, what.clone(), text, origin, |lua| what.run(lua))
}

pub(crate) fn mark(m: &Machine) -> (usize, u64) {
    let shared = m.lua.state.as_ref().and_then(|lua| lua.app_data_ref::<Shared>());
    let past = m.lua.past.as_ref().map_or((0, 0), |past| (past.runs.len(), past.ran));
    shared.map_or(past, |shared| (shared.record.runs.borrow().len(), shared.ran.get()))
}

/// `Some(None)` if no Lua ran, `None` if the state is not what the runs made of it for this path.
pub(crate) fn since(m: &Machine, from: (usize, u64)) -> Option<Option<Vec<Rc<LuaRun>>>> {
    if mark(m).1 == from.1 {
        return Some(None);
    }
    let shared = m.lua.state.as_ref()?.app_data_ref::<Shared>()?;
    let runs = shared.record.runs.borrow().get(from.0..)?.to_vec();
    in_step(m).then_some(Some(runs))
}

/// Each library call gets its kept answer if it asks the same. `false` if one did not: the state is then rebuilt from
/// the earlier runs.
pub(crate) fn replay(m: &mut Machine, runs: &[Rc<LuaRun>]) -> bool {
    if m.lua.depth == 0 && followed(m, runs) {
        return true;
    }
    let Some(lua) = state(m).filter(|_| in_step(m)) else { return false };
    let Some(shared) = lua.app_data_ref::<Shared>() else { return false };
    shared.ran.set(shared.ran.get() + 1);
    let before = shared.record.runs.borrow().len();
    if rerun(m, &lua, &shared, runs) {
        return true;
    }
    let (last, ran) = (shared.last.replace(-1), shared.ran.get());
    let kept = shared.record.runs.borrow()[..before].to_vec();
    if m.lua.depth == 0 {
        (m.lua.state, m.lua.past) = (None, Some(Rc::new(Past { runs: kept, ran, last, ahead: None })));
        let _ = state(m);
    }
    false
}

fn rerun(m: &Machine, lua: &State, shared: &Shared, runs: &[Rc<LuaRun>]) -> bool {
    runs.iter().all(|run| {
        let same = run_again(m, lua, shared, run, m.lua.depth == 0);
        shared.record.runs.borrow_mut().push(run.clone());
        same
    })
}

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
                    Some(call) if OPS.get(usize::from(call.op)).is_some_and(|(name, _)| *name == NAMES_JOB) => {
                        let (raw, shown) = job_names(m);
                        let names = names_as(&args, &raw, &shown);
                        same.set(same.get() && matches!(&call.answer, Answer::Values(v) if matches!(v[..], [Kept::Bool(b)] if b == names)));
                        given(m, lua, &call.answer)
                    }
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
            let _ = lua.named_registry_value::<mlua::Function>(CHOICES)?.call::<bool>((0, 0));
            result
        });
        shared.failed_writes.set(writes_before);
        let failed = result.is_err() || shared.failed.replace(failed_before);
        if !same.get() || at.get() != calls.len() || failed != run.failed {
            return false;
        }
    }
    if let What::Chunk(code) = &run.what {
        chunk_name(lua, code);
    }
    let whole = taint(lua, shared, &run.taint).is_ok();
    if shared.last.get() != run.last {
        shared.changed(run.last);
    }
    whole
}

fn asked(m: &Machine, name: &str, args: &MultiValue) -> u64 {
    fn put(hash: &mut Digest, m: &Machine, v: &LV, depth: usize) {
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

fn put_kept(hash: &mut Digest, m: &Machine, v: &Kept) {
    match v {
        Kept::Nil => hash.put(&13u8),
        Kept::Unknown(kind) => hash.put(&(14u8, *kind as u8)),
        Kept::Bool(b) => hash.put(&(1u8, b)),
        Kept::Int(n) => hash.put(&(2u8, n)),
        Kept::Text(s) => hash.put(&(4u8, s)),
        Kept::Token(t) => put_token(hash, m, *t),
        Kept::Tokens(list) => {
            hash.put(&(5u8, list.len()));
            list.iter().for_each(|t| put_token(hash, m, *t));
        }
        Kept::Fields(fields) => {
            hash.put(&(15u8, fields.len()));
            for (name, v) in fields {
                hash.put(name);
                put_kept(hash, m, v);
            }
        }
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
            values.iter().for_each(|v| put_kept(hash, m, v));
        }
    }
}

/// None for what no other run could be given, such as a table that holds itself.
fn kept(v: &LV) -> Option<Kept> {
    kept_within(v, MOST_NESTED)
}

const MOST_NESTED: usize = 16;

fn kept_within(v: &LV, levels: usize) -> Option<Kept> {
    let levels = levels.checked_sub(1)?;
    Some(match v {
        LV::Nil => Kept::Nil,
        LV::Boolean(b) => Kept::Bool(*b),
        LV::Integer(n) => Kept::Int(*n),
        LV::String(s) => Kept::Text(s.as_bytes().to_vec()),
        LV::Table(t) if t.raw_len() == 0 && t.pairs::<LV, LV>().next().is_some() => {
            let field = |(name, v): (mlua::LuaString, LV)| Some((name.as_bytes().to_vec(), kept_within(&v, levels)?));
            let mut fields = t.pairs().map(|pair| field(pair.ok()?)).collect::<Option<Vec<_>>>()?;
            fields.sort_by(|a, b| a.0.cmp(&b.0));
            Kept::Fields(fields)
        }
        LV::Table(t) => {
            let list: Vec<Token> = t.sequence_values::<LV>().map(|v| token_of(&v.ok()?)).collect::<Option<_>>()?;
            // A key beside the list's would be lost.
            (t.pairs::<LV, LV>().count() == list.len()).then_some(Kept::Tokens(list))?
        }
        v if let Some(kind) = lacks(v) => Kept::Unknown(kind),
        v => Kept::Token(token_of(v)?),
    })
}

fn answered(result: &R<MultiValue>, failed: bool) -> Answer {
    let values = match result {
        Ok(values) => values,
        Err(_) if failed => return Answer::Unknown,
        Err(e) => return Answer::Error(e.to_string()),
    };
    if let (Some(LV::Function(_)), Some(LV::Integer(file))) = (values.front(), values.back()) {
        return Answer::Module(Span::new(*file as crate::engine::tex::FileId, 1, 1));
    }
    values.iter().map(kept).collect::<Option<_>>().map_or(Answer::Unknown, Answer::Values)
}

fn value_of(lua: &State, v: &Kept) -> R<LV> {
    Ok(match v {
        Kept::Nil => LV::Nil,
        Kept::Bool(b) => LV::Boolean(*b),
        Kept::Int(n) => LV::Integer(*n),
        Kept::Text(s) => LV::String(lua.create_string(s)?),
        Kept::Unknown(kind) => unknown_of(*kind),
        Kept::Token(t) => token_value(lua, *t)?,
        Kept::Tokens(list) => {
            LV::Table(lua.create_sequence_from(list.iter().map(|t| token_value(lua, *t)).collect::<R<Vec<_>>>()?)?)
        }
        Kept::Fields(fields) => {
            let table = lua.create_table()?;
            for (name, v) in fields {
                table.raw_set(lua.create_string(name)?, value_of(lua, v)?)?;
            }
            LV::Table(table)
        }
    })
}

fn given(m: &Machine, lua: &State, answer: &Answer) -> R<MultiValue> {
    match answer {
        Answer::Unknown => unknown(lua),
        Answer::Error(text) => Err(mlua::Error::runtime(text)),
        Answer::Module(at) => {
            let path = m.out.files.get(at.file as usize).map_or("", |f| &f.path);
            ret(lua, (loaded(lua, path)?, path, at.file))
        }
        Answer::Values(values) => values.iter().map(|v| value_of(lua, v)).collect(),
    }
}

fn arg(args: &MultiValue, k: usize) -> LV {
    args.get(k).cloned().unwrap_or(LV::Nil)
}

fn ret(lua: &State, v: impl IntoLuaMulti) -> R<MultiValue> {
    v.into_lua_multi(lua)
}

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

fn value<T: IntoLua>(lua: &State, v: Option<T>) -> R<MultiValue> {
    match v {
        Some(v) => ret(lua, v.into_lua(lua)?),
        None => ret(lua, marker(lua)?),
    }
}

fn token_value(lua: &State, t: Token) -> R<LV> {
    if let (Tok::Cs(sym), Some(shared)) = (t.tok, lua.app_data_ref::<Shared>()) {
        shared.given.borrow_mut().insert(sym);
    }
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

fn plain_catcode(lua: &State, cat: i64) -> R<Catcode> {
    match u8::try_from(cat).ok().and_then(Catcode::from_u8) {
        Some(
            Catcode::Escape | Catcode::Eol | Catcode::Ignored | Catcode::Active | Catcode::Comment | Catcode::Invalid,
        )
        | None => unknown(lua),
        Some(cat) => Ok(cat),
    }
}

fn read_catcode(lua: &State, cat: i64) -> R<Catcode> {
    if cat == Catcode::Active as i64 { Ok(Catcode::Active) } else { plain_catcode(lua, cat) }
}

fn flags(lua: &State, args: &MultiValue, from: usize) -> R<Vec<String>> {
    args.iter().skip(from).map(|v| text(lua, v)).collect()
}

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

/// The names a chunk reads the unknown values by ([`Lacks`]).
const HOLES: [&str; 8] = [
    "satex_unknown",
    "satex_unknown_whole",
    "satex_unknown_natural",
    "satex_unknown_text",
    "satex_unknown_whole_text",
    "satex_unknown_natural_text",
    "satex_unknown_loader_text",
    "satex_unknown_path_text",
];

/// The Lua code of `text`: a number not known stands as the unknown number, and a string it stands in as an unknown
/// string, since digits end none.
pub(super) fn code(m: &Machine, text: &[Token]) -> String {
    let hole = |t: &Token| {
        let sym = t.cs().filter(|&s| m.is_unknown_marker(s))?;
        m.typed_digits_of(sym).map(|num| if num.lo >= 0 { NATURAL_HOLE } else { WHOLE_HOLE })
    };
    let mut code = String::new();
    let mut rest = text;
    while let Some(at) = rest.iter().position(|t| hole(t).is_some()) {
        code.push_str(&crate::engine::tex::lua_string(&rest[..at], &m.out.interner));
        code.extend(hole(&rest[at]));
        rest = &rest[at + 1..];
    }
    if code.is_empty() && rest.len() == text.len() {
        return crate::engine::tex::lua_string(text, &m.out.interner);
    }
    code.push_str(&crate::engine::tex::lua_string(rest, &m.out.interner));
    fill(&code)
}

/// No characters, so no file has them.
const WHOLE_HOLE: char = '\u{fdd1}';
const NATURAL_HOLE: char = '\u{fdd2}';

fn fill(code: &str) -> String {
    let is_hole = |c: char| matches!(c, WHOLE_HOLE | NATURAL_HOLE);
    let name = |c: char, text: usize| HOLES[text + if c == NATURAL_HOLE { 2 } else { 1 }];
    let word = |c: char| c.is_alphanumeric() || matches!(c, '_' | '.') || is_hole(c);
    let chars: Vec<char> = code.chars().collect();
    let long = |at: usize| {
        let level = chars[at + 1..].iter().take_while(|&&c| c == '=').count();
        (chars.get(at + 1 + level) == Some(&'[')).then_some(level)
    };
    let closed = |from: usize, level: usize| {
        let end: Vec<char> = format!("]{}]", "=".repeat(level)).chars().collect();
        (from..chars.len()).find(|&i| chars[i..].starts_with(&end)).map_or(chars.len(), |i| i + end.len())
    };
    let mut out = String::with_capacity(code.len());
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let comment = c == '-' && chars.get(i + 1) == Some(&'-');
        let end = match c {
            '-' if comment => match chars.get(i + 2).filter(|&&c| c == '[').and_then(|_| long(i + 2)) {
                Some(level) => closed(i + 2, level),
                None => (i..chars.len()).find(|&j| chars[j] == '\n').unwrap_or(chars.len()),
            },
            '"' | '\'' => {
                let mut j = i + 1;
                while j < chars.len() && chars[j] != c && chars[j] != '\n' {
                    j += 1 + usize::from(chars[j] == '\\');
                }
                (j + 1).min(chars.len())
            }
            '[' if let Some(level) = long(i) => closed(i, level),
            _ => {
                let alone = is_hole(c) && !(i > 0 && word(chars[i - 1])) && !chars.get(i + 1).is_some_and(|&c| word(c));
                match alone {
                    true => out.push_str(&format!("({})", name(c, 0))),
                    false => out.push(c),
                }
                i += 1;
                continue;
            }
        };
        let part = &chars[i..end];
        match !comment && part.iter().any(|&c| is_hole(c)) {
            true => {
                let whole = match part {
                    ['"' | '\'', c, _] => name(*c, 3),
                    _ => HOLES[3],
                };
                out.push_str(&format!("({whole}"));
                out.extend(part.iter().filter(|&&c| c == '\n'));
                out.push(')');
            }
            false => out.extend(part),
        }
        i = end;
    }
    out
}

pub(super) fn general_text(m: &mut Machine, expand: bool) -> Vec<Token> {
    let body = m.read_general_text();
    if expand { m.expand_tokens(Rc::from(body)) } else { body }
}

fn text_value(m: &mut Machine, lua: &State, body: &[Token]) -> R<MultiValue> {
    let body = super::without_par(m, body);
    match m.text_known(&body) {
        Some(text) => ret(lua, text),
        None => ret(lua, marker(lua)?),
    }
}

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
    let (n, num) = {
        let m = &mut run.borrow_mut().m;
        (m.scan_int(), m.abs)
    };
    number(lua, n, num)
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

fn new_token<'r, 'a>(run: &RefCell<Run<'r, 'a>>, lua: &State, args: MultiValue) -> R<MultiValue> {
    let (n, cmd) = (int(lua, &arg(&args, 0))?, int(lua, &arg(&args, 1))?);
    let tok = of_command(&mut run.borrow_mut(), lua, n, cmd)?;
    let span = run.borrow().span;
    ret(lua, token_value(lua, Token::new(tok, span))?)
}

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

/// Each byte counts to `room` as a token. A table nested deeper than `nesting` may hold itself.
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

fn put(run: &mut Run, lua: &State, v: &LV, strings: impl Fn(Vec<String>, Span) -> Pending) -> R<()> {
    let mut leaves = Vec::new();
    printed(lua, v, &mut run.room, run.m.cfg.limits.nesting, &mut leaves)?;
    let is_text = |v: &LV| matches!(v, LV::String(_));
    for same in leaves.chunk_by(|a, b| is_text(a) && is_text(b)) {
        let pending = match &same[0] {
            v if is_text(v) => strings(same.iter().map(|v| text(lua, v)).collect::<R<_>>()?, run.span),
            v => match (token_of(v), lacks(v).and_then(Lacks::digits)) {
                (Some(t), _) => Pending::Tokens(vec![t]),
                (None, Some(natural)) => match strings(vec!["0".into()], run.span) {
                    Pending::Print(Print { lines, table, .. }) if table.is_none_or(|n| n < 0) => {
                        Pending::Number { natural, line: lines }
                    }
                    Pending::Tokens(t) if matches!(t[..], [Token { tok: Tok::Chr(_, Catcode::Other), .. }]) => {
                        Pending::Number { natural, line: false }
                    }
                    _ => Pending::Unknown,
                },
                (None, _) => Pending::Unknown,
            },
        };
        run.out.push(pending);
    }
    Ok(())
}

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

fn tex_tprint<'r, 'a>(run: &RefCell<Run<'r, 'a>>, lua: &State, args: MultiValue) -> R<MultiValue> {
    for v in args.iter() {
        let LV::Table(t) = v else { return Err(mlua::Error::runtime("table expected")) };
        print(run, lua, list(lua, t)?.into_iter().collect(), false)?;
    }
    ret(lua, ())
}

fn tex_write<'r, 'a>(run: &RefCell<Run<'r, 'a>>, lua: &State, args: MultiValue) -> R<MultiValue> {
    let chars = |strings: Vec<String>, span| Pending::Tokens(super::string_tokens(&strings.concat(), span));
    args.iter().try_for_each(|v| put(&mut run.borrow_mut(), lua, v, chars))?;
    ret(lua, ())
}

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

fn tex_index<'r, 'a>(run: &RefCell<Run<'r, 'a>>, lua: &State, args: MultiValue) -> R<MultiValue> {
    let key = text(lua, &arg(&args, 0))?;
    let mut run = run.borrow_mut();
    match key.as_str() {
        "inputlineno" => ret(lua, known(lua, run.m.input_line())?),
        "luatexversion" => ret(lua, run.m.release(crate::project::config::Engine::LuaTeX).version),
        _ => {
            use crate::engine::builtins::{Convert as C, Primitive};
            // LuaTeX looks a string up by the primitive's own name, whatever the control sequence means now.
            let named = crate::engine::builtins::primitive_names(run.m.out.plugins.engine).get(&key).copied();
            if let Some(Primitive::Convert(
                c @ (C::EtexRevision | C::EtexFullVersion | C::LuatexRevision | C::LuatexBanner),
            )) = named
            {
                let span = run.span;
                let text = run.m.convert(c, span);
                return match text.iter().all(|t| matches!(t.tok, Tok::Chr(..))) {
                    true => ret(lua, crate::engine::tex::lua_string(&text, &run.m.out.interner)),
                    false => ret(lua, marker(lua)?),
                };
            }
            let sym = run.m.intern_named(&key);
            match run.m.env.meaning(sym) {
                Meaning::Primitive(crate::engine::builtins::Primitive::IntegerParameter) => {
                    let v = run.m.int_parameter(&key);
                    number(lua, v, None)
                }
                _ => ret(lua, marker(lua)?),
            }
        }
    }
}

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
        "attribute" => Ok(RegKind::Attribute),
        _ => unknown(lua),
    }
}

fn register_get<'r, 'a>(run: &RefCell<Run<'r, 'a>>, lua: &State, args: MultiValue) -> R<MultiValue> {
    let kind = kind_of(lua, &arg(&args, 0))?;
    let mut run = run.borrow_mut();
    let sym = register(&mut run, lua, kind, &arg(&args, 1))?;
    let value = run.m.register_contents(sym, kind);
    let n = match kind {
        RegKind::Dimen => value.as_dimen(),
        _ => value.as_int(),
    };
    number(lua, n, value.num().map(|(_, num)| num))
}

fn register_set<'r, 'a>(run: &RefCell<Run<'r, 'a>>, lua: &State, args: MultiValue) -> R<MultiValue> {
    let kind = kind_of(lua, &arg(&args, 0))?;
    let global = matches!(arg(&args, 1), LV::Boolean(true));
    let mut run = run.borrow_mut();
    let span = run.span;
    let value = match (kind, arg(&args, 3)) {
        (RegKind::Toks, v @ LV::String(_)) => Value::Toks(super::string_tokens(&text(lua, &v)?, span).into()),
        (RegKind::Dimen, v @ (LV::Integer(_) | LV::Number(_))) => Value::Dimen(int(lua, &v)?),
        (RegKind::Count | RegKind::Attribute, v @ (LV::Integer(_) | LV::Number(_))) => Value::Int(int(lua, &v)?),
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

fn set_catcode<'r, 'a>(run: &RefCell<Run<'r, 'a>>, lua: &State, args: MultiValue) -> R<MultiValue> {
    let numbers: Vec<LV> = args.iter().filter(|v| !matches!(v, LV::String(_))).cloned().collect();
    let scope: Vec<_> = args.iter().filter_map(|v| v.as_string()).map(|s| s.to_string_lossy()).collect();
    let global = scope.iter().any(|s| s == "global");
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

fn set_space_code<'r, 'a>(run: &RefCell<Run<'r, 'a>>, lua: &State, args: MultiValue) -> R<MultiValue> {
    let (global, c, codes) = code_args(lua, args)?;
    let [code @ 0..=0x7fff] = codes[..] else { return unknown(lua) };
    let mut run = run.borrow_mut();
    let span = run.span;
    run.m.write_code(CodeTable::Space, c, Value::Int(code), global, span);
    ret(lua, ())
}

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

fn ini_version<'r, 'a>(run: &RefCell<Run<'r, 'a>>, lua: &State, _: MultiValue) -> R<MultiValue> {
    let run = run.borrow();
    ret(lua, run.m.out.format.is_none() || run.m.in_format())
}

fn shell_escape<'r, 'a>(run: &RefCell<Run<'r, 'a>>, lua: &State, _: MultiValue) -> R<MultiValue> {
    ret(lua, run.borrow().m.shell_escape().level())
}

fn filename<'r, 'a>(run: &RefCell<Run<'r, 'a>>, lua: &State, _: MultiValue) -> R<MultiValue> {
    let run = run.borrow();
    let Some(file) = run.m.input_file() else { return ret(lua, marker(lua)?) };
    let name = run.m.out.file_name(file);
    let relative = !(name.starts_with('/') || name.starts_with("./") || name.starts_with("../"));
    ret(lua, if relative { format!("./{name}") } else { name.to_string() })
}

const NAMES_JOB: &str = "callback.names_job";

/// Asked again by a repeated run ([`run_again`]), so that the state does not depend on the job's name.
fn names_job<'r, 'a>(run: &RefCell<Run<'r, 'a>>, lua: &State, args: MultiValue) -> R<MultiValue> {
    let (raw, shown) = job_names(run.borrow().m);
    ret(lua, names_as(&args, &raw, &shown))
}

fn job_names(m: &Machine) -> (String, String) {
    (crate::engine::source::recode(&m.job_name()).into_owned(), m.job_name_text())
}

fn names_as(args: &MultiValue, raw: &str, shown: &str) -> bool {
    let LV::Function(f) = arg(args, 0) else { return false };
    f.call::<LV>(raw).is_ok_and(|name| name.as_string().is_some_and(|name| name.as_bytes() == shown.as_bytes()))
}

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

fn safer_option<'r, 'a>(_: &RefCell<Run<'r, 'a>>, lua: &State, _: MultiValue) -> R<MultiValue> {
    ret(lua, 0)
}

fn kpse_used<'r, 'a>(_: &RefCell<Run<'r, 'a>>, lua: &State, _: MultiValue) -> R<MultiValue> {
    ret(lua, 1)
}

fn luatex_engine<'r, 'a>(run: &RefCell<Run<'r, 'a>>, lua: &State, _: MultiValue) -> R<MultiValue> {
    let engine = run.borrow().m.out.plugins.build_of_engine();
    ret(lua, known(lua, engine.map(crate::project::config::Engine::as_str))?)
}

fn release<'r, 'a>(run: &RefCell<Run<'r, 'a>>, lua: &State, _: MultiValue) -> R<MultiValue> {
    let release = run.borrow_mut().m.release(crate::project::config::Engine::LuaTeX);
    ret(lua, (known(lua, release.banner.clone())?, release.version, release.revision.clone(), release.development))
}

/// `at` as C's `strftime` writes it, for the conversions no locale changes; UTC behind a `!`.
fn dated(format: &str, at: time::OffsetDateTime) -> Option<String> {
    let (format, at) = match format.strip_prefix('!') {
        Some(rest) => (rest, at.to_offset(time::UtcOffset::UTC)),
        None => (format, at),
    };
    let format = format.replace("%F", "%Y-%m-%d").replace("%T", "%H:%M:%S").replace("%R", "%H:%M");
    let zone = at.offset().whole_minutes();
    let mut parts = format.split('%');
    let mut out = parts.next()?.to_string();
    for part in parts {
        out += &match part.chars().next()? {
            'Y' => at.year().to_string(),
            'y' => format!("{:02}", at.year().rem_euclid(100)),
            'm' => format!("{:02}", u8::from(at.month())),
            'd' => format!("{:02}", at.day()),
            'j' => format!("{:03}", at.ordinal()),
            'H' => format!("{:02}", at.hour()),
            'M' => format!("{:02}", at.minute()),
            'S' => format!("{:02}", at.second()),
            'z' => format!("{}{:02}{:02}", if zone < 0 { '-' } else { '+' }, zone.abs() / 60, zone.abs() % 60),
            _ => return None,
        };
        out += &part[1..];
    }
    Some(out)
}

fn os_date<'r, 'a>(run: &RefCell<Run<'r, 'a>>, lua: &State, args: MultiValue) -> R<MultiValue> {
    let format = args.front().map(|v| text(lua, v)).transpose()?.unwrap_or_default();
    if format.trim_start_matches('!').starts_with("*t") {
        let parts = lua.create_table()?;
        for name in ["year", "month", "day", "hour", "min", "sec", "wday", "yday"] {
            parts.raw_set(name, unknown_of(Lacks::Natural))?;
        }
        parts.raw_set("isdst", unknown_of(Lacks::Any))?;
        return ret(lua, parts);
    }
    if args.len() == 1 && format != "%z" {
        let mut run = run.borrow_mut();
        let span = run.span;
        let Some(date) = run.m.clock.and_then(|at| dated(&format, at)) else {
            return ret(lua, unknown_of(Lacks::Text));
        };
        run.m.clock_read(span);
        run.m.spoil_recording("its Lua reads the clock");
        return ret(lua, date);
    }
    if args.len() != 1 {
        return ret(lua, unknown_of(Lacks::Text));
    }
    run.borrow_mut().m.spoil_recording("its Lua reads the time zone");
    let Some(offset) = crate::project::overlay::zone() else { return unknown(lua) };
    let (h, m, _) = offset.as_hms();
    let sign = if offset.is_negative() { '-' } else { '+' };
    ret(lua, format!("{sign}{:02}{:02}", h.unsigned_abs(), m.unsigned_abs()))
}

fn creation_date<'r, 'a>(run: &RefCell<Run<'r, 'a>>, lua: &State, _: MultiValue) -> R<MultiValue> {
    let mut run = run.borrow_mut();
    let span = run.span;
    let date = run.m.creation_date(span);
    run.m.ambient_pin(std::slice::from_ref(&date));
    text_value(run.m, lua, &date)
}

fn random<'r, 'a>(run: &RefCell<Run<'r, 'a>>, lua: &State, _: MultiValue) -> R<MultiValue> {
    run.borrow_mut().m.spoil_recording("its Lua draws random numbers");
    ret(lua, ())
}

fn getenv<'r, 'a>(run: &RefCell<Run<'r, 'a>>, lua: &State, args: MultiValue) -> R<MultiValue> {
    let name = text(lua, &arg(&args, 0))?;
    if let Some(value) = run.borrow().m.cfg.lua.given(&name) {
        return ret(lua, (!value.is_empty()).then(|| value.to_string()));
    }
    if !run.borrow().m.cfg.lua.shows(&name) {
        return ret(lua, unknown_of(if name == "PATH" { Lacks::PathText } else { Lacks::Any }));
    }
    run.borrow_mut().m.spoil_recording("its Lua reads the environment");
    ret(lua, crate::project::overlay::variable(&name))
}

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

const UNNAMED: char = '…';

pub const UNREAD: [&str; 2] = ["callback", "socket"];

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
    let what = match arg(args, 1) {
        LV::Table(t) => list(lua, &t)
            .map_or_else(|_| UNNAMED.to_string(), |words| words.iter().map(&word).collect::<Vec<_>>().join(" ")),
        v => word(&v),
    };
    let span = called_at(run, lua);
    let certain = run.at.is_none() && run.m.exact();
    let context = crate::analysis::observe::OccContext { certain, ..run.m.occurrence_context() };
    run.m.occurrence_in(kind, what.clone(), Some(how.clone()), span, &context);
    Some((how, what, span))
}

fn program<'r, 'a>(run: &RefCell<Run<'r, 'a>>, lua: &State, args: MultiValue) -> R<MultiValue> {
    let mut run = run.borrow_mut();
    if let Some((_, command, _)) = deed(&mut run, lua, "satex.program", &args) {
        run.m.run_shell(&command);
    }
    ret(lua, ())
}

fn note<'r, 'a>(run: &RefCell<Run<'r, 'a>>, lua: &State, args: MultiValue) -> R<MultiValue> {
    deed(&mut run.borrow_mut(), lua, "satex.note", &args);
    ret(lua, ())
}

fn typesets<'r, 'a>(run: &RefCell<Run<'r, 'a>>, lua: &State, args: MultiValue) -> R<MultiValue> {
    let LV::Function(f) = arg(&args, 0) else { return ret(lua, ()) };
    let Some(origin) = origin_of(lua, f) else { return ret(lua, ()) };
    let mut run = run.borrow_mut();
    let (span, by) = (run.span, run.m.intern("callback.register"));
    super::may_have_run(run.m, by, &Code::Function(&origin), span);
    ret(lua, ())
}

/// A callback satex does not run and goes on without.
fn unheard<'r, 'a>(run: &RefCell<Run<'r, 'a>>, lua: &State, args: MultiValue) -> R<MultiValue> {
    let name = text(lua, &arg(&args, 0))?;
    let changed = if name == "define_font" { "a font loaded" } else { "a line read" };
    let message = format!("the callback `{name}` is not run: {changed} from here on may be another one");
    let mut run = run.borrow_mut();
    let (span, by) = (run.span, run.m.intern("callback.register"));
    run.m.note_gap_with(crate::analysis::facts::Code::LuaOutput, by, span, message);
    ret(lua, ())
}

fn chdir<'r, 'a>(run: &RefCell<Run<'r, 'a>>, lua: &State, _: MultiValue) -> R<MultiValue> {
    let mut run = run.borrow_mut();
    let (span, by) = (run.span, run.m.intern("lfs.chdir"));
    run.m.change_directory(by, span);
    ret(lua, ())
}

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

/// `font.define`: the next number, for a font nothing is known of.
fn new_font<'r, 'a>(run: &RefCell<Run<'r, 'a>>, lua: &State, _: MultiValue) -> R<MultiValue> {
    let order = run.borrow_mut().m.unknown_font();
    ret(lua, known(lua, order)?)
}

/// `node.write` of a node the program made: an item of any size, and a whatsit may run Lua when its page is shipped.
fn append<'r, 'a>(run: &RefCell<Run<'r, 'a>>, lua: &State, args: MultiValue) -> R<MultiValue> {
    let mut run = run.borrow_mut();
    let (span, by) = (run.span, run.m.intern("node.write"));
    run.m.adds_anything();
    if matches!(arg(&args, 0), LV::Boolean(true)) {
        run.m.defer(Whatsit::Lua { code: LateLua::Function(None), by, span });
    }
    ret(lua, ())
}

/// The mode's name in `tex.getmodevalues` and whether it is an inner one.
fn mode<'r, 'a>(run: &RefCell<Run<'r, 'a>>, lua: &State, _: MultiValue) -> R<MultiValue> {
    use crate::engine::mode::Modes;
    let mode = run.borrow().m.mode;
    let kinds = [
        (Modes::ANY_VERTICAL, Modes::INTERNAL_VERTICAL, "vertical"),
        (Modes::ANY_HORIZONTAL, Modes::RESTRICTED_HORIZONTAL, "horizontal"),
        (Modes::ANY_MATH, Modes::MATH, "math"),
    ];
    match kinds.iter().find(|(any, ..)| mode.is_known() && mode.meets(*any)) {
        Some(&(_, inner, name)) => ret(lua, (name, mode == inner)),
        None => ret(lua, marker(lua)?),
    }
}

/// Whether the box register is void.
fn void<'r, 'a>(run: &RefCell<Run<'r, 'a>>, lua: &State, args: MultiValue) -> R<MultiValue> {
    use crate::engine::mode::BoxState;
    let n = int(lua, &arg(&args, 0))?;
    let state = run.borrow_mut().m.box_state(n);
    value(lua, (state != BoxState::Unknown).then_some(state == BoxState::Void))
}

/// `tex.forcehmode`: `new_graf` in vertical mode, else nothing.
fn force_hmode<'r, 'a>(run: &RefCell<Run<'r, 'a>>, lua: &State, args: MultiValue) -> R<MultiValue> {
    use crate::engine::mode::Modes;
    let mut run = run.borrow_mut();
    if !run.m.mode.is_known() {
        return unknown(lua);
    }
    if run.m.mode.within(Modes::ANY_VERTICAL) {
        let span = run.span;
        run.m.new_graf(span, matches!(arg(&args, 0), LV::Boolean(true)));
    }
    ret(lua, ())
}

fn current_font<'r, 'a>(run: &RefCell<Run<'r, 'a>>, lua: &State, _: MultiValue) -> R<MultiValue> {
    let m = &mut run.borrow_mut().m;
    let id = m.current_font().and_then(|font| m.font_order(font));
    value(lua, id)
}

fn font_provides<'r, 'a>(run: &RefCell<Run<'r, 'a>>, lua: &State, args: MultiValue) -> R<MultiValue> {
    let id = int(lua, &arg(&args, 0))?;
    let asked: Vec<String> = args.iter().skip(1).map(|v| text(lua, v)).collect::<R<_>>()?;
    let answer = run.borrow_mut().m.font_provides(id, &asked);
    ret(lua, known(lua, answer)?)
}

fn font_has_glyph<'r, 'a>(run: &RefCell<Run<'r, 'a>>, lua: &State, args: MultiValue) -> R<MultiValue> {
    let (id, c) = (int(lua, &arg(&args, 0))?, int(lua, &arg(&args, 1))?);
    let answer = run.borrow_mut().m.font_has_glyph(id, c);
    ret(lua, known(lua, answer)?)
}

fn font_slot_of_name<'r, 'a>(run: &RefCell<Run<'r, 'a>>, lua: &State, args: MultiValue) -> R<MultiValue> {
    let (id, name) = (int(lua, &arg(&args, 0))?, text(lua, &arg(&args, 1))?);
    let slot = known(lua, run.borrow_mut().m.font_slot_of_name(id, &name))?;
    ret(lua, slot.map_or(LV::Boolean(false), |slot| LV::Integer(slot.into())))
}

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
    let there = {
        let home = run.m.resolver_mut().distribution().at_home(&name);
        crate::project::paths::dir_of(&home.unwrap_or_else(|| run.m.base().join(path))).is_dir()
    };
    ret(lua, !hidden && !up && there)
}

pub(super) fn late(m: &mut Machine, code: &str, span: Span) {
    if !m.cfg.lua.run {
        return;
    }
    let memory = (m.cfg.limits.memory.as_u64() / 4).min(m.cfg.lua.memory.as_u64());
    let Ok(lua) = new_state(memory, m.cfg.lua.steps, m.out.plugins.runs_luajit(), Rc::default()) else { return };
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

fn installed_loader(m: &mut Machine) -> std::sync::Arc<super::loader::Loader> {
    let base = m.base().to_path_buf();
    let path = m.resolver_mut().resolve("luaotfload-main", LoadKind::Lua, &base);
    let cache = crate::caches::format::enabled_cache_dir(&m.cfg);
    path.as_deref()
        .and_then(std::path::Path::parent)
        .map(|dir| super::loader::Loader::installed(dir, cache.as_deref()))
        .unwrap_or_default()
}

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

fn loader_added<'r, 'a>(run: &RefCell<Run<'r, 'a>>, lua: &State, args: MultiValue) -> R<MultiValue> {
    let name = text(lua, &arg(&args, 0))?;
    ret(lua, installed_loader(run.borrow_mut().m).description(&name).map(String::from))
}

fn loader_callbacks<'r, 'a>(run: &RefCell<Run<'r, 'a>>, lua: &State, _: MultiValue) -> R<MultiValue> {
    let loader = installed_loader(run.borrow_mut().m);
    let named = loader.callbacks.iter().flat_map(|(name, kind)| [name.as_str(), kind.as_str()]);
    named.map(|text| text.into_lua(lua)).collect()
}

fn find_file<'r, 'a>(run: &RefCell<Run<'r, 'a>>, lua: &State, args: MultiValue) -> R<MultiValue> {
    let name = text(lua, &arg(&args, 0))?;
    let format = match arg(&args, 1) {
        LV::Nil | LV::Boolean(_) | LV::Integer(_) => "tex".to_string(),
        format => text(lua, &format)?,
    };
    let kind = match format.as_str() {
        "lua" => LoadKind::Lua,
        "tfm" => LoadKind::Font,
        fonts if fonts.ends_with(" fonts") => LoadKind::Font,
        _ => LoadKind::Input,
    };
    let mut run = run.borrow_mut();
    if let Some((whole, _)) = run.m.written_entry(&name) {
        return ret(lua, crate::engine::source::as_written(&whole).into_owned());
    }
    let base = run.m.base().to_path_buf();
    let path = match kind {
        LoadKind::Lua | LoadKind::Font => {
            let found = run.m.resolver_mut().resolve(&name, kind, &base);
            if found.as_ref().is_some_and(|path| run.m.elsewhere(path)) {
                return unknown(lua);
            }
            found
        }
        _ => known(lua, run.m.find_input(&name))?,
    };
    let path = match path {
        None if format == HEADER => {
            let made = run.m.resolver_mut().distribution().find(Format::Header, &name);
            made.or_else(|| run.m.resolver_mut().resolve(&name, LoadKind::Font, &base))
        }
        None if format == CMAP => run.m.resolver_mut().distribution().find(Format::Cmap, &name),
        // Another format has folders of its own.
        None if kind == LoadKind::Input && format != "tex" => return ret(lua, marker(lua)?),
        path => path,
    };
    ret(lua, path.map(|p| p.strip_prefix(&base).unwrap_or(&p).display().to_string()))
}

/// The settings of the installation, not the environment: any other name is unknown.
fn var_value<'r, 'a>(run: &RefCell<Run<'r, 'a>>, lua: &State, args: MultiValue) -> R<MultiValue> {
    let name = text(lua, &arg(&args, 0))?;
    let m = &mut *run.borrow_mut().m;
    if !m.assumes("assume_environment", |a| a.assume_environment) {
        return ret(lua, marker(lua)?);
    }
    m.spoil_recording("its Lua reads kpathsea's settings");
    let program = m.out.plugins.engine.program();
    match m.resolver_mut().distribution().variable(&name, program) {
        Some(value) => ret(lua, value),
        None => ret(lua, marker(lua)?),
    }
}

/// `name`, with the home folder of a tree's path that `kpse.var_value` gave.
fn named(run: &RefCell<Run>, lua: &State, v: &LV) -> R<String> {
    let name = text(lua, v)?;
    let home = run.borrow_mut().m.resolver_mut().distribution().at_home(&name);
    Ok(home.map_or(name, |path| path.display().to_string()))
}

fn attributes<'r, 'a>(run: &RefCell<Run<'r, 'a>>, lua: &State, args: MultiValue) -> R<MultiValue> {
    let name = named(run, lua, &arg(&args, 0))?;
    let written = run.borrow().m.written_entry(&name);
    let (size, mode, time) = match written {
        Some((whole, text)) if whole == name.strip_prefix("./").unwrap_or(&name) => {
            (text.and_then(|t| i64::try_from(crate::engine::source::as_written(&t).len()).ok()), "file", None)
        }
        None if run.borrow().m.written_text(&name).is_some() => return unknown(lua),
        _ => {
            let path = run.borrow().m.base().join(&name);
            let held = crate::project::overlay::len(&path);
            let meta = (!crate::project::overlay::holds(&path)).then(|| std::fs::metadata(&path).ok()).flatten();
            if held.is_none() && meta.is_none() {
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

fn md5_sum<'r, 'a>(_: &RefCell<Run<'r, 'a>>, lua: &State, args: MultiValue) -> R<MultiValue> {
    let LV::String(text) = arg(&args, 0) else { return unknown(lua) };
    ret(lua, lua.create_string(<md5::Md5 as md5::Digest>::digest(text.as_bytes()))?)
}

fn read_file<'r, 'a>(run: &RefCell<Run<'r, 'a>>, lua: &State, args: MultiValue) -> R<MultiValue> {
    let name = named(run, lua, &arg(&args, 0))?;
    let mut run = run.borrow_mut();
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
            .filter(|found| found.canonicalize().ok() == given.canonicalize().ok())
            .or_else(|| {
                // As the file system reads the path, so `..` leads out of no tree.
                let at = given.canonicalize().ok().filter(|at| at.is_file())?;
                let mut roots = run.m.out.distribution.roots.iter().filter_map(|root| root.canonicalize().ok());
                roots.any(|root| at.starts_with(root)).then(|| given.to_path_buf())
            }),
        _ => known(lua, run.m.find_input(&name))?,
    };
    let Some(path) = path else {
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
    // Lua manual § 7
    let source = match source.find('\n') {
        Some(end) if source.starts_with('#') => &source[end..],
        None if source.starts_with('#') => "",
        _ => &source,
    };
    lua.load(source).set_name(format!("@{name}")).set_mode(ChunkMode::Text).into_function()
}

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

const PRELUDE: &str = include_str!("prelude.lua");
