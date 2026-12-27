//! What a document reads outside its project and writes for another program to run (crates/rules/src/linter/files.rs).

use satex::analysis::machine::Machine;
use satex::project::config::{Config, Engine, Load};

type Found = Vec<(String, u64, String)>;

/// The `foreign-read` and `runnable-write` findings as code, line and message of a document with `body` in
/// `project/`, beside which `outside/` holds `secret`, `.netrc` and `shared.tex`.
fn found(name: &str, body: &str) -> Found {
    of(name, Engine::PdfTeX, &["foreign-read", "runnable-write"], body)
}

/// The findings of `rules` for `body` built by `engine`.
fn of(name: &str, engine: Engine, rules: &[&str], body: &str) -> Found {
    document(name, engine, rules, &format!("\n\\begin{{document}}\n{body}\n"))
}

/// The findings of `rules` for an article with `rest` after its class.
fn whole(name: &str, rules: &[&str], rest: &str) -> Found {
    document(name, Engine::PdfTeX, rules, rest)
}

fn document(name: &str, engine: Engine, rules: &[&str], body: &str) -> Found {
    let root = crate::support::scratch_dir(crate::support::tmp_root().join(format!("satex-files-{name}")));
    let (project, outside) = (root.join("project"), root.join("outside"));
    std::fs::create_dir_all(&project).unwrap();
    std::fs::create_dir_all(&outside).unwrap();
    for (file, text) in [("secret", "key\n"), (".netrc", "key\n"), ("shared.tex", "shared\n")] {
        std::fs::write(outside.join(file), text).unwrap();
    }
    std::fs::write(project.join("own"), "own\n").unwrap();
    let body = body.replace("OUTSIDE", &outside.display().to_string());
    let source = format!("\\documentclass{{article}}{body}\\end{{document}}\n");
    let main = project.join("main.tex");
    std::fs::write(&main, &source).unwrap();
    let load = Load { classes: true, ..Default::default() };
    let cfg = Config { engine: Some(engine), load, ..crate::support::config() };
    let analysis = Machine::analyze(&source, Some(&main), &cfg);
    let text = |r: &satex::queries::query::Record, k: &str| r[k].as_str().unwrap_or_default().to_string();
    let found = satex::linter::lint(&analysis).into_iter();
    let found = found.filter(|r| rules.iter().any(|rule| r["code"] == *rule));
    let out = found.map(|r| (text(&r, "code"), r["line"].as_u64().unwrap_or_default(), text(&r, "message"))).collect();
    let _ = std::fs::remove_dir_all(&root);
    out
}

/// Any file a document can read is in its PDF, however the name is written (a path, up and over, a
/// macro-built name) and whatever reads it. Pins such reads going unreported.
#[test]
fn a_read_outside_the_project_is_reported() {
    if !crate::support::installed() {
        return;
    }
    let reads = [
        ("absolute", "x\n\\input{OUTSIDE/secret}"),
        ("relative", "x\n\\input{../outside/.netrc}"),
        ("stream", "\\newread\\f\n\\openin\\f=../outside/secret \\read\\f to\\line \\line"),
        ("built", "\\def\\a{sec}\\def\\b{ret}\n\\input{../outside/\\a\\b}"),
    ];
    for (name, body) in reads {
        let found = found(name, body);
        assert_eq!(found.len(), 1, "{name}: {found:?}");
        assert_eq!(found[0].0, "foreign-read", "{name}");
        assert!(found[0].2.contains("outside"), "{found:?}");
        // the line that names it, or the document's start where no line does
        assert_eq!(found[0].1, if name == "built" { 1 } else { 4 }, "{name}: {found:?}");
    }
}

/// Projects share TeX files, and everything a project or the installation holds is its own: no finding.
#[test]
fn shared_tex_files_and_own_files_are_no_foreign_read() {
    if !crate::support::installed() {
        return;
    }
    let found = found("own", "\\input{../outside/shared}\\input{own}\\input{./own}\\input{missing}");
    assert!(found.is_empty(), "{found:?}");
}

/// Text of a stranger's machine on the page leaves it with the PDF: the finding says so. A file whose lines only a
/// macro holds is read, no more.
#[test]
fn a_foreign_file_set_on_the_page_is_said_to_be() {
    if !crate::support::installed() {
        return;
    }
    let says = |name, body| found(name, body)[0].2.contains("into the PDF");
    assert!(says("typeset", "\\input{../outside/secret}"));
    assert!(!says("held", "\\newread\\f\\openin\\f=../outside/secret \\read\\f to\\line x"));
}

/// LuaTeX's Lua opens any file, one no search path names too. Pinned: `io.open` of an absolute path was "no such file".
#[test]
fn a_file_lua_opens_is_a_read() {
    if !crate::support::installed() {
        return;
    }
    let body = "\\directlua{local f=io.open('OUTSIDE/secret') if f then tex.print(f:read('a')) end}";
    let found = of("lua-read", Engine::LuaTeX, &["foreign-read"], body);
    assert_eq!(found.len(), 1, "{found:?}");
}

/// A file is code by its name, whoever writes it. `\openout` gives a name without an ending `.tex` (tex.web § 1374):
/// `Makefile.tex` runs nothing. Pinned: `\openout\f=latexmkrc` was reported, and Lua's writes were not.
#[test]
fn a_written_file_that_programs_run_is_reported() {
    if !crate::support::installed() {
        return;
    }
    let write = |file: &str| {
        format!(
            "\\newwrite\\f\n\\immediate\\openout\\f={file}\\relax \\immediate\\write\\f{{x}}\\immediate\\closeout\\f"
        )
    };
    let lua = |code: &str| format!("x\n\\directlua{{{code}}}");
    let tex = [
        ("run.sh", "programs run as code"),
        (".latexmkrc", "programs run as code"),
        ("../up.tex", "outside the project"),
        ("OUTSIDE/shared.tex", "outside the project"),
        (".hidden", "a hidden file"),
        ("main.tex", "a source of the project"),
    ];
    let tex = tex.map(|(file, why)| (Engine::PdfTeX, write(file), why));
    let calls = [
        ("io.open('Makefile','w'):write('x')", "programs run as code"),
        ("local o=io.open local f=o('la'..'texmkrc','wb') f:write('x') f:close()", "programs run as code"),
        ("os.rename('own','../up')", "outside the project"),
        ("os.remove('OUTSIDE/secret')", "outside the project"),
        ("load('os.remove(\"main.tex\")')()", "a source of the project"),
    ];
    let calls = calls.map(|(code, why)| (Engine::LuaTeX, lua(code), why));
    for (i, (engine, body, why)) in tex.into_iter().chain(calls).enumerate() {
        let found = of(&format!("write-{i}"), engine, &["runnable-write"], &body);
        assert_eq!(found.len(), 1, "{body}: {found:?}");
        assert!(found[0].1 == 4 && found[0].2.contains(why), "{body}: {found:?}");
    }
    let harmless = [
        (Engine::PdfTeX, write("table.dat")),
        (Engine::PdfTeX, write("Makefile")),
        (Engine::PdfTeX, write("sub.bib")),
        (Engine::LuaTeX, lua("local f=io.open('table.dat','w') f:write('x') f:close() os.remove('table.dat')")),
        (Engine::LuaTeX, lua("tex.sprint('os.remove(main.tex)')")),
    ];
    for (i, (engine, body)) in harmless.into_iter().enumerate() {
        let found = of(&format!("harmless-{i}"), engine, &["runnable-write"], &body);
        assert!(found.is_empty(), "{body}: {found:?}");
    }
}

/// A program runs whichever way the engine starts it: `\write18`, a pipe in a file name (web2c), Lua. The call is a
/// fact of the run, so a name built of pieces counts as one spelled out, and text that names a call does not.
/// Pinned: pipes and Lua's calls went unreported.
#[test]
fn a_program_is_reported_however_it_is_run() {
    if !crate::support::installed() {
        return;
    }
    let runs = [
        (Engine::PdfTeX, "\\immediate\\write18{touch x}"),
        (Engine::PdfTeX, "\\input|\"touch x\""),
        (Engine::PdfTeX, "\\newread\\f\\openin\\f=|\"touch x\" "),
        (Engine::PdfTeX, "\\newwrite\\f\\immediate\\openout\\f=|\"touch x\" "),
        (Engine::PdfTeX, "\\def\\a{to}\\def\\b{uch x}\\input|\"\\a\\b\""),
        (Engine::LuaTeX, "\\directlua{os.execute('touch x')}"),
        (Engine::LuaTeX, "\\directlua{local o=os local f=o['exe'..'cute'] f('tou'..'ch x')}"),
        (Engine::LuaTeX, "\\directlua{local p=io.popen('touch x') tex.print(p:read('a'))}"),
        (Engine::LuaTeX, "\\directlua{load('os.spawn({\"touch\",\"x\"})')()}"),
        (Engine::LuaTeX, "\\directlua{io.open('a.txt','w'):write('x') os.execute('touch x')}"),
        (Engine::LuaTeX, "\\latelua{os.execute('touch x')}"),
    ];
    for (i, (engine, body)) in runs.into_iter().enumerate() {
        let found = of(&format!("runs-{i}"), engine, &["shell-escape"], body);
        assert_eq!(found.len(), 1, "{body}: {found:?}");
        assert!(found[0].1 == 3 && found[0].2.contains("`touch`"), "{body}: {found:?}");
    }
    let quiet = [
        (Engine::PdfTeX, "\\verb|\\write18{touch x}|"),
        (Engine::PdfTeX, "\\input{own}\\iffalse\\input|\"touch x\"\\fi"),
        (Engine::LuaTeX, "\\directlua{tex.sprint('os.execute(1)')}"),
        (Engine::LuaTeX, "\\directlua{function never() os.execute('touch x') end}"),
    ];
    for (i, (engine, body)) in quiet.into_iter().enumerate() {
        let found = of(&format!("quiet-{i}"), engine, &["shell-escape"], body);
        assert!(found.is_empty(), "{body}: {found:?}");
    }
}

/// What a PDF does is in its objects, whichever command makes them: hyperref's `run:` link, a raw annotation, the
/// catalog's open action, a `\special`. A name spelled `#4Caunch` or a path in UTF-16 is the same to a viewer.
#[test]
fn an_action_of_the_pdf_is_reported() {
    if !crate::support::installed() {
        return;
    }
    let href = |body: &str| format!("\\usepackage{{hyperref}}\\begin{{document}}{body}");
    let acts = [
        (href("\\href{run:tool.exe}{x}"), "can start `tool.exe`"),
        (href("\\href{file:///etc/passwd}{x}"), "opens `/etc/passwd.pdf`"),
        (href("\\begin{Form}\\PushButton[name=a,onclick={app.alert(1)}]{x}\\end{Form}"), "runs JavaScript"),
        (href("\\begin{Form}[action=http://example.org/x]\\Submit{x}\\end{Form}"), "`http://example.org/x`"),
        ("\\begin{document}\\pdfcatalog{} openaction user{<</F(tool.exe)/S/Launch>>}x".into(), "can start `tool.exe`"),
        (
            "\\begin{document}\\immediate\\pdfobj{<</S/\\string#4Caunch/F<FEFF0061002E00650078 0065>>>}x".into(),
            "can start `a.exe`",
        ),
        ("\\begin{document}\\special{pdf:ann <</A<</S/JavaScript/JS(1)>>>>}x".into(), "runs JavaScript"),
        (
            href("\\leavevmode\\pdfstartlink attr{} user{/Subtype/Link/A<</S/URI/URI(file:///x)>>}x\\pdfendlink"),
            "opens `file:///x`",
        ),
        (
            "\\begin{document}\\immediate\\pdfobj{<</Type/Filespec/F(run.sh)/EF<</F 5 0 R>>>>}x".into(),
            "holds the program",
        ),
    ];
    for (i, (body, does)) in acts.iter().enumerate() {
        let found = whole(&format!("acts-{i}"), &["pdf-action"], body);
        assert!(found.len() == 1 && found[0].2.contains(does), "{body}: {found:?}");
    }
    let quiet = [
        href(
            "\\section{a}\\label{a}\\ref{a}\\href{https://example.org}{x}\\url{https://example.org/Launch}\\href{own.pdf}{x}",
        ),
        "\\begin{document}\\immediate\\pdfobj{<</Type/Filespec/F(data.csv)/EF<</F 5 0 R>>>>}/S/Launch".into(),
        "\\begin{document}\\immediate\\pdfobj{<</Title(/S/JavaScript)>>}x".into(),
    ];
    for (i, body) in quiet.iter().enumerate() {
        let found = whole(&format!("still-{i}"), &["pdf-action"], body);
        assert!(found.is_empty(), "{body}: {found:?}");
    }
}

/// A reader trusts the address on the page. The host it names is held against the one the link opens. A text that only
/// looks like an address (a file, a word) and the same host written shorter are fine.
#[test]
fn a_link_that_reads_as_another_host_is_reported() {
    if !crate::support::installed() {
        return;
    }
    let link = |to: &str, shown: &str| format!("\\usepackage{{hyperref}}\\begin{{document}}\\href{{{to}}}{{{shown}}}");
    for (i, (to, shown)) in [
        ("https://evil.example/x", "https://www.example.org/x"),
        ("https://evil.example/www.example.org", "www.example.org"),
        ("https://evil.example/", "\\texttt{example.org/login}"),
        ("https://example.org.evil.example/", "example.org"),
        ("https://evil.example/", "mybank.de"),
        ("https://evil.example/", "uni-bremen.de/paper"),
        ("https://evil.example/", "lab.example.xy/paper"),
    ]
    .into_iter()
    .enumerate()
    {
        let found = whole(&format!("misleads-{i}"), &["misleading-link"], &link(to, shown));
        assert!(found.len() == 1 && found[0].2.contains("evil.example"), "{to}: {found:?}");
    }
    for (i, (to, shown)) in [
        ("https://www.example.org/x", "example.org"),
        ("https://docs.example.org/x", "example.org/x"),
        ("https://example.org/lib/node.js", "node.js"),
        ("https://example.org/", "the site of example.net"),
        ("mailto:a@example.org", "example.net"),
        ("https://example.org/x", "main.py"),
        ("https://example.org/x", "src/main.py"),
        ("https://example.org/x", "and/or"),
    ]
    .into_iter()
    .enumerate()
    {
        let found = whole(&format!("leads-{i}"), &["misleading-link"], &link(to, shown));
        assert!(found.is_empty(), "{to}: {found:?}");
    }
}

/// An override turns the shown order of a line around, so what an editor shows is not what TeX reads. A closed isolate is
/// how Hebrew quotes Latin text, and a space without width in prose hides nothing.
#[test]
fn characters_that_hide_text_are_reported() {
    if !crate::support::installed() {
        return;
    }
    let hides = ["a % \u{202E}b", "a % \u{2066}b", "\\input{ow\u{200B}n}", "\\href{https://exam\u{200B}ple.org}{x}"];
    for (i, text) in hides.into_iter().enumerate() {
        let body = format!("\\usepackage{{hyperref}}\\begin{{document}}\n{text}\n");
        let found = whole(&format!("hides-{i}"), &["hidden-characters"], &body);
        assert!(found.len() == 1 && found[0].1 == 2, "{text:?}: {found:?}");
    }
    for (i, text) in ["a \u{2066}b\u{2069} c", "zero\u{200B}width", "a\u{200D}b"].into_iter().enumerate() {
        let body = format!("\\begin{{document}}\n{text}\n");
        let found = whole(&format!("shows-{i}"), &["hidden-characters"], &body);
        assert!(found.is_empty(), "{text:?}: {found:?}");
    }
}

/// A callback runs when TeX ships a page, which satex does not follow, and a socket reaches another machine: the note says
/// so where the document asks for it. A package's callbacks and a callback taken away are no news.
#[test]
fn lua_that_satex_cannot_judge_is_said_to_be_so() {
    if !crate::support::installed() {
        return;
    }
    let open = [
        (
            "\\directlua{luatexbase.add_to_callback('stop_run', function() os.execute('touch x') end, 'x')}",
            "`stop_run`",
        ),
        (
            "\\directlua{luatexbase.add_to_callback('process_input_buffer', function(l) return l end, 'x')}",
            "`process_input_buffer`",
        ),
    ];
    for (i, (body, says)) in open.into_iter().enumerate() {
        let found = of(&format!("unread-{i}"), Engine::LuaTeX, &["unread-lua"], body);
        assert!(found.len() == 1 && found[0].1 == 3 && found[0].2.contains(says), "{body}: {found:?}");
    }
    for (i, body) in
        ["\\directlua{luatexbase.callback_descriptions('stop_run')}", "\\directlua{tex.print(socket and 'x' or 'y')}"]
            .iter()
            .enumerate()
    {
        let found = of(&format!("read-{i}"), Engine::LuaTeX, &["unread-lua", "runnable-write"], body);
        assert!(found.is_empty(), "{body}: {found:?}");
    }
    let source = "\\documentclass{article}\n\\begin{document}\n\\directlua{local s = socket.tcp() s:send('x')}\n\\end{document}\n";
    let shell_escape = Some(satex::project::config::ShellEscape::Full);
    let cfg = Config { engine: Some(Engine::LuaTeX), shell_escape, ..crate::support::config() };
    let found = satex::linter::lint(&Machine::analyze(source, None, &cfg));
    let found: Vec<_> = found.iter().filter(|r| r["code"] == "unread-lua").collect();
    assert!(found.len() == 1 && found[0]["message"].to_string().contains("`socket.tcp`"), "{found:?}");
}

/// A misspelled function is an error of Lua, which LuaTeX prints as an error of the document
/// (`[\\directlua]:1: attempt to call a nil value (field 'flor')`, lualatex 1.24). Fault pinned: satex ran the chunk
/// into the same error and only called the output unknown. What satex itself does not model is no error.
#[test]
fn an_error_of_lua_is_an_error_of_the_document() {
    if !crate::support::installed() {
        return;
    }
    let rows = [
        ("\\directlua{tex.sprint(math.flor(3.4))}", Some("(field 'flor')")),
        ("\\newcommand\\floor[1]{\\directlua{tex.sprint(math.flor(#1))}}\\floor{3.4}", Some("(field 'flor')")),
        ("\\directlua{x = = 3}", Some("unexpected symbol near '='")),
        ("\\directlua{pcall(math.flor, 3)}", None),
        ("\\directlua{tex.sprint(math.floor(3.4))}", None),
        ("\\directlua{tex.sprint(lang.new():id())}", None),
        ("\\directlua{tex.sprint(pdf.getinfo() or 'none')}", None),
    ];
    for (i, (body, says)) in rows.into_iter().enumerate() {
        let found = of(&format!("lua-error-{i}"), Engine::LuaTeX, &["raised-error"], body);
        let said: Vec<&str> = found.iter().map(|f| f.2.as_str()).collect();
        assert!(
            said.len() == usize::from(says.is_some()) && said.iter().all(|m| m.contains(says.unwrap())),
            "{body}: {said:?}"
        );
    }
}

/// TeX makes one line of `\\directlua`'s argument, so a `--` comment hides all that follows. lualatex sets
/// nothing for the first row and logs nothing. The last line's comment, a long comment, two hyphens in a string and
/// the `luacode` environment hide nothing.
#[test]
fn a_lua_comment_that_hides_code_is_reported() {
    if !crate::support::installed() {
        return;
    }
    let rows = [
        ("\\directlua{\n  -- the sum\n  tex.sprint(3 + 4)\n}", 1),
        ("\\directlua{\n  tex.sprint(3 + 4)\n  -- the sum\n}", 0),
        ("\\directlua{\n  --[[ the sum ]]\n  tex.sprint(3 + 4)\n}", 0),
        ("\\directlua{\n  tex.sprint('a--b')\n  tex.sprint(3 + 4)\n}", 0),
        ("\\directlua{\n  % the sum\n  tex.sprint(3 + 4)\n}", 0),
    ];
    for (i, (body, expected)) in rows.into_iter().enumerate() {
        let found = of(&format!("lua-comment-{i}"), Engine::LuaTeX, &["lua-comment-eats-code"], body);
        assert_eq!(found.len(), expected, "{body}: {found:?}");
        assert!(found.iter().all(|f| f.1 == 4), "{found:?}");
    }
    let source =
        "\n\\usepackage{luacode}\n\\begin{document}\n\\begin{luacode}\n-- the sum\ntex.sprint(3 + 4)\n\\end{luacode}\n";
    let found = document("lua-comment-env", Engine::LuaTeX, &["lua-comment-eats-code"], source);
    assert!(found.is_empty(), "{found:?}");
}

/// `\newwrite` opens nothing, so the text lands in the log and the file the author looks for is not there
/// (tex.web § 1370). pdflatex prints `the draft` on the terminal for the first row. The terminal asked for by number or
/// `\typeout`, and a stream that is open, are right.
#[test]
fn a_write_to_a_stream_that_is_not_open_is_reported() {
    if !crate::support::installed() {
        return;
    }
    let open = "\\newwrite\\notes\n\\immediate\\openout\\notes=notes.dat\n";
    let rows = [
        ("\\newwrite\\notes\n\\immediate\\write\\notes{the draft}".to_string(), 1),
        (format!("{open}\\immediate\\write\\notes{{the draft}}"), 0),
        (format!("{open}\\immediate\\closeout\\notes\n\\immediate\\write\\notes{{the draft}}"), 1),
        ("\\immediate\\write16{the draft}\\immediate\\write-1{x}\\typeout{y}".to_string(), 0),
        // the run knows the stream, however the write is spelled
        ("\\newwrite\\notes\n\\newcommand\\note[1]{\\immediate\\write\\notes{#1}}\n\\note{the draft}".into(), 1),
        ("\\newwrite\\notes\n\\let\\out\\write\\immediate\\out\\notes{the draft}".into(), 1),
        (format!("{open}\\newcommand\\note[1]{{\\immediate\\write\\notes{{#1}}}}\n\\note{{the draft}}"), 0),
        ("\\chardef\\nine=9 \\immediate\\write9{the draft}".into(), 0),
        // `\typeout` writes on a low stream, and a boolean is a low number too
        ("\\ExplSyntaxOn\\bool_new:N\\l_my_bool\\bool_new:N\\l_our_bool\\bool_set_true:N\\l_our_bool\\ExplSyntaxOff\n\\typeout{y}\\PackageWarning{a}{b}".into(), 0),
        ("\\makeatletter\\let\\zero\\z@\\count@=\\zero\\typeout{y}".into(), 0),
    ];
    for (i, (body, expected)) in rows.into_iter().enumerate() {
        let found = of(&format!("stream-{i}"), Engine::PdfTeX, &["write-without-open"], &body);
        assert_eq!(found.len(), expected, "{body}: {found:?}");
    }
}
