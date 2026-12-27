//! `satex completions install` and the `--version` hint, in a scratch HOME.

use std::path::Path;
use std::process::Output;

/// Runs satex with `home/bin` as the whole `PATH`: the shells installed are
/// the ones a test puts there.
fn run(home: &Path, shell: &str, args: &[&str]) -> Output {
    let bin = home.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    crate::support::satex()
        .args(args)
        .env("PATH", &bin)
        .env("HOME", home)
        .env("SHELL", shell)
        .env_remove("XDG_CONFIG_HOME")
        .env_remove("ZDOTDIR")
        .current_dir(home)
        .output()
        .unwrap_or_else(|e| panic!("failed to run satex {args:?}: {e}"))
}

fn scratch(name: &str) -> std::path::PathBuf {
    crate::support::scratch_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("target/scratch/completions").join(name))
}

/// An explicit shell is the one set up; without one, every shell installed
/// or in use is. The output says how to load it in this shell.
#[test]
fn install_writes_the_named_shell_file() {
    let home = scratch("install");
    let out = run(&home, "/bin/bash", &["completions", "install", "zsh"]);
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "{text}{}", String::from_utf8_lossy(&out.stderr));
    assert!(text.contains("zsh: added to") && text.contains("source ") && text.contains(".zshrc"), "{text}");
    let rc = std::fs::read_to_string(home.join(".zshrc")).expect(".zshrc");
    assert!(rc.contains("COMPLETE=zsh satex"), "{rc}");
    assert!(!home.join(".bashrc").exists());
    // `$SHELL` is fish and zsh is installed: both, zsh already done.
    installed(&home, "zsh");
    let out = run(&home, "/usr/bin/fish", &["completions", "install"]);
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("fish: added to") && text.contains("zsh: already set up"), "{text}");
    assert!(home.join(".config/fish/completions/satex.fish").exists());
}

/// Each shell's own override says where its file is, and PowerShell gets its line without a home.
#[test]
fn shell_overrides_and_manual_lines() {
    let home = scratch("override");
    let config = home.join("dots");
    let out = crate::support::satex()
        .args(["completions", "install", "fish"])
        .env("HOME", &home)
        .env("XDG_CONFIG_HOME", &config)
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(config.join("fish/completions/satex.fish").exists());
    assert!(!home.join(".config").exists());
    let out =
        crate::support::satex().args(["completions", "install", "powershell"]).env_remove("HOME").output().unwrap();
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success() && err.contains("Invoke-Expression") && !err.contains("HOME"), "{err}");
}

/// `--version` hints on stderr, in one line, at shells without completion.
#[test]
fn version_hints_for_shells_without_completion() {
    let home = scratch("hint");
    installed(&home, "zsh");
    let out = run(&home, "/bin/bash", &["--version"]);
    let err = String::from_utf8_lossy(&out.stderr);
    let hint = "no shell completion for bash, zsh: run `satex completions install`";
    assert!(err.contains(hint), "{err}");
    assert!(!String::from_utf8_lossy(&out.stdout).contains(hint));
    assert_eq!(err.matches("shell completion").count(), 1, "{err}");
    assert!(run(&home, "/bin/bash", &["completions", "install"]).status.success());
    let out = run(&home, "/bin/bash", &["--version"]);
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(!err.contains("shell completion"), "{err}");
}

/// An executable `shell` in the test's `PATH`.
fn installed(home: &Path, shell: &str) {
    use std::os::unix::fs::PermissionsExt;
    let path = home.join("bin").join(shell);
    std::fs::create_dir_all(home.join("bin")).unwrap();
    std::fs::write(&path, "#!/bin/sh\n").unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

/// `satex completions json` exports clap's command tree: the console and
/// the docs' command lines show each flag's help from it.
#[test]
fn the_command_tree_names_each_flag_with_its_help() {
    let out = crate::support::satex().args(["completions", "json"]).output().expect("satex runs");
    let tree: serde_json::Value = serde_json::from_slice(&out.stdout).expect("JSON");
    let lint = tree["command"]["subcommands"].as_array().unwrap().iter().find(|c| c["name"] == "lint").expect("lint");
    let fix = lint["args"].as_array().unwrap().iter().find(|a| a["long"] == "fix").expect("--fix");
    assert!(fix["help"].as_str().is_some_and(|h| !h.is_empty()), "{fix}");
    let format = tree["command"]["args"].as_array().unwrap().iter().find(|a| a["long"] == "format").expect("--format");
    assert!(format["possible_values"].as_array().unwrap().iter().any(|v| v == "json"), "{format}");
    assert!(format["defaults"].as_array().unwrap().iter().any(|v| v == "text"), "{format}");
}

/// Zsh reads its startup file from `$ZDOTDIR` when that is set. Bug pinned: the hook
/// went to `~/.zshrc`, which such a zsh never reads.
#[test]
fn install_follows_zdotdir() {
    let home = scratch("zdotdir");
    let zdot = home.join("zsh");
    std::fs::create_dir_all(&zdot).unwrap();
    let out = crate::support::satex()
        .args(["completions", "install", "zsh"])
        .env("PATH", home.join("bin"))
        .env("HOME", &home)
        .env("ZDOTDIR", &zdot)
        .current_dir(&home)
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(std::fs::read_to_string(zdot.join(".zshrc")).unwrap().contains("COMPLETE=zsh satex"));
    assert!(!home.join(".zshrc").exists());
}

/// A startup file is the user's, in whatever encoding. Bug pinned: one Latin-1 byte made the file
/// read as empty, and the two satex lines replaced all of it.
#[test]
fn install_keeps_a_startup_file_that_is_not_utf8() {
    let home = scratch("latin1");
    let before: &[u8] = b"export EDITOR=vim\n# caf\xe9\nalias ll='ls -l'";
    std::fs::write(home.join(".bashrc"), before).unwrap();
    assert!(run(&home, "/bin/bash", &["completions", "install", "bash"]).status.success());
    let after = std::fs::read(home.join(".bashrc")).unwrap();
    assert!(after.starts_with(before), "{}", String::from_utf8_lossy(&after));
    assert!(after.ends_with(b"\n# satex shell completion\nsource <(COMPLETE=bash satex)\n"));
    // the second time it is found there
    let out = run(&home, "/bin/bash", &["completions", "install", "bash"]);
    assert!(String::from_utf8_lossy(&out.stdout).contains("already set up"));
    assert_eq!(std::fs::read(home.join(".bashrc")).unwrap(), after);
    // a file that cannot be read is left alone: here a folder
    std::fs::create_dir_all(home.join(".zshrc")).unwrap();
    assert!(!run(&home, "/bin/bash", &["completions", "install", "zsh"]).status.success());
}

/// A command that only repeats a query is offered nowhere: clap completes and suggests hidden commands where no
/// other fits (`satex d` offered `dependencies`). It still answers, as the query does.
#[test]
fn a_command_that_repeats_a_query_is_offered_nowhere() {
    let repeats = [
        "summary",
        "scope",
        "explain",
        "controls",
        "options",
        "tokens",
        "updates",
        "clones",
        "tlver",
        "dependencies",
        "deps",
    ];
    let said = |args: &[&str], env: &[(&str, &str)]| {
        let out = crate::support::satex().args(args).envs(env.iter().copied()).output().expect("satex runs");
        String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr)
    };
    let complete = |word: &str| said(&["--", "satex", word], &[("COMPLETE", "fish")]);
    let all = complete("");
    assert!(all.lines().any(|l| l.split('\t').next() == Some("query")), "{all}");
    for word in ["", "d", "de", "expl", "summ", "opt"] {
        let offered = complete(word);
        for line in offered.lines() {
            assert!(!repeats.contains(&line.split('\t').next().unwrap_or_default()), "`{word}` offers {line}");
        }
    }
    let help = said(&["--help"], &[]);
    for line in help.lines() {
        let first = line.split_whitespace().next().unwrap_or_default();
        assert!(!repeats.contains(&first.trim_end_matches(',')), "{line}");
    }
    let near = said(&["dependncies"], &[]);
    assert!(near.contains("unrecognized subcommand") && !near.contains("'dependencies'"), "{near}");
    let near = said(&["explan"], &[]);
    assert!(!near.contains("'explain'"), "{near}");
    assert!(said(&["explain", "--help"], &[]).contains("--at"), "the old name still has its help");
    let tree: serde_json::Value = serde_json::from_str(&said(&["completions", "json"], &[])).expect("JSON");
    let queries = tree["queries"].as_array().unwrap();
    assert!(queries.iter().any(|q| q == "project") && !queries.iter().any(|q| q == "distribution"));
}

/// bash quotes a completed path with a blank, and zsh has `compdef` without the user calling `compinit`.
#[test]
fn the_hooks_quote_paths_and_start_compinit() {
    let hook = |shell: &str| {
        let out = crate::support::satex().env("COMPLETE", shell).output().expect("satex runs");
        String::from_utf8_lossy(&out.stdout).into_owned()
    };
    assert!(hook("bash").contains("compopt -o filenames"), "{}", hook("bash"));
    let zsh = hook("zsh");
    assert!(zsh.starts_with("#compdef") && zsh.contains("|| { autoload -Uz compinit && compinit }"), "{zsh}");
}
