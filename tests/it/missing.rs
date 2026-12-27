//! Packages the installation lacks (`texmf.missing`): asked for once, downloaded from a repository whose package list
//! says what holds a file, and read by the run that follows.

use std::io::Cursor;
use std::path::{Path, PathBuf};

use satex::analysis::machine::Machine;
use satex::cli::missing::offer;
use satex::project::config::{Config, Consent};
use serde_json::json;

use crate::archive::{tar, xz};

const DOC: &str = "\\documentclass{article}\n\\usepackage{satexhue}\n\\begin{document}\n\\Hue\n\\end{document}\n";
const HUE: &str = "\\ProvidesPackage{satexhue}\n\\RequirePackage{satextint}\n\\newcommand\\Hue{\\Tint}\n";
const TINT: &str = "\\ProvidesPackage{satextint}\n\\newcommand\\Tint{t}\n";

/// A repository in `dir`, as its address: `satexhue` needs `satextint`, whose archive is relocatable. `broken`: the
/// archives are not the ones its list names.
fn repository(dir: &Path, broken: bool) -> String {
    let at = dir.join("repo");
    let mut list = "name 00texlive.config\ndepend release/2026\n\n".to_string();
    for (name, depend, inside, listed, text) in [
        ("satexhue", "depend satextint\n", "texmf-dist/tex/latex/satexhue/satexhue.sty", "texmf-dist", HUE),
        ("satextint", "", "tex/latex/satextint/satextint.sty", "RELOC", TINT),
    ] {
        let info = format!("tlpkg/tlpobj/{name}.tlpobj");
        let packed = xz(&tar(&[(inside, text.as_bytes()), (&info, b"name")]));
        let sum = if broken { "0".repeat(128) } else { satex::util::digest::sha512(&packed) };
        list += &format!(
            "name {name}\n{depend}containersize {}\ncontainerchecksum {sum}\nrunfiles size=1\n {listed}/tex/latex/{name}/{name}.sty\n\n",
            packed.len()
        );
        std::fs::create_dir_all(at.join("archive")).unwrap();
        std::fs::write(at.join(format!("archive/{name}.tar.xz")), packed).unwrap();
    }
    std::fs::create_dir_all(at.join("tlpkg")).unwrap();
    std::fs::write(at.join("tlpkg/texlive.tlpdb.xz"), xz(list.as_bytes())).unwrap();
    let at = crate::support::tex_path(&at);
    format!("file://{}{at}", if at.starts_with('/') { "" } else { "/" })
}

fn scratch(name: &str) -> PathBuf {
    crate::support::scratch_dir(crate::support::tmp_root().join(format!("missing-{name}")))
}

fn config(dir: &Path, broken: bool) -> Config {
    let mut cfg = crate::support::config();
    cfg.cache.dir = Some(dir.join("cache"));
    cfg.texmf.repository = repository(dir, broken);
    cfg
}

/// What `answer` to the question brings: whether to run again, what the user's config holds then, and the files there.
fn answered(name: &str, answer: &str, change: impl Fn(&mut Config), broken: bool) -> (bool, String, usize, String) {
    let dir = scratch(name);
    let mut cfg = config(&dir, broken);
    change(&mut cfg);
    // of the tests' own cache, which holds the kernel: that of `dir` is new and holds no package either
    let analysis = Machine::analyze(DOC, None, &crate::support::config());
    let (global, mut out) = (dir.join("satex.yaml"), Vec::new());
    let again = offer(&analysis, &cfg, true, Some(&global), &mut Cursor::new(answer), &mut out);
    let tree = dir.join("cache/packages/texmf-dist/tex/latex");
    let there = ["satexhue/satexhue.sty", "satextint/satextint.sty"].iter().filter(|f| tree.join(f).is_file()).count();
    let kept = std::fs::read_to_string(global).unwrap_or_default();
    (again, kept, there, String::from_utf8(out).unwrap())
}

/// Yes and never are kept, Enter and an end of input are "not now", and no answer but yes touches the network.
#[test]
fn a_package_comes_only_with_a_yes() {
    let ask = |_: &mut Config| {};
    let (again, kept, there, said) = answered("yes", "y\n", ask, false);
    assert!(again && there == 2 && kept.contains("missing: yes"), "{again} {there} {kept} {said}");
    assert!(said.contains("satexhue.sty") && said.contains("downloaded 2 packages"), "{said}");
    let (again, kept, there, _) = answered("never", "n\n", ask, false);
    assert!(!again && there == 0 && kept.contains("missing: no"), "{kept}");
    for answer in ["\n", "", "perhaps\n"] {
        let (again, kept, there, _) = answered("later", answer, ask, false);
        assert!(!again && there == 0 && kept.is_empty(), "{answer:?}: {kept}");
    }
    let (again, _, there, said) = answered("no", "y\n", |cfg| cfg.texmf.missing = Consent::No, false);
    assert!(!again && there == 0 && said.is_empty(), "{said}");
}

/// An archive that is not the one the package list names is not unpacked.
#[test]
fn an_archive_with_another_digest_is_refused() {
    let (again, _, there, said) = answered("digest", "y\n", |_| {}, true);
    assert!(!again && there == 0 && said.contains("SHA-512"), "{said}");
}

/// The package list of yesterday does not refuse the archive of today.
#[test]
fn an_archive_newer_than_the_kept_list_is_read_by_a_new_list() {
    let dir = scratch("renewed");
    let mut cfg = config(&dir, true);
    cfg.texmf.missing = Consent::Yes;
    let run = |out: &mut Vec<u8>| {
        let analysis = Machine::analyze(DOC, None, &cfg);
        offer(&analysis, &cfg, false, None, &mut Cursor::new(""), out)
    };
    assert!(!run(&mut Vec::new()), "the first list names other archives");
    repository(&dir, false);
    let mut said = Vec::new();
    assert!(run(&mut said), "{}", String::from_utf8(said).unwrap());
}

/// A package that is there, but whose file the run does not find, is no reason to run again: `lint` did so without end.
#[test]
fn a_file_missing_from_a_package_that_came_starts_no_run() {
    let dir = scratch("gone");
    let mut cfg = config(&dir, false);
    cfg.texmf.missing = Consent::Yes;
    let run = || {
        let analysis = Machine::analyze(DOC, None, &cfg);
        offer(&analysis, &cfg, false, None, &mut Cursor::new(""), &mut Vec::new())
    };
    assert!(run(), "the packages come");
    std::fs::remove_file(dir.join("cache/packages/texmf-dist/tex/latex/satexhue/satexhue.sty")).unwrap();
    assert!(!run(), "nothing came, yet another run is to follow");
}

/// A missing picture or chapter is the author's own file: no question, no package of that name.
#[test]
fn a_missing_picture_is_no_missing_package() {
    if !crate::support::installed() {
        return;
    }
    let dir = scratch("picture");
    let mut cfg = config(&dir, false);
    cfg.texmf.missing = Consent::Yes;
    let doc = "\\documentclass{article}\\usepackage{graphicx}\\begin{document}\
        \\includegraphics{satexhue}\\input{satextint}\\end{document}";
    let mut said = Vec::new();
    let again = offer(&Machine::analyze(doc, None, &cfg), &cfg, true, None, &mut Cursor::new("y\n"), &mut said);
    assert!(!again && said.is_empty(), "{}", String::from_utf8(said).unwrap());
}

/// The run goes on with what it lacked where the user's config says so. A project's own `satex.yaml` allows nothing.
#[test]
fn a_lint_reads_what_it_downloaded() {
    if !crate::support::installed() {
        return;
    }
    let dir = scratch("lint");
    let (user, project) = (dir.join("config/satex"), dir.join("project"));
    std::fs::create_dir_all(&user).unwrap();
    std::fs::create_dir_all(&project).unwrap();
    std::fs::write(project.join("main.tex"), DOC).unwrap();
    let allowed = format!("texmf:\n  missing: yes\n  repository: \"{}\"\n", repository(&dir, false));
    let cache = crate::support::own_cache(dir.join("cache"));
    let lint = || {
        let out = crate::support::satex()
            .args(["lint", "-f", "main.tex", "--format", "json"])
            .env("XDG_CONFIG_HOME", dir.join("config"))
            .env("APPDATA", dir.join("config"))
            .env("SATEX_CACHE", &cache)
            .current_dir(&project)
            .stdin(std::process::Stdio::null())
            .output()
            .unwrap();
        (String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned())
    };
    std::fs::write(project.join("satex.yaml"), &allowed).unwrap();
    let (found, said) = lint();
    assert!(
        found.contains("unresolved-file")
            && !cache.join("packages").exists()
            && said.contains("only the user's own config"),
        "{said}"
    );
    std::fs::remove_file(project.join("satex.yaml")).unwrap();
    std::fs::write(user.join("satex.yaml"), &allowed).unwrap();
    // read by satex, and still not there for LaTeX
    let reads = |found: &str| !found.contains("unresolved-file") && found.contains("uninstalled-package");
    let (found, said) = lint();
    assert!(reads(&found) && said.contains("downloaded 2 packages"), "{found} {said}");
    let (found, said) = lint();
    assert!(reads(&found) && !said.contains("downloaded"), "{found} {said}");
}

/// The editor asks once, keeps the answer, and its findings are those of the run with the packages,
/// which LaTeX still lacks.
#[test]
fn the_editor_asks_and_runs_again() {
    if !crate::support::installed() {
        return;
    }
    let dir = scratch("editor");
    let user = dir.join("config/satex");
    std::fs::create_dir_all(&user).unwrap();
    let asks = format!("cache:\n  background: no\ntexmf:\n  repository: \"{}\"\n", repository(&dir, false));
    std::fs::write(user.join("satex.yaml"), asks).unwrap();
    std::fs::write(dir.join("main.tex"), DOC).unwrap();
    let mut command = crate::support::satex();
    command
        .arg("lsp")
        .current_dir(&dir)
        .env_remove("SATEX_NO_SETUP")
        .env_remove("CI")
        .env("XDG_CONFIG_HOME", dir.join("config"))
        .env("APPDATA", dir.join("config"))
        .env("SATEX_CACHE", crate::support::own_cache(dir.join("cache")));
    let mut server = crate::lsp::Server::spawn(command);
    let id = server.request("initialize", json!({ "processId": null, "rootUri": null, "capabilities": {} }));
    server.response(id);
    server.notify("initialized", json!({}));
    let uri = format!("file://{}", crate::support::tex_path(&dir.join("main.tex")));
    let document = json!({ "uri": uri, "languageId": "latex", "version": 1, "text": DOC });
    server.notify("textDocument/didOpen", json!({ "textDocument": document }));
    let prompt = server.notification("window/showMessageRequest");
    assert_eq!(prompt["id"], json!("satex-missing"), "{prompt}");
    assert!(prompt["params"]["message"].as_str().unwrap_or_default().contains("satexhue.sty"), "{prompt}");
    server.write(&json!({ "jsonrpc": "2.0", "id": prompt["id"], "result": { "title": "Yes" } }));
    let told = server.notification("window/showMessage");
    assert!(told.to_string().contains("downloaded 2 packages"), "{told}");
    let findings = server.notification("textDocument/publishDiagnostics");
    let findings = findings.to_string();
    assert!(!findings.contains("unresolved-file") && findings.contains("uninstalled-package"), "{findings}");
    assert!(std::fs::read_to_string(user.join("satex.yaml")).unwrap().contains("missing: yes"));
    server.shutdown();
}
