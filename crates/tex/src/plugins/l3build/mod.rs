//! l3build: the LaTeX Project's build system, configured by a `build.lua` beside the sources
//! (manual: `texdoc l3build`). satex runs the Lua in a state of its own ([`run::bounded`]) that has no way out:
//! it cannot write, run programs or load code, reads the bundle's files only, sees only the environment variables
//! `lua.environment` names, and ends after `l3build.seconds`. Past that time only the plain assignments are read.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use super::lua::run;
use crate::project::config::Engine;

pub const FILE: &str = "build.lua";

/// A variable of the configuration: l3build's are strings or lists of them.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Var {
    Str(String),
    List(Vec<String>),
}

/// What a `build.lua` configures, and how satex learned it.
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct L3build {
    pub path: PathBuf,
    pub root: PathBuf,
    /// `run`, `run, then read` when the run stopped early, or `read`.
    #[serde(with = "crate::fixed::leaked")]
    pub how: crate::fixed::Str,
    pub vars: BTreeMap<String, Var>,
    /// Why the run stopped, when it did.
    pub error: Option<String>,
    /// The test file patterns and whether tests are analyzed (`l3build:` in `satex.yaml`).
    pub tests: Vec<String>,
    pub checks: bool,
}

/// The variables a run reports (l3build manual, "Variables"): which module,
/// where its files are, which engines check and typeset it.
const REPORTED: [&str; 7] =
    ["module", "sourcefiledir", "supportdir", "testfiledir", "checkengines", "stdengine", "typesetexe"];

/// Runs `build.lua` in a table whose unknown globals are a stub that absorbs every index, call and
/// concatenation, so configuration written against l3build's functions (`options`, `uploadconfig`,
/// `target_list`) still assigns its variables. Then `l3build-variables.lua` fills in the rest, as
/// `l3build.lua` does after `dofile("build.lua")`. Returns why the file stopped, and every string or
/// list-of-strings global with whether `build.lua` set it.
const EVALUATOR: &str = include_str!("evaluate.lua");

impl L3build {
    /// The configuration of the bundle `dir` belongs to: the `build.lua` in it or the nearest
    /// directory above, within the repository. l3build runs from the bundle's main directory while
    /// its tests and documentation sit below it.
    pub fn read(dir: &Path, settings: &crate::project::config::L3buildConfig) -> Option<L3build> {
        let settings = settings.clone();
        if !settings.enabled {
            return None;
        }
        let dir = std::fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
        let home = crate::project::paths::home_dir();
        let mut found = None;
        // Never above the repository, the home directory, or a directory another user owns: such a
        // build file is no part of this bundle.
        for ancestor in dir.ancestors().take_while(|a| Some(*a) != home.as_deref() && owned_alike(&dir, a)) {
            if let Some(name) = settings.files.iter().find(|f| ancestor.join(f).is_file()) {
                found = Some((ancestor, name.as_str()));
                break;
            }
            if ancestor.join(".git").exists() {
                break;
            }
        }
        let (root, name) = found?;
        let path = root.join(name);
        let text = crate::util::read_to_string(&path).ok()?;
        let defaults = defaults_file();
        let mut config = L3build {
            path: path.clone(),
            root: root.to_path_buf(),
            tests: settings.tests.clone(),
            checks: settings.checks,
            ..L3build::default()
        };
        let written = assignments(&text, &BTreeMap::new());
        match evaluate(root, name, &text, defaults.as_deref(), settings.seconds) {
            Some((vars, error)) => {
                config.how = if error.is_some() { "run, then read" } else { "run" };
                config.vars = vars.iter().map(|(k, (v, _))| (k.clone(), v.clone())).collect();
                // What the run did not reach is read from the file itself.
                if let Some(error) = &error {
                    crate::project::config::warn(format!(
                        "satex: {}: {error}: only what it assigns before is used",
                        path.display()
                    ));
                    for (key, value) in written {
                        if !vars.get(&key).is_some_and(|(_, set)| *set) {
                            config.vars.insert(key, value);
                        }
                    }
                }
                config.error = error;
            }
            None => {
                config.how = "read";
                let base = defaults
                    .and_then(|file| crate::util::read_to_string(&file).ok())
                    .map(|text| assignments(&text, &written))
                    .unwrap_or_default();
                config.vars = base;
                config.vars.extend(written);
            }
        }
        // `l3build --config` files, then the settings that override the bundle's.
        for file in &settings.config {
            if let Some(Ok(text)) = inside(root, file).map(|f| crate::util::read_to_string(&f)) {
                let read = assignments(&text, &config.vars);
                config.vars.extend(read);
            }
        }
        if let Some(module) = settings.module {
            config.vars.insert("module".into(), Var::Str(module));
        }
        if !settings.engines.is_empty() {
            config.vars.insert("checkengines".into(), Var::List(settings.engines));
        }
        Some(config)
    }

    pub fn string(&self, key: &str) -> Option<&str> {
        match self.vars.get(key)? {
            Var::Str(s) => Some(s),
            Var::List(_) => None,
        }
    }

    pub fn list(&self, key: &str) -> Vec<String> {
        match self.vars.get(key) {
            Some(Var::List(items)) => items.clone(),
            Some(Var::Str(s)) => vec![s.clone()],
            None => Vec::new(),
        }
    }

    /// A directory variable, relative to where `build.lua` is.
    pub fn dir(&self, key: &str) -> PathBuf {
        let value = self.string(key).unwrap_or(".");
        let joined = self.root.join(value);
        normalize(&joined)
    }

    /// Where the files under development are: the source and support directories, and every
    /// directory a `sourcefiles` pattern reaches into (l3build copies them flat into one directory
    /// before it runs TeX).
    pub fn search_paths(&self) -> Vec<PathBuf> {
        let source = self.dir("sourcefiledir");
        let mut out = vec![source.clone()];
        for key in ["supportdir", "testsuppdir"] {
            let dir = self.dir(key);
            if dir.is_dir() && !out.contains(&dir) {
                out.push(dir);
            }
        }
        for file in self.files("sourcefiledir", "sourcefiles") {
            if let Some(dir) = file.parent().map(Path::to_path_buf)
                && !out.contains(&dir)
            {
                out.push(dir);
            }
        }
        out
    }

    /// The files a pattern list selects inside a directory variable.
    pub fn files(&self, dir: &str, patterns: &str) -> Vec<PathBuf> {
        self.select(dir, &self.list(patterns))
    }

    fn select(&self, dir: &str, patterns: &[String]) -> Vec<PathBuf> {
        let base = self.dir(dir);
        let mut out: Vec<PathBuf> = (patterns.iter())
            .filter_map(|p| base.join(p).to_str().map(crate::project::paths::glob))
            .flatten()
            .filter(|path| path.is_file())
            .collect();
        out.sort();
        out.dedup();
        out
    }

    /// The batch files unpacking runs (`unpackfiles`): a load of a file one writes reads what it writes.
    pub fn batches(&self) -> Vec<PathBuf> {
        self.files("sourcefiledir", "unpackfiles")
    }

    /// The documents l3build typesets: `typesetfiles`, looked for in the
    /// documentation and source directories.
    pub fn documents(&self) -> Vec<PathBuf> {
        let mut out = self.files("docfiledir", "typesetfiles");
        for path in self.files("sourcefiledir", "typesetfiles") {
            if !out.contains(&path) {
                out.push(path);
            }
        }
        out
    }

    /// The files it installs: what the package is to its users.
    pub fn library(&self) -> Vec<PathBuf> {
        self.files("sourcefiledir", "installfiles")
    }

    /// The regression tests: the files `l3build.tests` selects in `testfiledir`
    /// (l3build manual, "Regression testing").
    pub fn tests(&self) -> Vec<PathBuf> {
        self.select("testfiledir", &self.tests)
    }

    /// The engines `l3build check` runs every test with.
    pub fn check_engines(&self) -> Vec<Engine> {
        self.list("checkengines").iter().filter_map(|name| Engine::from_program(name)).collect()
    }

    /// The engine a file is run with: `typesetexe` for a document l3build
    /// typesets, `stdengine` for a test or anything else it checks.
    pub fn engine_for(&self, file: Option<&Path>) -> Option<Engine> {
        let file = file.map(normalize);
        let typeset = file.as_ref().is_some_and(|file| self.documents().contains(file));
        let program = match typeset {
            true => self.string("typesetexe")?.to_string(),
            false => {
                self.string("stdengine").map(str::to_string).or_else(|| self.list("checkengines").into_iter().next())?
            }
        };
        Engine::from_program(program.split_whitespace().next()?)
    }

    /// The settings shown for the build file.
    pub fn settings(&self) -> Vec<(String, String)> {
        let mut out = vec![("evaluated".to_string(), self.how.to_string())];
        for key in REPORTED {
            let value = match self.vars.get(key) {
                Some(Var::Str(s)) => s.clone(),
                Some(Var::List(items)) => items.join(" "),
                None => continue,
            };
            out.push((key.to_string(), value));
        }
        out
    }
}

fn normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir if out.file_name().is_some() => {
                out.pop();
            }
            part => out.push(part),
        }
    }
    out
}

/// l3build's own defaults, where the installation keeps them.  The locator
/// comes from the provider, since MiKTeX's is `miktex-kpsewhich`.
fn defaults_file() -> Option<PathBuf> {
    let locator = super::Provider::kpsewhich_of(None)?;
    let output = std::process::Command::new(locator).arg("l3build-variables.lua").output().ok()?;
    let path = String::from_utf8(output.stdout).ok()?.trim().to_string();
    (!path.is_empty()).then(|| PathBuf::from(path))
}

type Evaluated = (BTreeMap<String, (Var, bool)>, Option<String>);

/// Whether `a` has the owner `dir` has.
fn owned_alike(dir: &Path, a: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let owner = |p: &Path| std::fs::metadata(p).map(|m| m.uid()).ok();
        owner(dir).is_some() && owner(dir) == owner(a)
    }
    #[cfg(not(unix))]
    {
        let _ = (dir, a);
        true
    }
}

/// The file `name` of the bundle at `root`, links followed: `None` outside it.
fn inside(root: &Path, name: &str) -> Option<PathBuf> {
    let path = std::fs::canonicalize(root.join(name)).ok()?;
    path.starts_with(std::fs::canonicalize(root).ok()?).then_some(path)
}

/// What `build`, whose text is `source`, sets when run for at most `seconds` (0: no limit). `None` when it did
/// not run to its end: a file stopped once is not run again by this process until it changes.
fn evaluate(root: &Path, build: &str, source: &str, defaults: Option<&Path>, seconds: u32) -> Option<Evaluated> {
    type Stopped = std::collections::HashSet<(PathBuf, Option<std::time::SystemTime>)>;
    static STOPPED: std::sync::Mutex<Option<Stopped>> = std::sync::Mutex::new(None);
    // the script reads what it wants, unlogged
    crate::util::seen::note(crate::util::seen::OPEN);
    let path = root.join(build);
    let state = (path.clone(), std::fs::metadata(&path).and_then(|m| m.modified()).ok());
    if crate::util::lock(&STOPPED).get_or_insert_default().contains(&state) {
        return None;
    }
    let lua_settings = run::LuaConfig::default();
    let most = crate::analysis::budget::limit().map_or(u64::MAX, |all| all / 4);
    let memory = lua_settings.memory.as_u64().min(most);
    let lua = run::bounded(mlua::StdLib::OS, memory, u64::MAX, seconds.into()).ok()?;
    let defaults = defaults.and_then(|p| crate::util::read_to_string(p).ok());
    let ran = run_in(&lua, root, build, source, defaults, lua_settings);
    let (left, full) = run::limit(&lua, 0, 0).ok()?;
    if left < 0 {
        crate::util::lock(&STOPPED).get_or_insert_default().insert(state);
        crate::project::config::warn(format!(
            "satex: {}: not finished after {seconds} s (`l3build.seconds`) and stopped: only its plain assignments are read",
            path.display()
        ));
        return None;
    }
    let said = |e: &mlua::Error| {
        let why = e.to_string().replace(char::is_control, " ");
        crate::project::config::warn(format!("satex: {}: {why}: only its plain assignments are read", path.display()));
    };
    // a `pcall` may have caught it: what ran on is no result
    let ran = if full { Err(mlua::Error::MemoryError("not enough memory".into())) } else { ran };
    ran.inspect_err(said).ok()
}

fn run_in(
    lua: &mlua::Lua,
    root: &Path,
    build: &str,
    source: &str,
    defaults: Option<String>,
    settings: run::LuaConfig,
) -> mlua::Result<Evaluated> {
    let refused = lua.create_function(|_, ()| -> mlua::Result<()> { Err(mlua::Error::runtime("not supported")) })?;
    let found = {
        let (root, build) = (root.to_path_buf(), root.join(build));
        move |name: &str| {
            let file = inside(&root, name);
            if file.is_none() && root.join(name).exists() {
                crate::project::config::warn(format!(
                    "satex: {}: {name:?} is outside the bundle and not read",
                    build.display()
                ));
            }
            file
        }
    };
    let host = lua.create_table()?;
    host.set("file_of", run::file_of(lua, &refused)?)?;
    let at = found.clone();
    host.set(
        "read",
        lua.create_function(move |lua, name: String| {
            let bytes = at(&name).and_then(|file| crate::util::read(&file).ok());
            bytes.map(|bytes| lua.create_string(bytes)).transpose()
        })?,
    )?;
    let at = found.clone();
    host.set(
        "stat",
        lua.create_function(move |lua, name: String| {
            let Some(meta) = at(&name).and_then(|file| std::fs::metadata(file).ok()) else { return Ok(None) };
            let table = lua.create_table()?;
            table.set("mode", if meta.is_dir() { "directory" } else { "file" })?;
            table.set("size", meta.len())?;
            let time = meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
            table.set("modification", time.map(|t| t.as_secs()))?;
            Ok(Some(table))
        })?,
    )?;
    host.set(
        "list",
        lua.create_function(move |_, name: String| {
            let entries = found(&name).and_then(|dir| std::fs::read_dir(dir).ok());
            Ok(entries
                .map(|all| all.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect::<Vec<_>>()))
        })?,
    )?;
    host.set(
        "getenv",
        lua.create_function(move |_, name: String| {
            Ok((settings.shows(&name), std::env::var(&name).ok().filter(|_| settings.shows(&name))))
        })?,
    )?;
    host.set("root", root.display().to_string())?;
    host.set("system", if cfg!(windows) { "windows" } else { "unix" })?;
    let (error, set): (Option<mlua::LuaString>, mlua::Table) =
        lua.load(EVALUATOR).set_name("=satex").call((source, build, defaults, host))?;
    let mut vars = BTreeMap::new();
    for row in set.sequence_values::<mlua::Table>() {
        let row = row?;
        let text = |v: mlua::Value| v.as_string().map(|s| s.to_string_lossy());
        let value = match row.get::<mlua::Value>("value")? {
            mlua::Value::Table(list) => Var::List(list.sequence_values().filter_map(|v| text(v.ok()?)).collect()),
            v => Var::Str(text(v).unwrap_or_default()),
        };
        vars.insert(row.get::<mlua::LuaString>("name")?.to_string_lossy(), (value, row.get("set")?));
    }
    // It may quote what the file raises: no control character reaches the terminal.
    let error = error.map(|e| e.to_string_lossy().trim().replace(char::is_control, " "));
    Ok((vars, error))
}

/// The assignments that need no Lua to read: `x = "…"`, `x = {"a", "b"}`,
/// `x = x or …`, `..` between strings and variables already known, and
/// `table.unpack(t)` inside a table.  Anything else leaves the variable out.
pub fn assignments(text: &str, known: &BTreeMap<String, Var>) -> BTreeMap<String, Var> {
    let mut vars: BTreeMap<String, Var> = BTreeMap::new();
    let tokens = super::lua::lex(text);
    let mut at = 0;
    // Only statements at the top level of the chunk: what a function body
    // or a conditional assigns depends on how the file is run.
    let mut depth = 0usize;
    while at < tokens.len() {
        match tokens[at].as_str() {
            "function" | "do" | "then" | "repeat" => depth += 1,
            "end" | "until" | "elseif" => depth = depth.saturating_sub(1),
            _ => {}
        }
        let is_name = |t: &str| t.chars().next().is_some_and(|c| c.is_alphabetic() || c == '_');
        let statement_start =
            at == 0 || !matches!(tokens[at - 1].as_str(), "." | ":" | "local" | "," | "(" | "=" | "..");
        if depth == 0 && statement_start && is_name(&tokens[at]) && tokens.get(at + 1).is_some_and(|t| t == "=") {
            let name = tokens[at].clone();
            let mut next = at + 2;
            let lookup = |key: &str, vars: &BTreeMap<String, Var>| vars.get(key).or_else(|| known.get(key)).cloned();
            match expression(&tokens, &mut next, &|key| lookup(key, &vars)) {
                Some(value) => {
                    vars.insert(name, value);
                }
                None => {
                    vars.remove(&name);
                }
            }
            at = next.max(at + 1);
            continue;
        }
        at += 1;
    }
    vars
}

fn expression(tokens: &[String], at: &mut usize, lookup: &dyn Fn(&str) -> Option<Var>) -> Option<Var> {
    let mut value = concatenation(tokens, at, lookup);
    while tokens.get(*at).is_some_and(|t| t == "or") {
        *at += 1;
        let other = concatenation(tokens, at, lookup);
        value = value.or(other);
    }
    value
}

fn concatenation(tokens: &[String], at: &mut usize, lookup: &dyn Fn(&str) -> Option<Var>) -> Option<Var> {
    let mut value = term(tokens, at, lookup);
    while tokens.get(*at).is_some_and(|t| t == "..") {
        *at += 1;
        let right = term(tokens, at, lookup);
        value = match (value, right) {
            (Some(Var::Str(a)), Some(Var::Str(b))) => Some(Var::Str(a + &b)),
            _ => None,
        };
    }
    value
}

fn term(tokens: &[String], at: &mut usize, lookup: &dyn Fn(&str) -> Option<Var>) -> Option<Var> {
    let token = tokens.get(*at)?.clone();
    *at += 1;
    if let Some(text) = token.strip_prefix('"') {
        return Some(Var::Str(text.to_string()));
    }
    if token == "{" {
        let mut items = Vec::new();
        let mut known = true;
        while let Some(t) = tokens.get(*at) {
            if t == "}" {
                *at += 1;
                break;
            }
            // not prose: list separators
            if t == "," || t == ";" {
                *at += 1;
                continue;
            }
            if t == "table" && tokens.get(*at + 1).is_some_and(|t| t == ".") {
                *at += 3;
                let inner = tokens.get(*at + 1).cloned().unwrap_or_default();
                *at += 3;
                match lookup(&inner) {
                    Some(Var::List(list)) => items.extend(list),
                    _ => known = false,
                }
                continue;
            }
            match expression(tokens, at, lookup) {
                Some(Var::Str(s)) => items.push(s),
                _ => {
                    known = false;
                    let mut depth = 0usize;
                    while let Some(t) = tokens.get(*at) {
                        match t.as_str() {
                            "{" | "(" => depth += 1,
                            "}" | ")" if depth == 0 => break,
                            "}" | ")" => depth -= 1,
                            "," if depth == 0 => break,
                            _ => {}
                        }
                        *at += 1;
                    }
                }
            }
        }
        return known.then_some(Var::List(items));
    }
    if token.chars().next().is_some_and(|c| c.is_alphabetic() || c == '_') {
        // A call or a field is something only running the file decides.
        if tokens.get(*at).is_some_and(|t| matches!(t.as_str(), "(" | "." | ":" | "[")) {
            return None;
        }
        return lookup(&token);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_plain_assignments() {
        let vars = assignments(
            "module = \"demo\" -- a comment\nsourcefiles = {\"a.dtx\", 'b.ins'}\nsupportdir = module .. \"/support\"\nlocal x = 1\nfunction f() typesetexe = \"lualatex\" end\n",
            &BTreeMap::new(),
        );
        assert_eq!(vars.get("module"), Some(&Var::Str("demo".into())));
        assert_eq!(vars.get("sourcefiles"), Some(&Var::List(vec!["a.dtx".into(), "b.ins".into()])));
        assert_eq!(vars.get("supportdir"), Some(&Var::Str("demo/support".into())));
        assert_eq!(vars.get("typesetexe"), None);
        assert_eq!(vars.get("x"), None);
    }

    #[test]
    fn reads_defaults_the_way_l3build_writes_them() {
        let known = assignments("maindir = \"src\"\n", &BTreeMap::new());
        let vars = assignments(
            "maindir = maindir or \".\"\nsupportdir = supportdir or maindir .. \"/support\"\ncheckengines = checkengines or {\"pdftex\", \"xetex\"}\n",
            &known,
        );
        assert_eq!(vars.get("maindir"), Some(&Var::Str("src".into())));
        assert_eq!(vars.get("supportdir"), Some(&Var::Str("src/support".into())));
        assert_eq!(vars.get("checkengines"), Some(&Var::List(vec!["pdftex".into(), "xetex".into()])));
    }

    #[test]
    fn unpacks_table_unpack() {
        let vars = assignments("s = {\"*.lua\"}\nsourcefiles = {\"*.dtx\", table.unpack(s)}\n", &BTreeMap::new());
        assert_eq!(vars.get("sourcefiles"), Some(&Var::List(vec!["*.dtx".into(), "*.lua".into()])));
    }
}

#[cfg(test)]
mod broken_input {
    use super::*;

    /// A `build.lua` read for its assignments holds any Lua, ended or not.
    #[test]
    fn no_build_lua_is_too_broken() {
        const OWN: [&str; 20] = [
            "=", "..", "\"", "'", "[[", "]]", "[=[", "{", "}", "(", ")", ",", "--", "module", "local ", "maindir",
            "\n", "\\", "[", "]",
        ];
        let known = BTreeMap::new();
        for text in crate::util::broken(&OWN, 16, 10_000) {
            assignments(&text, &known);
            crate::plugins::lua::lex(&text);
        }
    }
}
