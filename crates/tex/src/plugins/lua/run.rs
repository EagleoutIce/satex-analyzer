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
    fn satex_limit(state: *mut mlua::ffi::lua_State) -> std::ffi::c_int;
}

pub type R<T> = mlua::Result<T>;

pub const LIMIT: &str = "satex.limit";

pub const UNITS_A_STEP: u64 = 1000;

#[derive(Clone, Debug, serde::Deserialize, serde::Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct LuaConfig {
    pub run: bool,
    #[serde(serialize_with = "crate::project::config::bound")]
    pub steps: u64,
    #[serde(serialize_with = "crate::project::config::size_or_none")]
    pub memory: bytesize::ByteSize,
    #[serde(serialize_with = "crate::project::config::bound")]
    pub depth: usize,
    #[serde(serialize_with = "crate::project::config::bound")]
    pub modules: usize,
    #[serde(serialize_with = "crate::project::config::bound")]
    pub outcomes: usize,
    /// The environment variables `os.getenv` answers, `*` at the end for any rest. Another one's value is unknown:
    /// what the code prints ends in reports others may read. `NAME=value` answers that value without a look at the
    /// environment, `NAME=` that it is not set.
    #[serde(serialize_with = "crate::project::config::user_only")]
    pub environment: Vec<String>,
}

impl LuaConfig {
    pub fn shows(&self, name: &str) -> bool {
        self.environment.iter().any(|entry| matches(entry, name))
    }

    /// The value an entry `NAME=value` gives instead of the environment's.
    pub fn given(&self, name: &str) -> Option<&str> {
        let entries = self.environment.iter().filter_map(|entry| entry.split_once('='));
        entries.into_iter().find(|(entry, _)| matches(entry, name)).map(|(_, value)| value)
    }
}

fn matches(entry: &str, name: &str) -> bool {
    entry.strip_suffix('*').map_or(entry == name, |head| name.starts_with(head))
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
            environment: [
                "TEX*",
                "LUAOTFLOAD_*",
                "SOURCE_DATE_EPOCH",
                "FORCE_SOURCE_DATE",
                "OSFONTDIR",
                "LANG",
                "LC_*",
                "MTX_*=",
            ]
            .map(String::from)
            .into(),
        }
    }
}

pub fn bounded(libs: StdLib, memory: u64, steps: u64, seconds: u64) -> R<State> {
    let lua = State::new_with(StdLib::STRING | StdLib::TABLE | StdLib::MATH | libs, LuaOptions::new())?;
    lua.set_memory_limit(usize::try_from(memory).unwrap_or(usize::MAX))?;
    // SAFETY: `satex_limit` is a `lua_CFunction` of this state's Lua (vendor/lua/ldebug.c).
    lua.set_named_registry_value(LIMIT, unsafe { lua.create_c_function(satex_limit) }?)?;
    limit(&lua, steps, seconds)?;
    Ok(lua)
}

pub fn file_of(lua: &State, unknown: &mlua::Function) -> R<mlua::Function> {
    lua.load(include_str!("file.lua")).set_name("=satex").set_mode(ChunkMode::Text).call(unknown)
}

pub fn limit(lua: &State, steps: u64, seconds: u64) -> R<(i64, bool)> {
    let units = i64::try_from(steps.saturating_mul(UNITS_A_STEP)).unwrap_or(i64::MAX);
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |t| t.as_secs());
    // The clock counts whole seconds: one more, so none is cut short.
    let until = if seconds == 0 { 0 } else { i64::try_from(now.saturating_add(seconds) + 1).unwrap_or(i64::MAX) };
    let (left, full) = lua.named_registry_value::<mlua::Function>(LIMIT)?.call::<(i64, bool)>((units, until))?;
    let left = if left < 0 { -1 } else { left.saturating_add(UNITS_A_STEP as i64 - 1) / UNITS_A_STEP as i64 };
    Ok((left, full))
}
