//! Asking the installed engine which of the catalog's primitives it has.

use std::sync::Mutex;

use super::catalog;
use crate::engine::tex::{Interner, Meaning, Sym};
use crate::fixed::HashMap;
use crate::project::config::Engine;

/// The catalog without what the installed engine lacks (`\partokenname` came with TeX Live 2022).
pub fn initial_meanings(it: &mut Interner, engine: Engine) -> HashMap<Sym, Meaning> {
    let binary = crate::project::paths::which(engine.as_str()).ok();
    initial_meanings_of(it, engine, binary.as_deref())
}

/// [`initial_meanings`] of the engine `binary`.
pub fn initial_meanings_of(
    it: &mut Interner,
    engine: Engine,
    binary: Option<&std::path::Path>,
) -> HashMap<Sym, Meaning> {
    let mut table = catalog(it, engine);
    let absent = absent_primitives(engine, binary, |_, ask| ask());
    if !absent.is_empty() {
        table.retain(|sym, _| !absent.contains(it.name(*sym)));
    }
    table
}

/// The catalog names the installed `engine` lacks, asked once per engine with
/// `\ifcsname` in an INITEX run. Empty without the binary. `kept` answers that
/// run's text from a cache or by making it, which takes longer than a kernel load.
/// A probe that gave no answer is said and asked again, not remembered as "none".
pub fn absent_primitives(
    engine: Engine,
    binary: Option<&std::path::Path>,
    kept: impl FnOnce(&str, &dyn Fn() -> Vec<String>) -> Vec<String>,
) -> &'static crate::fixed::HashSet<String> {
    static SETS: Mutex<AbsentSets> = Mutex::new(Vec::new());
    remember_absent(&mut crate::util::lock(&SETS), engine, binary, || probe_absent(engine, binary, kept))
}

type AbsentSets = Vec<(Engine, Option<std::path::PathBuf>, &'static crate::fixed::HashSet<String>)>;

/// `engine`'s set of `sets`, else what `ask` finds; `None` from it is unknown.
fn remember_absent(
    sets: &mut AbsentSets,
    engine: Engine,
    binary: Option<&std::path::Path>,
    ask: impl FnOnce() -> Option<crate::fixed::HashSet<String>>,
) -> &'static crate::fixed::HashSet<String> {
    if let Some((.., s)) = sets.iter().find(|(e, b, _)| *e == engine && b.as_deref() == binary) {
        return s;
    }
    let Some(set) = ask() else {
        let name = engine.as_str();
        crate::project::config::warn(format!("satex: `{name} -ini` failed: assuming it has every primitive"));
        static NONE: std::sync::OnceLock<crate::fixed::HashSet<String>> = std::sync::OnceLock::new();
        return NONE.get_or_init(Default::default);
    };
    let set: &'static _ = Box::leak(Box::new(set));
    sets.push((engine, binary.map(Into::into), set));
    set
}

fn probe_absent(
    engine: Engine,
    binary: Option<&std::path::Path>,
    kept: impl FnOnce(&str, &dyn Fn() -> Vec<String>) -> Vec<String>,
) -> Option<crate::fixed::HashSet<String>> {
    // Knuth's TeX has no `\ifcsname` and a fixed catalog; without a binary there is none to ask.
    let Some(binary) = binary.filter(|_| engine.has_etex() || engine.has_ptex()) else {
        return Some(Default::default());
    };
    let (_, probe) = probe_text(engine);
    let lines = kept(&probe, &|| ask_engine(engine, binary, &probe).unwrap_or_default());
    absent_of(lines)
}

/// The catalog names of `engine` `binary` has, asked as [`absent_primitives`] asks: a release's
/// own engine for the version database. `None` when the run gave no answer.
pub fn engine_primitives(engine: Engine, binary: &std::path::Path) -> Option<Vec<String>> {
    let (names, probe) = probe_text(engine);
    let absent = absent_of(ask_engine(engine, binary, &probe)?)?;
    Some(names.into_iter().filter(|n| !absent.contains(n)).collect())
}

/// The catalog names an INITEX run can ask about, and the run's text.
fn probe_text(engine: Engine) -> (Vec<String>, String) {
    let mut it = Interner::from_names(Vec::<String>::new());
    let mut names: Vec<String> = catalog(&mut it, engine).keys().map(|s| it.name(*s).to_string()).collect();
    names.retain(|n| n.chars().all(|c| c.is_ascii_alphabetic()));
    names.sort_unstable();
    let body: String =
        names.iter().map(|n| format!("\\ifcsname {n}\\endcsname\\else\\immediate\\write0{{{n}}}\\fi\n")).collect();
    (names, probe_run(engine, &body))
}

/// An INITEX run of `engine` writing what `body` writes to the answer file.
pub fn probe_run(engine: Engine, body: &str) -> String {
    let mut probe = String::from("\\catcode`\\{=1 \\catcode`\\}=2 ");
    // LuaTeX's INITEX starts with TeX's primitives only; a LaTeX format
    // enables the rest the same way.
    if engine.props().lua.is_some() {
        probe.push_str("\\directlua{tex.enableprimitives('',tex.extraprimitives())}");
    }
    probe.push_str("\\immediate\\openout0=probe.out\n");
    probe.push_str(body);
    probe.push_str(&format!("\\immediate\\write0{{{PROBED}}}\\immediate\\closeout0 \\end\n"));
    probe
}

/// The absent names of a probe's answer. No answer, or one without a working `\ifcsname`, says nothing.
fn absent_of(lines: Vec<String>) -> Option<crate::fixed::HashSet<String>> {
    let (done, absent) = lines.split_last()?;
    (done == PROBED && !absent.iter().any(|n| n == "ifcsname")).then(|| absent.iter().cloned().collect())
}

/// The last line of a probe's answer that was not cut short.
const PROBED: &str = "done";

/// What `probe` wrote to `probe.out` in an INITEX run of `binary`, if it ran to its end.
pub fn ask_engine(engine: Engine, binary: &std::path::Path, probe: &str) -> Option<Vec<String>> {
    // a run killed from outside answers the next time
    ask_once(engine, binary, probe).or_else(|| ask_once(engine, binary, probe))
}

fn ask_once(engine: Engine, binary: &std::path::Path, probe: &str) -> Option<Vec<String>> {
    let dir = trial_folder(engine.as_str())?;
    let ran = crate::util::write_atomic(&dir.join("probe.tex"), probe.as_bytes()).ok().and_then(|()| {
        let mut command = std::process::Command::new(binary);
        command.arg("-ini");
        if engine.props().lua.is_none() {
            command.arg("-etex");
        }
        command
            .env("max_print_line", "10000")
            .args(["-interaction=batchmode", "probe.tex"])
            .current_dir(&dir)
            .output()
            .ok()
    });
    let found = ran.and_then(|_| crate::util::read_to_string(dir.join("probe.out")).ok());
    let _ = std::fs::remove_dir_all(&dir);
    let lines: Vec<String> = found?.lines().map(str::to_string).collect();
    (lines.last()? == PROBED).then_some(lines)
}

/// A folder for one trial, under the cache: a later trial removes those of killed processes.
fn trial_folder(name: &str) -> Option<std::path::PathBuf> {
    let kept = crate::project::paths::cache_dir().map(|d| d.join("satex-probes"));
    let made = kept.and_then(|root| crate::util::process_folder(&root, name).ok());
    made.or_else(|| crate::util::fresh_temp(&format!("satex-probe-{name}")).ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_probe_is_no_answer() {
        let mut sets = Vec::new();
        let engine = Engine::PdfTeX;
        let (set, said) = crate::project::config::warned(|| remember_absent(&mut sets, engine, None, || None));
        assert!(set.is_empty() && sets.is_empty());
        assert!(said.iter().any(|w| w.contains("-ini` failed")), "{said:?}");
        let answer = || Some(["partokenname".to_string()].into_iter().collect());
        assert!(remember_absent(&mut sets, engine, None, answer).contains("partokenname"));
    }

    /// Bug: one run that wrote nothing (killed, or its folder removed by a process of the same number) warned the user,
    /// who could do nothing.
    #[test]
    #[cfg(unix)]
    fn an_engine_that_fails_once_is_asked_again() {
        use std::os::unix::fs::PermissionsExt;
        let dir = crate::util::TestDir::new("flaky-engine");
        let binary = dir.join("engine");
        let once = dir.join("failed");
        let script =
            format!("#!/bin/sh\n[ -e {0} ] || {{ : > {0}; exit 1; }}\necho {PROBED} > probe.out\n", once.display());
        std::fs::write(&binary, script).unwrap();
        std::fs::set_permissions(&binary, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(ask_engine(Engine::PdfTeX, &binary, "\\end"), Some(vec![PROBED.to_string()]));
    }

    /// Bug: a process killed in mid-trial (Ctrl-C, a killed server) left the trial's folder for good.
    #[test]
    #[cfg(target_os = "linux")]
    fn a_trial_cut_off_is_gone_after_the_next_one() {
        use std::os::unix::fs::PermissionsExt;
        // the process that gets killed, and the one started after it: this test run again
        if let Some(engine) = std::env::var_os("SATEX_TEST_ENGINE") {
            ask_engine(Engine::PdfTeX, engine.as_ref(), "\\end");
            return;
        }
        let dir = crate::util::TestDir::new("cut-trial");
        let trials = dir.join("satex-probes");
        let ask = |name: &str, script: &str| {
            let engine = dir.join(name);
            std::fs::write(&engine, format!("#!/bin/sh\n{script}\n")).unwrap();
            std::fs::set_permissions(&engine, std::fs::Permissions::from_mode(0o755)).unwrap();
            let test = format!("{}::a_trial_cut_off_is_gone_after_the_next_one", module_path!());
            std::process::Command::new(std::env::current_exe().unwrap())
                .args([test.split_once("::").unwrap().1, "--exact"])
                .env("SATEX_TEST_ENGINE", engine)
                .env("XDG_CACHE_HOME", dir.as_ref() as &std::path::Path)
                .stdout(std::process::Stdio::null())
                .spawn()
                .unwrap()
        };
        let folders = || std::fs::read_dir(&trials).into_iter().flatten().flatten();
        let mut cut = ask("slow", ": > started; exec sleep 2");
        let started = || folders().any(|f| f.path().join("started").exists());
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        while !started() && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        cut.kill().unwrap();
        cut.wait().unwrap();
        assert_eq!(folders().count(), 1, "the killed trial's folder");
        assert!(ask("quick", &format!("echo {PROBED} > probe.out")).wait().unwrap().success());
        assert_eq!(folders().count(), 0);
    }
}
