//! What a stranger's files may take: every input ends within `limits.memory` and `limits.seconds`, and satex says
//! which limit cut it.
//!
//! Intuition: a document, a build file, a database, a font or an archive is a program for satex, small and
//! as large as it likes once it runs. Pins hangs and aborts of one page of input each: Lua loops inside coroutines,
//! finalizers and patterns, a `build.lua` that reads any file, `@string`s that double, an EPS header naming itself,
//! streams that unpack a thousandfold.

use std::path::{Path, PathBuf};
use std::time::Duration;

use satex::plugins::l3build::L3build;

fn scratch(name: &str, files: &[(&str, &str)]) -> PathBuf {
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join(format!("satex-bounds-{name}")));
    for (file, text) in files {
        std::fs::write(dir.join(file), text).unwrap();
    }
    dir
}

/// `satex lint` of `t.tex` in `dir`, killed after `bound` on an idle machine: its code (`None` for a signal or
/// the kill) and all it says.
fn lint(dir: &Path, sets: &[&str], bound: u64) -> (Option<i32>, String) {
    let sets = sets.iter().flat_map(|s| ["--set", s]);
    let mut command = crate::support::satex();
    command.args(["lint", "-f", "t.tex"]).args(sets).current_dir(dir);
    crate::support::said_within(&mut command, &dir.join("said"), Duration::from_secs(bound))
}

/// Doubles a value `n` times by `@string`s that name each other.
fn doubling(n: usize) -> String {
    let mut bib = String::from("@string{s0 = \"0123456789abcdef\"}\n");
    (1..=n).for_each(|i| bib += &format!("@string{{s{i} = s{} # s{}}}\n", i - 1, i - 1));
    bib + &format!("@article{{k, title = s{n}, author = \"A\", journal = \"J\", year = 2000}}\n")
}

/// Every input a document brings, under a small memory and a short time. A row: its name, the settings beside the
/// limits, the files, and what of the output names the bound (empty: the input is now read to its end). None may
/// panic, abort, be killed or go on.
#[test]
fn every_input_ends_and_names_its_limit() {
    let lua = |code: &str| format!("\\directlua{{{code}}}\\bye\n");
    let build = |code: &str| -> Vec<(String, String)> {
        vec![("t.tex".into(), "x\\bye\n".into()), ("build.lua".into(), code.into())]
    };
    let doc = |text: String| vec![("t.tex".to_string(), text)];
    let (plain, luatex) = ("kernel=plain", "engine=luatex");
    // Deep on one line: each level nests a scan, and the line's rest is as deep again behind a cut.
    let deep =
        |open: &str, close: &str| doc(format!("\\count1={}1 {}\n\\bye\n", open.repeat(50000), close.repeat(50000)));
    let alternatives = "(a|a?)".repeat(3000) + &"a".repeat(3000);
    let mut rows: Vec<(&str, Vec<&str>, Vec<(String, String)>, &str)> = vec![
        ("groups", vec![plain], doc("{".repeat(30000) + "x" + &"}".repeat(30000) + "\\bye\n"), "grouping levels=255"),
        (
            "boxes",
            vec![plain],
            doc("\\hbox{".repeat(30000) + "x" + &"}".repeat(30000) + "\\bye\n"),
            "grouping levels=255",
        ),
        ("number", vec![plain], deep("\\number", ""), "nesting-widened"),
        ("numexpr", vec![plain], deep("\\numexpr ", "\\relax "), "nesting-widened"),
        ("register", vec![plain], deep("\\count", ""), "nesting-widened"),
        ("names", vec![plain], deep("\\csname ", "\\endcsname "), "nesting-widened"),
        ("roman", vec![plain], doc("\\setbox0\\hbox{\\romannumeral 99999999999}\\bye\n".into()), ""),
        ("macro", vec![plain], doc("\\def\\a{0123456789}\\def\\d{\\edef\\a{\\a\\a}\\d}\\d\\bye\n".into()), "limit"),
        (
            "registers",
            vec![plain],
            doc((0..6000).map(|i| format!("\\expandafter\\newcount\\csname r{i}\\endcsname\n")).collect::<String>()
                + "\\bye\n"),
            "",
        ),
        (
            "match",
            vec![plain],
            doc(format!("\\message{{\\pdfmatch{{{alternatives}}}{{{}}}}}\\bye\n", "a".repeat(3000))),
            "",
        ),
        (
            "coroutine",
            vec![plain, luatex],
            doc(lua("coroutine.wrap(function() while true do end end)() tex.print('a')")),
            "lua.steps",
        ),
        (
            "caught",
            vec![plain, luatex],
            doc(lua("while true do pcall(function() while true do end end) end")),
            "lua.steps",
        ),
        (
            "finalizer",
            vec![plain, luatex],
            doc(lua(
                "setmetatable({}, {__gc = function() while true do end end}) for i = 1, 1000000 do local t = {} end",
            )),
            "lua.steps",
        ),
        (
            "pattern",
            vec![plain, luatex],
            doc(lua("tex.print(string.find(string.rep('a', 100000), '.-.-.-.-b') or 0)")),
            "lua.steps",
        ),
        (
            "print",
            vec![plain, luatex],
            doc(lua("while true do tex.print(string.rep('a', 100000)) end")),
            "limits.memory",
        ),
        (
            "caught memory",
            vec![plain, luatex],
            doc(lua("local ok = pcall(string.rep, 'a', 1000000000) tex.print(ok and 'y' or 'n')")),
            "limits.memory",
        ),
        (
            "caught growth",
            vec![plain, luatex],
            doc(lua(
                "local ok = pcall(function() local s = 'a' while true do s = s .. s end end) tex.print(ok and 'y' or 'n')",
            )),
            "limits.memory",
        ),
        ("itself", vec![plain, luatex], doc(lua("local t = {} t[1] = t tex.print(t)")), ""),
        ("strings", vec![plain, luatex], doc(lua("local s = 'a' while true do s = s .. s end")), "limits.memory"),
        (
            "build loop",
            vec![plain, "l3build.seconds=1"],
            build("pcall(function() while true do end end)\n"),
            "l3build.seconds",
        ),
        (
            "build pattern",
            vec![plain, "l3build.seconds=1"],
            build("module = 'm' while true do pcall(string.find, string.rep('a', 1e5), '.-.-.-b') end\n"),
            "l3build.seconds",
        ),
        (
            "build memory",
            vec![plain],
            build("local t = {} for i = 1, 200 do t[i] = string.rep(string.char(64 + i % 60), 20 * 2^20) end\n"),
            "not enough memory",
        ),
    ];
    if crate::support::installed() {
        crate::support::warm_suite_kernel();
        let cites = "\\documentclass{article}\\begin{document}\\cite{k}\\bibliographystyle{plain}\\bibliography{t}\
                     \\end{document}\n";
        rows.push(("database", vec![], vec![("t.tex".into(), cites.into()), ("t.bib".into(), doubling(60))], ""));
    }
    // The documents' own work is bounded here. A kernel built first is more than they may take.
    crate::support::warm_kernel("x\\bye\n", &[plain]);
    crate::support::warm_kernel("x\\bye\n", &[plain, luatex]);
    let mut wrong = Vec::new();
    for (name, sets, files, says) in rows {
        let files: Vec<(&str, &str)> = files.iter().map(|(f, t)| (f.as_str(), t.as_str())).collect();
        let dir = scratch(&name.replace(' ', "-"), &files);
        let sets: Vec<&str> = sets.into_iter().chain(["limits.memory=256MiB", "limits.seconds=10"]).collect();
        let (code, said) = lint(&dir, &sets, 40);
        let ended = matches!(code, Some(0 | 1)) && !said.contains("satex hit a bug");
        if !ended || !said.contains(says) {
            wrong.push(format!(
                "{name}: {code:?}, expected {says:?} in: {}",
                said.chars().take(600).collect::<String>()
            ));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Intuition: how long a file is is known before it is read. Pins: a sparse 3.5 GB `big.tex` was read whole to look
/// for an archive's mark, and a named pipe called `t.bib` held a run up for good.
#[test]
fn a_file_too_long_is_named_and_left_out() {
    let dir = scratch("file", &[("t.tex", "\\input long \\input pipe \\bye\n")]);
    std::fs::File::create(dir.join("long.tex")).unwrap().set_len(3 << 30).unwrap();
    #[cfg(unix)]
    assert!(std::process::Command::new("mkfifo").arg(dir.join("pipe.tex")).status().unwrap().success());
    let sets = ["kernel=plain", "limits.memory=256MiB", "limits.file=16MiB"];
    let (code, said) = lint(&dir, &sets, 40);
    assert!(matches!(code, Some(0 | 1)) && said.contains("longer than limits.file (16.0 MiB)"), "{code:?}: {said}");
    std::fs::rename(dir.join("long.tex"), dir.join("t.tex")).unwrap();
    let (code, said) = lint(&dir, &sets, 40);
    assert!(code == Some(1) && said.contains("limits.file"), "{code:?}: {said}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Intuition: a folder of someone else's may hold a named pipe under any name satex reads, and opening one waits for
/// its writer. A row: the command, the pipe, what is said. Pins two waits for ever: `lint` hashing a pipe `t.aux`, and
/// a main file that is a pipe, taken for one the user feeds. One that is fed is still read.
#[cfg(unix)]
#[test]
fn a_pipe_in_the_folder_holds_nothing_up() {
    if !crate::support::installed() || satex::project::paths::which("mkfifo").is_err() {
        return;
    }
    let text = "\\documentclass{article}\n\\usepackage{graphicx}\n\\begin{document}\nx\\ref{a}\\cite{b}\n\\input{part}\n\
                \\includegraphics{fig.png}\n\\bibliography{refs}\n\\end{document}\n";
    let (lint, compile) = (&["lint"][..], &["compile", "--set", "compile.explain=false"][..]);
    let (refused, unfed) = ("is not read: no regular file", "a pipe that nothing writes to");
    let rows = [
        (lint, "t.aux", refused),
        (lint, "t.tex", unfed),
        (compile, "t.tex", unfed),
        (lint, "part.tex", refused),
        (lint, "refs.bib", ""),
        (lint, "fig.png", ""),
        (lint, "satex.yaml", ""),
        (lint, "latexmkrc", ""),
        (lint, "Makefile", ""),
        (lint, "other.tex", ""),
        (lint, "fed", ""),
    ];
    let mut wrong = Vec::new();
    for (args, pipe, says) in rows {
        let dir = scratch(&format!("pipe-{}-{pipe}", args[0]), &[("t.tex", text)]);
        let _ = std::fs::remove_file(dir.join(pipe));
        assert!(std::process::Command::new("mkfifo").arg(dir.join(pipe)).status().unwrap().success());
        let fed = pipe == "fed";
        if fed {
            let to = dir.join(pipe);
            // ends with the test at the latest: a run that never opens the pipe leaves the thread waiting
            std::thread::spawn(move || std::fs::write(to, "\\undefinedhere\n"));
        }
        let mut command = crate::support::satex();
        command.args(args).args(["-f", if fed { "fed" } else { "t.tex" }]).current_dir(&dir);
        let (code, said) = crate::support::said_within(&mut command, &dir.join("said"), Duration::from_secs(40));
        if code.is_none() || !said.contains(says) || fed && !said.contains("undefinedhere") {
            wrong.push(format!("{} {pipe}: {code:?}, expected {says:?} in: {said}", args[0]));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Intuition: linting a folder is no word of trust in it, so its `build.lua` learns what its bundle holds and nothing
/// else. Pins: it read any file by path or link, and the environment, into settings that reports print.
#[test]
fn build_lua_sees_its_bundle_only() {
    let outside = scratch("outside", &[("secret.txt", "marker-7f3a")]);
    let dir = scratch(
        "bundle",
        &[
            ("inside.txt", "inside-1"),
            (
                "build.lua",
                "local function get(p) local f = io.open(p) if f and f.read then local t = f:read('a') f:close() return t end \
                 return 'none' end\n\
                 module = get('inside.txt')\n\
                 bundle = get('../satex-bounds-outside/secret.txt')\n\
                 ctanpkg = get('link.txt')\n\
                 ctanzip = os.getenv('PATH')\n\
                 typesetexe = tostring(fileexists('../satex-bounds-outside/secret.txt'))\n\
                 local names = {} for n in lfs.dir('.') do names[#names + 1] = n end table.sort(names)\n\
                 sourcefiles = names\n\
                 stdengine = tostring(lfs.attributes('inside.txt', 'size')) .. os.type\n",
            ),
        ],
    );
    #[cfg(unix)]
    std::os::unix::fs::symlink(outside.join("secret.txt"), dir.join("link.txt")).unwrap();
    #[cfg(not(unix))]
    std::fs::write(dir.join("link.txt"), "none").unwrap();
    let settings = satex::project::config::L3buildConfig::default();
    let config = L3build::read(&dir, &settings).expect("build.lua is read");
    assert_eq!((config.how, config.string("module")), ("run", Some("inside-1")));
    assert_eq!([config.string("bundle"), config.string("ctanpkg")], [Some("none"); 2]);
    assert_ne!(config.string("ctanzip"), std::env::var("PATH").ok().as_deref());
    assert_eq!(config.string("typesetexe"), Some("false"));
    assert_eq!(
        config.list("sourcefiles"),
        [".", "..", "build.lua", "inside.txt", "link.txt"].map(String::from).to_vec()
    );
    assert!(config.string("stdengine").is_some_and(|s| s.starts_with('8')), "{:?}", config.string("stdengine"));
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&outside);
}

/// `os.getenv` answers what the build of a document is known to depend on, and no other name. Pins: `\directlua`
/// printed any variable, a CI token too, into the findings. luaotfload's own are answered: it stopped at its first one, and
/// every LuaLaTeX kernel stood on what it left.
#[test]
fn lua_sees_the_environment_only_where_named() {
    let cfg = |names: Option<&str>| {
        let mut cfg = crate::support::bare();
        cfg.engine = Some(satex::project::config::Engine::LuaTeX);
        if let Some(name) = names {
            cfg.lua.environment = vec![name.into()];
        }
        cfg
    };
    let seen = |cfg| {
        let source = "\\catcode`\\{=1 \\catcode`\\}=2 \\edef\\R{\\directlua{tex.sprint(os.getenv('PATH') and 'seen' or 'none')}}\n";
        let analysis = satex::analysis::machine::Machine::analyze(source, None, &cfg);
        let body = crate::support::last_body(&analysis, "R");
        [body.contains("seen"), body.contains("none")]
    };
    assert_eq!(seen(cfg(None)), [false, false], "unknown");
    assert_eq!(seen(cfg(Some("PATH"))), [true, false]);
    let shown = satex::plugins::lua::run::LuaConfig::default();
    assert!(shown.shows("TEXINPUTS") && shown.shows("LUAOTFLOAD_TRACE_SUBMODULES"));
    assert!(!["HOME", "GITHUB_TOKEN", "TE"].iter().any(|n| shown.shows(n)));
}

/// What a run may do stays: a loop, a coroutine, a finalizer, a pattern and a file of ordinary size give their result.
/// Pins the limits above to the work they are for.
#[test]
fn ordinary_lua_runs_to_its_end() {
    let code = "local s = 0 for i = 1, 100000 do s = s + i end \
                local c = coroutine.wrap(function() for i = 1, 3 do coroutine.yield(i) end end) s = s + c() + c() \
                setmetatable({}, {__gc = function() end}) for i = 1, 100000 do local t = {} end \
                local t = {} for w in string.gmatch(string.rep('ab ', 1000), '[a-z]+') do table.insert(t, w) end \
                tex.sprint(s .. '/' .. #t)";
    let source = format!("\\catcode`\\{{=1 \\catcode`\\}}=2 \\edef\\R{{\\directlua{{{code}}}}}\n");
    let mut cfg = crate::support::bare();
    cfg.engine = Some(satex::project::config::Engine::LuaTeX);
    let analysis = satex::analysis::machine::Machine::analyze(&source, None, &cfg);
    assert_eq!(crate::support::last_body(&analysis, "R"), "5000050003/1000");
}

/// Intuition: a picture's header is read, never followed in a circle. Pins: a DOS EPS whose PostScript section is the
/// file itself never ended, and a box of the largest integers overflowed.
#[test]
fn a_picture_that_names_itself_has_no_size() {
    use satex::engine::pdfbox::eps_page_size;
    let mut eps = b"\xC5\xD0\xD3\xC6".to_vec();
    eps.extend(0u32.to_le_bytes());
    eps.extend(64u32.to_le_bytes());
    eps.resize(64, 0);
    assert_eq!(eps_page_size(&eps), None);
    assert_eq!(eps_page_size(b"%!PS\n%%BoundingBox: -9223372036854775808 0 9 9\n"), None);
    let text = b"%!PS\n%%BoundingBox: 0 0 72 36\n";
    let mut eps = b"\xC5\xD0\xD3\xC6".to_vec();
    eps.extend(32u32.to_le_bytes());
    eps.extend((text.len() as u32).to_le_bytes());
    eps.resize(32, 0);
    eps.extend(text);
    assert_eq!(eps_page_size(&eps), eps_page_size(text));
    assert!(eps_page_size(text).is_some());
}

/// Intuition: what a PDF unpacks to is one sum over its streams. Pins: 64 object streams of 6 kB kept 350 MB, and
/// more streams kept more.
#[test]
fn a_pdf_unpacks_to_one_bound() {
    let page = "1 0 obj <</Type/Catalog/Pages 2 0 R>> endobj 2 0 obj <</Type/Pages/Kids[3 0 R]/Count 1>> endobj \
                3 0 obj <</Type/Page/MediaBox[0 0 72 36]>> endobj ";
    let pdf = |streams: usize, mb: usize| {
        let mut body = b"0 0 ".to_vec();
        body.resize(mb << 20, b' ');
        let packed = miniz_oxide::deflate::compress_to_vec_zlib(&body, 9);
        let mut out = format!("%PDF-1.5\n{page}").into_bytes();
        for i in 0..streams {
            let n = 10 + i;
            out.extend(
                format!("{n} 0 obj <</Type/ObjStm/N 1/First 4/Filter/FlateDecode/Length {}>> stream\n", packed.len())
                    .bytes(),
            );
            out.extend(&packed);
            out.extend(b"\nendstream endobj ");
        }
        out.extend(b"trailer <</Root 1 0 R>>");
        out
    };
    let size = |pdf: &[u8]| satex::engine::pdfbox::page_box(pdf, "media", 1);
    assert!(size(&pdf(2, 1)).is_some(), "an ordinary file has its size");
    assert_eq!(size(&pdf(400, 8)), None, "past the bound nothing is known");
}

/// Intuition: a PDF's values are read where they stand. Pins: a filter named by an object whose string never ends
/// sliced past it, and an array naming one large object over and over copied it each time.
#[test]
fn a_filter_of_a_pdf_is_read_in_place() {
    let pdf = |named: &str, filter: &str| {
        format!(
            "%PDF-1.5\n6 0 obj {named}\nendobj\n5 0 obj << /Type /ObjStm /N 0 /First 0 /Filter {filter} >> stream\n\
             x\nendstream endobj\ntrailer << /Root 2 0 R >>\n"
        )
    };
    for open in ["(x", "[ (x", "<6", "[ <6", "(\\"] {
        assert_eq!(satex::engine::pdfbox::page_box(pdf(open, "6 0 R").as_bytes(), "media", 1), None, "{open}");
    }
    let large = format!("({})", "x".repeat(1 << 20));
    let repeated = pdf(&large, &format!("[{}]", "6 0 R ".repeat(4 << 10)));
    let document =
        "\\documentclass{article}\\usepackage{graphicx}\\begin{document}\\includegraphics{a.pdf}\\end{document}\n";
    let dir = scratch("pdf-filter", &[("t.tex", document), ("a.pdf", &repeated)]);
    let (_, said) = lint(&dir, &["limits.memory=1GB"], 120);
    assert!(!said.contains("limits.memory") && !said.contains("satex hit a bug"), "{said}");
}

/// Intuition: an entry counts by what it writes, not by what it says of itself. Pins: 100 stored entries over one
/// payload, each declared empty, wrote 100 MB under a limit of 50.
#[test]
fn a_zip_entry_is_as_long_as_it_says() {
    let zip = |declared: u32| {
        let data = [b'x'; 64];
        let mut out = b"PK\x03\x04".to_vec();
        out.resize(30, 0);
        out.extend(data);
        let start = out.len() as u32;
        for i in 0..20u8 {
            let mut entry = b"PK\x01\x02".to_vec();
            entry.resize(46, 0);
            entry[20..24].copy_from_slice(&(data.len() as u32).to_le_bytes());
            entry[24..28].copy_from_slice(&declared.to_le_bytes());
            entry[28] = 1;
            entry.push(b'a' + i);
            out.extend(entry);
        }
        let mut end = b"PK\x05\x06".to_vec();
        end.resize(22, 0);
        end[10] = 20;
        end[16..20].copy_from_slice(&start.to_le_bytes());
        out.extend(end);
        out
    };
    let unzip = |zip: &[u8], most: u64| {
        let mut cfg = crate::support::config().templates;
        cfg.max_bytes = bytesize::ByteSize::b(most);
        satex::lsp::templates::unzip(zip, &cfg)
    };
    assert!(unzip(&zip(0), 1 << 20).is_err_and(|e| e.contains("damaged")));
    assert!(unzip(&zip(64), 1000).is_err_and(|e| e.contains("unpacks to more")));
    assert_eq!(unzip(&zip(64), 1280).unwrap().len(), 20);
}

/// Intuition: a constant is looked up by name and the last of a name counts (bibtex.web), and what values expand to
/// is bounded over the database. Pins: 60 doubling `@string`s, and 60000 constants searched one by one.
#[test]
fn constants_expand_within_a_bound() {
    use satex::plugins::bib::database;
    let title = |bib: &str| database([bib], &[("J".into(), "style".into())]).0.remove(0).title;
    assert_eq!(title("@string{a = \"x\"}\n@string{A = a # \"y\"}\n@book{k, title = a # j # { z}}"), "xystyle z");
    assert_eq!(title(&doubling(60)), "s60", "kept as written");
    assert_eq!(title(&doubling(4)).len(), 16 * 16);
    let start = crate::support::worked();
    let mut many: String = (0..60000).map(|i| format!("@string{{n{i} = \"v{i}\"}}\n")).collect();
    (0..2000).for_each(|i| many += &format!("@book{{k{i}, title = n{i} # n{}}}\n", 59999 - i));
    assert_eq!(database([many.as_str()], &[]).0[1].title, "v1v59998");
    let took = crate::support::worked() - start;
    assert!(took.as_secs() < 5, "{took:?}");
}

/// Intuition: a cache is a file like any other and may be damaged on its way. Pins: a flipped bit that still decoded
/// made every later run end in a slice out of range.
#[test]
fn a_damaged_kernel_cache_is_built_again() {
    if !crate::support::installed() {
        return;
    }
    let dir = scratch("flip", &[("t.tex", "\\undefinedhere\\bye\n")]);
    let cache = dir.join("cache");
    let run = || {
        let out = crate::support::satex()
            .args(["lint", "-f", "t.tex", "--set", "kernel=plain", "--set", "cache.document=false"])
            .env("SATEX_CACHE", &cache)
            .current_dir(&dir)
            .output()
            .unwrap();
        (out.status.code(), String::from_utf8_lossy(&out.stdout).into_owned())
    };
    let clean = run();
    let formats = || {
        let all = std::fs::read_dir(&cache).unwrap().map(|e| e.unwrap().path());
        let mut all: Vec<PathBuf> =
            all.filter(|p| p.file_name().unwrap().to_string_lossy().starts_with("format-")).collect();
        all.retain(|p| p.extension().is_some_and(|e| e == "postcard"));
        all
    };
    let [format] = &formats()[..] else { panic!("one kernel cache: {:?}", formats()) };
    let good = std::fs::read(format).unwrap();
    for k in 1..=8 {
        let mut bad = good.clone();
        let at = bad.len() * k / 9;
        bad[at] ^= 1 << (k % 8);
        std::fs::write(format, &bad).unwrap();
        assert_eq!(run(), clean, "flipped at {at}");
        assert_eq!(std::fs::read(format).unwrap(), good, "built again");
    }
    let _ = std::fs::remove_dir_all(&dir);
}
