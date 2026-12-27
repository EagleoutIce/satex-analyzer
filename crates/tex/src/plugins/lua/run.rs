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

use mlua::chunk::ChunkMode;
use mlua::{Lua as State, LuaOptions, StdLib};

// SAFETY: the signature of vendor/lua/ldebug.c
unsafe extern "C-unwind" {
    /// `limit(units, until)`: the work the next run may do and the Unix second it ends at, 0 for none; returns what the
    /// last run had left, negative where it was stopped (`satex_spend`).
    fn satex_limit(state: *mut mlua::ffi::lua_State) -> std::ffi::c_int;
}

pub type R<T> = mlua::Result<T>;

pub const LIMIT: &str = "satex.limit";

/// Lua instructions, or as much work of a library function, one step of `limits.steps` pays for.
pub const UNITS_A_STEP: u64 = 1000;

/// `lua:` in `satex.yaml`: whether and how far `\directlua` code runs.
#[derive(Clone, Debug, serde::Deserialize, serde::Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct LuaConfig {
    /// Run the code. Off, every run's result is unknown.
    pub run: bool,
    /// Steps one run may take at most, whatever `limits.steps` leaves.
    #[serde(serialize_with = "crate::project::config::bound")]
    pub steps: u64,
    /// The state's memory, at most a quarter of `limits.memory`. A file
    /// read is at most a quarter of it.
    #[serde(serialize_with = "crate::project::config::size_or_none")]
    pub memory: bytesize::ByteSize,
    /// How deep runs nest (Lua scanning TeX that runs Lua).
    #[serde(serialize_with = "crate::project::config::bound")]
    pub depth: usize,
    /// Files one run may have entered at a time.
    #[serde(serialize_with = "crate::project::config::bound")]
    pub modules: usize,
    /// Runs one piece of code gets at most, one per outcome of its tests of unknown values.
    #[serde(serialize_with = "crate::project::config::bound")]
    pub outcomes: usize,
    /// The environment variables `os.getenv` answers, `*` at the end for any rest. Another one's value is unknown:
    /// what the code prints ends in reports others may read.
    #[serde(serialize_with = "crate::project::config::user_only")]
    pub environment: Vec<String>,
}

impl LuaConfig {
    /// Whether Lua may see the environment variable `name`.
    pub fn shows(&self, name: &str) -> bool {
        self.environment.iter().any(|n| n.strip_suffix('*').map_or(n == name, |head| name.starts_with(head)))
    }
}

impl Default for LuaConfig {
    fn default() -> LuaConfig {
        LuaConfig {
            run: true,
            steps: 200_000,
            memory: bytesize::ByteSize::mib(256),
            depth: 16,
            modules: 8,
            outcomes: 8,
            // luaotfload asks for its own while every LuaLaTeX kernel is built
            environment: [
                "TEX*",
                "LUAOTFLOAD_*",
                "SOURCE_DATE_EPOCH",
                "FORCE_SOURCE_DATE",
                "OSFONTDIR",
                "LANG",
                "LC_*",
            ]
            .map(String::from)
            .into(),
        }
    }
}

/// A state with `libs` beside `string`, `table` and `math`, held to `memory` bytes and [`limit`]ed: every Lua satex
/// runs, a document's as a build file's, runs in one.
pub fn bounded(libs: StdLib, memory: u64, steps: u64, seconds: u64) -> R<State> {
    let lua = State::new_with(StdLib::STRING | StdLib::TABLE | StdLib::MATH | libs, LuaOptions::new())?;
    lua.set_memory_limit(usize::try_from(memory).unwrap_or(usize::MAX))?;
    // SAFETY: `satex_limit` is a `lua_CFunction` of this state's Lua (vendor/lua/ldebug.c).
    lua.set_named_registry_value(LIMIT, unsafe { lua.create_c_function(satex_limit) }?)?;
    limit(&lua, steps, seconds)?;
    Ok(lua)
}

/// The function that makes a read-only file handle of a text; `unknown` is what it calls for the rest.
pub fn file_of(lua: &State, unknown: &mlua::Function) -> R<mlua::Function> {
    lua.load(include_str!("file.lua")).set_name("=satex").set_mode(ChunkMode::Text).call(unknown)
}

/// Gives the next run `steps` and `seconds` (0: no end). Returns the steps the last one had left, negative where a limit
/// stopped it, and whether it ran out of memory, caught by a `pcall` or not.
pub fn limit(lua: &State, steps: u64, seconds: u64) -> R<(i64, bool)> {
    let units = i64::try_from(steps.saturating_mul(UNITS_A_STEP)).unwrap_or(i64::MAX);
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |t| t.as_secs());
    // The clock counts whole seconds: one more, so none is cut short.
    let until = if seconds == 0 { 0 } else { i64::try_from(now.saturating_add(seconds) + 1).unwrap_or(i64::MAX) };
    let (left, full) = lua.named_registry_value::<mlua::Function>(LIMIT)?.call::<(i64, bool)>((units, until))?;
    // A step begun is not used up.
    let left = if left < 0 { -1 } else { left.saturating_add(UNITS_A_STEP as i64 - 1) / UNITS_A_STEP as i64 };
    Ok((left, full))
}
