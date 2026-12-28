//! What ships and builds satex around the analyzer: the GitHub Action's scripts, the workflows' downloads and
//! privileged jobs, the container and the editor plugins.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

fn read(file: &str) -> String {
    std::fs::read_to_string(root().join(file)).unwrap_or_else(|e| panic!("{file}: {e}"))
}

fn scratch(name: &str) -> PathBuf {
    crate::support::scratch_dir(crate::support::tmp_root().join(format!("infra-{name}")))
}

fn tool(dir: &Path, name: &str, body: &str) {
    std::fs::create_dir_all(dir.join("bin")).unwrap();
    let path = dir.join("bin").join(name);
    std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

fn script(dir: &Path, script: &str, args: &[&str], env: &[(&str, &str)]) -> Output {
    let path = format!("{}:{}", dir.join("bin").display(), std::env::var("PATH").unwrap_or_default());
    Command::new("bash")
        .arg(root().join(script))
        .args(args)
        .current_dir(dir)
        .envs(env.iter().copied())
        .env("PATH", path)
        .env("RUNNER_TEMP", dir)
        .env("GITHUB_PATH", dir.join("github-path"))
        .env("GITHUB_OUTPUT", dir.join("github-output"))
        .output()
        .unwrap_or_else(|e| panic!("{script}: {e}"))
}

fn said(out: &Output) -> String {
    format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr))
}

fn curl(dir: &Path) {
    tool(
        dir,
        "curl",
        r#"out= url=
while [ $# -gt 0 ]; do case "$1" in -o) out=$2; shift ;; http*) url=$1 ;; esac; shift; done
echo "$url" >> asked
cp "release/${url##*/}" "$out""#,
    );
}

#[test]
fn the_action_installs_only_a_checked_release_of_its_own_ref() {
    let dir = scratch("install");
    curl(&dir);
    let version = read("Cargo.toml").lines().find_map(|l| l.strip_prefix("version = \"").map(str::to_string)).unwrap();
    let version = version.trim_end_matches('"');
    let asset = format!("satex-{version}-x86_64-unknown-linux-gnu.tar.gz");
    std::fs::create_dir_all(dir.join("release")).unwrap();
    std::fs::write(dir.join("satex"), "#!/bin/sh\n").unwrap();
    let tar = Command::new("tar").args(["-czf", &format!("release/{asset}"), "satex"]).current_dir(&dir).status();
    assert!(tar.unwrap().success());
    let env = [("RUNNER_OS", "Linux"), ("RUNNER_ARCH", "X64"), ("ACTION_REF", "0123abc"), ("SATEX_VERSION", "")];
    let install = || script(&dir, "scripts/action/install.sh", &[], &env);
    let out = install();
    assert!(!out.status.success() && said(&out).contains("SHA256SUMS"), "{}", said(&out));
    assert!(!dir.join("satex-bin/satex").exists());
    let bytes = std::fs::read(dir.join("release").join(&asset)).unwrap();
    for (sum, ok) in [("0".repeat(64), false), (satex::util::digest::sha256(&bytes), true)] {
        std::fs::write(dir.join("release/SHA256SUMS"), format!("{sum}  {asset}\n")).unwrap();
        let out = install();
        assert_eq!(out.status.success(), ok, "{}", said(&out));
        assert_eq!(dir.join("satex-bin/satex").exists(), ok);
    }
    let asked = std::fs::read_to_string(dir.join("asked")).unwrap();
    assert!(asked.contains(&format!("/releases/download/v{version}/")) && !asked.contains("latest"), "{asked}");
}

#[test]
fn a_tool_download_without_a_digest_fails() {
    let dir = scratch("fetch");
    curl(&dir);
    std::fs::create_dir_all(dir.join("release")).unwrap();
    std::fs::write(dir.join("release/unlisted.tar.gz"), "x").unwrap();
    let out = script(&dir, "scripts/ci-fetch.sh", &["https://example.invalid/unlisted.tar.gz", "got"], &[]);
    assert!(!out.status.success() && said(&out).contains("tools.sha256"), "{}", said(&out));
    assert!(!dir.join("got").exists());
}

#[test]
fn the_gui_pages_of_a_release_come_from_main() {
    let dir = scratch("pages");
    tool(&dir, "git", "echo abc");
    tool(&dir, "gh", r#"echo "$*" >> asked"#);
    let out = script(&dir, "scripts/ci-gui-pages.sh", &[], &[]);
    assert!(!out.status.success(), "{}", said(&out));
    let asked = std::fs::read_to_string(dir.join("asked")).unwrap();
    for part in ["--branch main", ".event == \"push\"", ".event == \"workflow_dispatch\""] {
        assert!(asked.contains(part), "{asked}");
    }
}

#[test]
fn a_file_name_commands_no_runner() {
    let dir = scratch("names");
    for name in ["a\n::add-mask::x\n.tex", "\u{a0}::add-mask::y.tex", "b.tex"] {
        std::fs::write(dir.join(name), "\\documentclass{article}\\begin{document}\\nope\\end{document}\n").unwrap();
    }
    // The lines the runner reads as that command are those not between `::stop-commands::WORD` and `::WORD::`.
    let commands = |text: &[u8]| {
        let (mut end, mut read) = (None, 0);
        for line in String::from_utf8_lossy(text).lines().map(str::trim_start) {
            match &end {
                Some(word) if line == word => end = None,
                Some(_) => {}
                None => {
                    end = line.strip_prefix("::stop-commands::").map(|word| format!("::{word}::"));
                    read += usize::from(line.starts_with("::add-mask"));
                }
            }
        }
        read
    };
    let direct = crate::support::satex().args(["lint", "--format", "github"]).current_dir(&dir).output().unwrap();
    assert_eq!(commands(&direct.stderr), 0, "{}", said(&direct));
    let user = crate::support::user_config();
    let run = format!("XDG_CONFIG_HOME='{}' exec '{}' \"$@\"", user.display(), env!("CARGO_BIN_EXE_satex"));
    tool(&dir, "satex", &run);
    let cache = crate::support::test_cache();
    for format in ["github", "text"] {
        let env = [("SATEX_CACHE", cache.to_str().unwrap()), ("SATEX_NO_SETUP", "1"), ("INPUT_FORMAT", format)];
        let out = script(&dir, "scripts/action/lint.sh", &[], &env);
        assert_eq!(commands(&out.stderr) + commands(&out.stdout), 0, "{format}: {}", said(&out));
        assert!(said(&out).contains("b.tex"), "{format}: {}", said(&out));
    }
}

fn after(file: &str, from: &str) -> String {
    let text = read(file);
    text[text.find(from).unwrap_or_else(|| panic!("{file}: no {from}"))..].to_string()
}

#[test]
fn privileged_jobs_run_no_foreign_code() {
    let publish = after(".github/workflows/bench.yml", "\n  publish:");
    assert_eq!(publish.matches("path: ${{ runner.temp }}/bench").count(), 2, "{publish}");
    assert!(!publish.contains("needs.bench.outputs.version }}"), "{publish}");
    let krate = after(".github/workflows/release.yml", "\n  crate:");
    for part in ["cargo publish --workspace --locked --allow-dirty --no-verify", "environment: crates-io"] {
        assert!(krate.contains(part), "{krate}");
    }
    assert!(!krate.contains("--dry-run"), "{krate}");
    let site = read("doc/site/build.py");
    assert!(!site.contains("cdn.jsdelivr.net") && site.contains("MERMAID_PACKAGE = ("));
}

#[test]
fn release_inputs_are_named_exactly() {
    for file in ["bench.yml", "pages.yml", "release.yml", "ci.yml"] {
        for line in read(&format!(".github/workflows/{file}")).lines().filter(|l| l.contains("texlive/texlive:")) {
            // the look ahead at the newest TeX Live follows its tag
            let newest = file == "ci.yml" && line.ends_with("texlive/texlive:latest") || line.contains("::warning");
            assert!(newest || line.contains("@sha256:"), "{file}: {line}");
        }
    }
    assert!(read("Cross.toml").contains("@sha256:"));
    let release = read(".github/workflows/release.yml");
    assert!(!release.contains("merge-multiple") && !release.contains("rust-cache@"), "{release}");
}

#[test]
fn the_image_the_wrapper_and_the_plugin_are_held_down() {
    let image = read("Dockerfile");
    assert_eq!(image.matches("@sha256:").count(), 2, "{image}");
    assert!(image.lines().filter(|l| l.starts_with("FROM ")).all(|l| l.starts_with("FROM ${")));
    assert!(image.contains("\nUSER satex\n") && !image.contains("a+rwX"), "{image}");
    let wrapper = read("editors/intellij/gradle/wrapper/gradle-wrapper.properties");
    assert!(wrapper.contains("\ndistributionSha256Sum="), "{wrapper}");
    let ci = read(".github/workflows/ci.yml");
    assert!(ci.contains("check advisories licenses sources") && ci.contains("npm audit"));
    assert!(read("editors/intellij/src/main/kotlin/dev/satex/intellij/Server.kt").contains("project.isTrusted()"));
}
