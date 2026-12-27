//! Someone else's project is opened, linted, sliced and served without a file of its reader being written over, copied
//! or quoted. Each test sets one trap in a folder of its own, and shows that ordinary use still works.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::Stdio;

use satex::util::{place_within, private_dir, write_atomic, write_within};

/// `project/` with `files`, and beside it `outside/victim`: the reader's own file.
fn trap(name: &str, files: &[(&str, &str)]) -> (PathBuf, PathBuf) {
    let root = crate::support::scratch_dir(crate::support::tmp_root().join(format!("satex-outside-{name}")));
    let (project, victim) = (root.join("project"), root.join("outside/victim"));
    for (file, text) in files.iter().map(|(f, t)| (project.join(f), *t)).chain([(victim.clone(), "precious\n")]) {
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    }
    (project, victim)
}

fn text(file: &Path) -> String {
    std::fs::read_to_string(file).unwrap_or_else(|e| panic!("{}: {e}", file.display()))
}

/// `satex args` in `dir`: whether it succeeded, and both its outputs.
fn satex(dir: &Path, args: &[&str]) -> (bool, String) {
    let out = crate::support::satex().args(args).current_dir(dir).output().expect("satex runs");
    let said = [out.stdout, out.stderr].map(|o| String::from_utf8_lossy(&o).into_owned());
    (out.status.success(), said.concat())
}

const PLAIN: [&str; 4] = ["--set", "engine=tex", "--set", "kernel=plain"];

/// A file satex writes takes its name's place. A link there is replaced, and a name or a folder that leads out of the
/// folder it is meant for is an error.
/// Pins writes that followed a link a project or a restored cache had planted.
#[test]
fn a_write_reaches_no_other_file() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let (project, victim) = trap("write", &[("kept", "old"), ("sub/x", "")]);
    let link = project.join("link");
    symlink(&victim, &link).unwrap();
    write_atomic(&link, b"new").unwrap();
    assert!(!link.is_symlink() && text(&link) == "new");
    symlink(victim.parent().unwrap(), project.join("out")).unwrap();
    symlink("sub", project.join("in")).unwrap();
    symlink("nowhere", project.join("dangling")).unwrap();
    for bad in ["out/victim", "../outside/victim", "sub/../../outside/victim", "/victim", "", ".", "dangling/x"] {
        assert!(write_within(&project, Path::new(bad), b"evil").is_err(), "{bad}");
    }
    for good in ["in/y", "./new/folder/y", "dangling"] {
        write_within(&project, Path::new(good), b"mine").unwrap();
        assert_eq!(text(&project.join(good)), "mine", "{good}");
    }
    assert_eq!(place_within(&project, Path::new("in/y")).unwrap(), project.canonicalize().unwrap().join("sub/y"));
    // the user's own file keeps its permissions, and a folder that is there keeps them too
    std::fs::set_permissions(project.join("kept"), std::fs::Permissions::from_mode(0o640)).unwrap();
    write_atomic(&project.join("kept"), b"new").unwrap();
    let mode = |p: &str| std::fs::metadata(project.join(p)).unwrap().permissions().mode() & 0o777;
    std::fs::set_permissions(project.join("sub"), std::fs::Permissions::from_mode(0o755)).unwrap();
    private_dir(&project.join("sub")).unwrap();
    private_dir(&project.join("cache/deep")).unwrap();
    assert_eq!((mode("kept"), mode("sub"), mode("cache"), mode("cache/deep")), (0o640, 0o755, 0o700, 0o700));
    assert_eq!(text(&victim), "precious\n");
    let left =
        |d: &Path| std::fs::read_dir(d).unwrap().flatten().any(|e| e.file_name().to_string_lossy().ends_with(".tmp"));
    assert!(!left(&project), "a temporary is left");
}

/// The cache folder is the user's alone, and no file satex keeps in it is written through a link.
/// Pins a cache readable by everyone on the machine, and a link in a restored one that emptied its target.
#[test]
fn a_cache_folder_is_private_and_follows_no_link() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let (project, victim) = trap("cache", &[]);
    let cache = project.join("cache");
    let stop = || {
        let mut satex = crate::support::satex();
        assert!(satex.args(["cache", "stop"]).env("SATEX_CACHE", &cache).output().unwrap().status.success());
    };
    std::fs::create_dir_all(&project).unwrap();
    stop();
    assert_eq!(std::fs::metadata(&cache).unwrap().permissions().mode() & 0o777, 0o700);
    let kept: Vec<PathBuf> = std::fs::read_dir(&cache).unwrap().map(|e| e.unwrap().path()).collect();
    assert!(!kept.is_empty());
    for file in &kept {
        std::fs::remove_file(file).unwrap();
        symlink(&victim, file).unwrap();
    }
    stop();
    assert_eq!(text(&victim), "precious\n");
}

/// `slice --out` writes a new project: into a folder of its own, over links and pipes planted there but never through
/// them, and not over other files of the document's folder. A second run writes the same files again.
#[test]
fn a_slice_is_written_where_it_was_asked_for() {
    let source = "\\def\\a{b}\n\\message{\\a}\n\\end\n";
    let (project, victim) = trap("slice", &[("main.tex", source), ("sub/main.tex", "mine\n")]);
    let slice =
        |out: &str| satex(&project, &[&["slice", "--at", "2:1", "-f", "main.tex", "--out", out][..], &PLAIN].concat());
    for _ in 0..2 {
        let (ok, said) = slice("../new");
        assert!(ok && text(&project.join("../new/main.tex")).contains("\\def\\a{b}"), "{said}");
    }
    let planted = project.join("../planted");
    std::fs::create_dir(&planted).unwrap();
    std::os::unix::fs::symlink(&victim, planted.join("main.tex")).unwrap();
    assert!(slice("../planted").0);
    assert_eq!(text(&victim), "precious\n");
    std::fs::remove_file(planted.join("main.tex")).unwrap();
    assert!(std::process::Command::new("mkfifo").arg(planted.join("main.tex")).status().unwrap().success());
    assert!(slice("../planted").0 && planted.join("main.tex").is_file());
    let (ok, said) = slice(".");
    assert!(!ok && text(&project.join("main.tex")) == source, "{said}");
    // a folder above holds the project: its files stay
    let above = project.parent().unwrap().join("main.tex");
    std::fs::write(&above, "mine\n").unwrap();
    let (ok, said) = slice("..");
    assert!(!ok && said.contains("a file of the project") && text(&above) == "mine\n", "{said}");
}

/// A slice carries the project's own files, to be passed on. A picture outside the project stays where it is.
/// Pins `\includegraphics{../../private}` copying that file into what the user then sends, and a picture named without
/// its extension or its `\graphicspath` folder left out of the slice.
#[test]
fn a_slice_holds_files_of_the_project_only() {
    if !crate::support::installed() {
        return;
    }
    let source = "\\documentclass{article}\n\\usepackage{graphicx}\\graphicspath{{figs/}}\n\\begin{document}\n\
                  \\includegraphics[width=1cm]{own}\\includegraphics[width=1cm]{plot}\\includegraphics[width=1cm]{../outside/private}\n\\end{document}\n";
    let (project, _) = trap(
        "slice-files",
        &[("main.tex", source), ("own.png", "own"), ("figs/plot.png", "plot"), ("../outside/private.png", "key")],
    );
    let args = ["slice", "--at", "4:1", "-f", "main.tex", "--out", "../new", "--set", "slice.standalone=false"];
    let (ok, said) = satex(&project, &args);
    let new = project.join("../new");
    assert!(ok && new.join("own.png").is_file() && new.join("figs/plot.png").is_file(), "{said}");
    assert!(!new.join("private.png").exists() && !new.join("../outside/private").exists(), "{said}");
}

/// `lint --fix` edits the file a link in the project names, and the link stays. One out of the project is refused.
#[test]
fn a_fix_edits_no_file_outside_the_project() {
    use std::os::unix::fs::symlink;
    let (project, victim) = trap("fix", &[("real/a.tex", "old\n")]);
    std::fs::write(project.join(".git"), "").unwrap();
    symlink("real/a.tex", project.join("in.tex")).unwrap();
    symlink(&victim, project.join("out.tex")).unwrap();
    satex::project::overlay::write(&project.join("in.tex"), "new\n").unwrap();
    assert!(project.join("in.tex").is_symlink() && text(&project.join("real/a.tex")) == "new\n");
    let why = satex::project::overlay::write(&project.join("out.tex"), "new\n").unwrap_err();
    assert!(why.to_string().contains("out of the project") && text(&victim) == "precious\n", "{why}");
}

/// Settings are recorded in the project's own `satex.yaml` only: not through a link out of it, and not into a file
/// that holds no settings. Pins one click adding a line to any YAML file of the user.
#[test]
fn a_choice_is_recorded_in_the_projects_own_file() {
    use satex::project::config::{StyleChoice, record_style_choice};
    let (project, victim) = trap("record", &[("real.yaml", "lint_off: []\n")]);
    let yaml = project.join("satex.yaml");
    let record = || record_style_choice(&project, "primitive-tex-command", StyleChoice::Off);
    std::os::unix::fs::symlink(&victim, &yaml).unwrap();
    std::fs::write(&victim, "theirs: 1\n").unwrap();
    let why = record().unwrap_err();
    assert!(why.contains("a link out of the project") && text(&victim) == "theirs: 1\n", "{why}");
    std::fs::remove_file(&yaml).unwrap();
    std::fs::write(&yaml, "- a list\n").unwrap();
    assert!(record().is_err() && text(&yaml) == "- a list\n");
    std::fs::remove_file(&yaml).unwrap();
    std::os::unix::fs::symlink("real.yaml", &yaml).unwrap();
    record().unwrap();
    assert!(yaml.is_symlink() && text(&project.join("real.yaml")).contains("primitive-tex-command"));
}

/// A new project is written into its folder only, `--force` or not.
/// Pins `satex new --force` writing through a link that stood under one of its names.
#[test]
fn a_new_project_follows_no_link() {
    use satex::lsp::templates::{Project, write};
    use std::os::unix::fs::symlink;
    let (dir, victim) = trap("new", &[("there", "")]);
    let project = Project {
        files: [("main.tex".into(), b"x".to_vec()), ("ch/a.tex".into(), b"y".to_vec())].into(),
        main: "main.tex".into(),
        header: String::new(),
        sources: Vec::new(),
    };
    symlink(victim.with_file_name("none"), dir.join("main.tex")).unwrap();
    assert!(write(&project, &dir, false).unwrap_err().contains("--force"), "a dangling link is there too");
    std::fs::remove_file(dir.join("main.tex")).unwrap();
    symlink(&victim, dir.join("main.tex")).unwrap();
    write(&project, &dir, true).unwrap();
    assert_eq!((text(&dir.join("main.tex")), text(&dir.join("ch/a.tex"))), ("x".into(), "y".into()));
    symlink(victim.parent().unwrap(), dir.join("out")).unwrap();
    let project = Project { files: [("out/victim".into(), b"z".to_vec())].into(), ..project };
    assert!(write(&project, &dir, true).is_err());
    assert_eq!(text(&victim), "precious\n");
}

/// A document can put a line of any file it reads into a finding, and findings go into public logs. Where the run read
/// a file that is not the project's, findings say their rule and place only. Files of the project are quoted as ever.
#[test]
fn a_finding_quotes_no_file_of_the_reader() {
    if !crate::support::installed() {
        return;
    }
    let source = |file: &str| {
        format!(
            "\\documentclass{{article}}\n\\newread\\f\n\\openin\\f={file} \\read\\f to\\line\n\\begin{{document}}\n\
             \\ref{{\\line}}\n\\end{{document}}\n"
        )
    };
    let (project, _) = trap(
        "quote",
        &[
            ("theirs.tex", &source("../outside/token")),
            ("ours.tex", &source("token")),
            ("token", "OURWORD\n"),
            ("../outside/token", "TOPSECRET\n"),
        ],
    );
    let lint = |file: &str, format: &str| satex(&project, &["lint", "-f", file, "--format", format]).1;
    assert!(lint("ours.tex", "json").contains("OURWORD"));
    for format in ["json", "github", "sarif", "text"] {
        let said = lint("theirs.tex", format);
        assert!(!said.contains("TOPSECRET"), "{format}: {said}");
        assert!(said.contains("undefined-reference") || said.contains("S0"), "{format}: {said}");
    }
    let said = lint("theirs.tex", "json");
    assert!(said.contains("outside the project and the TeX installation") && said.contains("not quoted"), "{said}");
}

/// Every command's output on a terminal holds the control codes satex means and no other: a file name or a text of
/// the document retitles no window. In a file or a pipe the text is as it stands. DOT text keeps names in their label.
#[test]
fn a_file_name_drives_no_terminal() {
    use std::os::fd::{FromRawFd, OwnedFd};
    let name = "e\x1b]0;t\x07\"].tex";
    let (project, _) = trap("terminal", &[(name, "\\def\\a{b}\n\\message{\\a}\n\\end\n")]);
    let args = [&["query", "dependency-graph", "--format", "dot", "-f", name][..], &PLAIN].concat();
    let piped = satex(&project, &args).1;
    assert!(piped.contains("\\\"].tex:1:1"), "{piped:?}");
    let (mut ours, mut theirs) = (0, 0);
    // SAFETY: both numbers are written by the call, and each is owned once below.
    let opened = unsafe {
        libc::openpty(&mut ours, &mut theirs, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut())
    };
    assert_eq!(opened, 0, "a terminal");
    // SAFETY: `openpty` just opened them.
    let (ours, theirs) = unsafe { (OwnedFd::from_raw_fd(ours), OwnedFd::from_raw_fd(theirs)) };
    let mut command = crate::support::satex();
    command.args(&args).current_dir(&project).stdin(Stdio::null()).stdout(theirs).stderr(Stdio::null());
    let mut child = command.spawn().expect("satex runs");
    drop(command); // its end of the terminal
    let (mut said, mut part) = (Vec::new(), [0; 4096]);
    let mut screen = std::fs::File::from(ours);
    // the last end closed reads as an error
    while let Ok(n @ 1..) = screen.read(&mut part) {
        said.extend(&part[..n]);
    }
    assert!(child.wait().unwrap().success());
    let said = String::from_utf8_lossy(&said);
    assert!(said.contains("digraph") && said.contains("]0;t") && !said.contains("\x1b]0;"), "{said:?}");
}

/// The action's SARIF files are its own: a link or a file the checkout holds under their names is neither written
/// through nor uploaded.
#[test]
fn the_action_writes_and_uploads_its_own_report() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let (project, victim) =
        trap("action", &[("satex-sarif/planted.sarif", "theirs"), ("bin/satex", "#!/bin/sh\necho report\nexit 1\n")]);
    std::fs::set_permissions(project.join("bin/satex"), std::fs::Permissions::from_mode(0o755)).unwrap();
    symlink(&victim, project.join("satex-sarif/satex-1.sarif")).unwrap();
    symlink(victim.parent().unwrap(), project.join("linked")).unwrap();
    let path = format!("{}:{}", project.join("bin").display(), std::env::var("PATH").unwrap_or_default());
    let run = |dir: &str| {
        let output = project.join("output");
        let _ = std::fs::remove_file(&output);
        let mut bash = std::process::Command::new("bash");
        bash.arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts/action/lint.sh")).current_dir(&project);
        bash.envs([("PATH", path.as_str()), ("INPUT_FORMAT", "sarif"), ("INPUT_SARIF_DIR", dir)]);
        bash.env("INPUT_FILES", "main.tex").env("RUNNER_TEMP", &project).env("GITHUB_OUTPUT", &output);
        let code = bash.output().expect("bash runs").status.code();
        (code, std::fs::read_to_string(output).unwrap_or_default())
    };
    let (code, output) = run("satex-sarif");
    let upload = output.lines().find_map(|l| l.strip_prefix("sarif=")).expect("the folder to upload");
    let uploaded: Vec<_> = std::fs::read_dir(upload).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert_eq!((code, uploaded), (Some(1), vec!["satex-1.sarif".into()]));
    assert_eq!(text(&project.join("satex-sarif/satex-1.sarif")), "report\n");
    assert_eq!(run("linked").0, Some(2));
    assert_eq!(text(&victim), "precious\n");
    assert_eq!(std::fs::read_dir(victim.parent().unwrap()).unwrap().count(), 1);
}

/// The language server reads and writes files for whoever talks to it. An address other machines reach needs a secret,
/// the secret is asked for where there is one, and what a web page can send is no message.
#[test]
fn a_language_server_on_tcp_knows_its_client() {
    let (project, _) = trap("tcp", &[("main.tex", "x\\end\n")]);
    // a port free a moment ago
    let port = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap().local_addr().unwrap().port().to_string();
    let serve = |host: &str, token: Option<&str>| {
        let mut satex = crate::support::satex();
        satex.args(["lsp", "--port", &port, "--host", host]).current_dir(&project);
        satex.env_remove("SATEX_LSP_TOKEN").envs(token.map(|t| ("SATEX_LSP_TOKEN", t)));
        satex.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn().expect("satex runs")
    };
    let open = serve("0.0.0.0", None).wait_with_output().unwrap();
    let why = String::from_utf8_lossy(&open.stderr);
    assert!(!open.status.success() && why.contains("SATEX_LSP_TOKEN"), "{why}");
    let ask = |server: &mut std::process::Child, bytes: String| {
        let mut stream = None;
        crate::support::poll(std::time::Duration::from_secs(20), || {
            stream = std::net::TcpStream::connect(format!("127.0.0.1:{port}")).ok();
            stream.is_some() || server.try_wait().unwrap().is_some()
        });
        let mut stream = stream.expect("the server listens");
        stream.set_read_timeout(Some(std::time::Duration::from_secs(20))).unwrap();
        stream.write_all(bytes.as_bytes()).unwrap();
        // up to the answer: the server goes on listening on an open connection
        let (mut said, mut part) = (String::new(), [0; 2048]);
        while !said.contains('{')
            && let Ok(n @ 1..) = stream.read(&mut part)
        {
            said += &String::from_utf8_lossy(&part[..n]);
        }
        let _ = server.kill();
        let _ = server.wait();
        said
    };
    let hello = |options: serde_json::Value| {
        let params = serde_json::json!({ "capabilities": {}, "initializationOptions": options });
        let body =
            serde_json::json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": params }).to_string();
        format!("Content-Length: {}\r\n\r\n{body}", body.len())
    };
    let (token, wrong) = (serde_json::json!({ "token": "s" }), serde_json::json!({ "token": "x" }));
    let rows = [
        ("no token on loopback", None, hello(serde_json::json!({})), false),
        ("the token", Some("s"), hello(token), true),
        ("a wrong token", Some("s"), hello(wrong), false),
        ("no token", Some("s"), hello(serde_json::json!({})), false),
        ("a web page", None, format!("POST / HTTP/1.1\r\n{}", hello(serde_json::json!({}))), false),
    ];
    for (name, token, bytes, served) in rows {
        let said = ask(&mut serve("127.0.0.1", token), bytes);
        assert_eq!(said.contains("\"capabilities\""), served, "{name}: {said}");
    }
    // without SATEX_LSP_TOKEN the server says the secret it made
    let mut server = serve("127.0.0.1", None);
    let mut err = std::io::BufRead::lines(std::io::BufReader::new(server.stderr.take().expect("piped")));
    let line = err.find_map(|l| l.ok().filter(|l| l.contains("initializationOptions.token"))).expect("the secret");
    let made = line.rsplit(' ').next().unwrap_or_default();
    let said = ask(&mut server, hello(serde_json::json!({ "token": made })));
    assert!(said.contains("\"capabilities\""), "{said}");
}
