//! Link rules: DOI spellings, URLs as written, the links a bibliography style prints (read from the run),
//! and whether a link still leads somewhere, checked against a local HTTP server.

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use satex::analysis::machine::Machine;
use satex::plugins::links::{doi, doi_key, doi_of_url, valid_doi};
use satex::project::config::{Config, Load};
use satex::queries::query::Record;

/// Every spelling of one DOI (each prefix, encoding, case, bracing, trailing mark) reads as the same DOI.
/// Pins the old reader, which kept `%2F`, braces, `doi:` with a space and a closing parenthesis, so one work was two.
#[test]
fn every_spelling_of_a_doi_reads_as_that_doi() {
    let dois = [
        "10.1000/xyz123",
        "10.1016/0010-0277(94)90043-4",
        "10.1002/(SICI)1097-4571(199806)49:8<693::AID-ASI4>3.0.CO;2-0",
        "10.12345.6/a_b.c",
    ];
    let prefixes = [
        "",
        "doi:",
        "DOI: ",
        "doi.org/",
        "https://doi.org/",
        "http://dx.doi.org/",
        "https://www.doi.org/",
        "<https://doi.org/",
    ];
    let suffixes = ["", ".", ",", ";", ">", " ", ")."];
    for d in dois {
        let forms = [
            d.to_string(),
            d.to_uppercase(),
            d.replace('/', "%2F"),
            d.replace('/', "%2f"),
            format!("{{{d}}}"),
            d.replace('_', "\\_"),
        ];
        for form in &forms {
            for prefix in prefixes {
                for suffix in suffixes {
                    // a closing mark after `)` of a DOI that ends in one is the DOI's own: not built
                    if suffix == ")." && d.ends_with(')') {
                        continue;
                    }
                    let spelled = format!("{prefix}{form}{suffix}");
                    let read = doi(&spelled).unwrap_or_else(|| panic!("no DOI in `{spelled}`"));
                    assert_eq!(doi_key(&read), doi_key(d), "`{spelled}`");
                    assert!(valid_doi(&read), "`{spelled}` reads as `{read}`");
                }
            }
        }
    }
}

/// What is no DOI is not read as one, and what reads as one but breaks the syntax is invalid.
/// Pins `10.` inside a host or a number taken for a DOI.
#[test]
fn what_is_no_doi() {
    for text in ["", "10.1000", "see 210.1000/x", "https://example.org/a10.1000/x", "10./x", "10.1000/"] {
        assert_eq!(doi(text), None, "`{text}`");
    }
    for text in ["10.12/x", "10.1234567890/x", "http://10.0.0.1/x", "10.1000/a b"] {
        assert!(doi(text).is_none_or(|d| !valid_doi(&d)), "`{text}`");
    }
}

/// A URL is a DOI's link only on the resolver's host or a subdomain of it, never on a host that merely contains its name.
/// Pins `notdoi.org` read as the resolver.
#[test]
fn resolver_links_name_their_doi() {
    let r = "https://doi.org/";
    assert_eq!(doi_of_url("https://dx.doi.org/10.1000/X", r).as_deref(), Some("10.1000/X"));
    assert_eq!(doi_of_url("http://doi.org/10.1000%2Fx", r).as_deref(), Some("10.1000/x"));
    assert_eq!(doi_of_url("doi:10.1000/x", r).as_deref(), Some("10.1000/x"));
    assert_eq!(doi_of_url("https://notdoi.org/10.1000/x", r), None);
    assert_eq!(doi_of_url("https://example.org/10.1000/x", r), None);
    assert_eq!(doi_of_url("http://127.0.0.1:9/10.1000/x", "http://127.0.0.1:9/").as_deref(), Some("10.1000/x"));
}

/// A document `body` with `preamble`, and `refs.bib` = `bib` when given, linted with
/// `adjust` applied to the configuration. Empty without a TeX installation.
fn lint(name: &str, preamble: &str, body: &str, bib: &str, adjust: impl Fn(&mut Config)) -> Vec<Record> {
    if !crate::support::installed() {
        return Vec::new();
    }
    let dir = crate::support::tmp_root().join(format!("satex-links-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    lint_at(&dir, preamble, body, bib, adjust)
}

/// [`lint`] in `dir`, which may hold other files of the document.
fn lint_at(dir: &std::path::Path, preamble: &str, body: &str, bib: &str, adjust: impl Fn(&mut Config)) -> Vec<Record> {
    let path = dir.join("doc.tex");
    let source = format!("\\documentclass{{article}}\n{preamble}\n\\begin{{document}}\n{body}\n\\end{{document}}\n");
    std::fs::write(&path, &source).unwrap();
    std::fs::write(dir.join("refs.bib"), bib).unwrap();
    // The suite's caches: a cache of the test's own would rebuild the kernel, article and biblatex per call (minutes).
    // No rule here is about caching.
    let mut cfg = Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() };
    adjust(&mut cfg);
    let analysis = Machine::analyze(&source, Some(&path), &cfg);
    let out = satex::linter::lint(&analysis);
    let _ = std::fs::remove_dir_all(dir);
    out
}

fn messages(found: &[Record], code: &str) -> Vec<String> {
    found.iter().filter(|r| r["code"] == code).map(|r| r["message"].as_str().unwrap_or_default().to_string()).collect()
}

const ENTRY: &str = "@article{a, author = {A. Author}, title = {T}, journal = {J}, year = {2020},\n  doi = {10.1000/xyz},\n  url = {https://doi.org/10.1000/XYZ},\n}\n";

fn biblatex(options: &str) -> String {
    format!("\\usepackage[{options}]{{biblatex}}\n\\addbibresource{{refs.bib}}")
}

/// The same link printed twice is reported where the style prints both (biblatex prints `doi` and `url` by default,
/// and the fix deletes the `url`). With `url=false` or `doi=false`, globally or per entry type, it is not reported.
/// Pins reading the options from the run (etoolbox's `bbx:url` toggle, the type options).
#[test]
fn biblatex_prints_doi_and_url_twice_only_when_both_options_are_on() {
    let cite = "\\cite{a}\n\\printbibliography";
    let on = lint("bl-on", &biblatex(""), cite, ENTRY, |_| {});
    if on.is_empty() {
        return;
    }
    assert_eq!(messages(&on, "redundant-url").len(), 1, "{on:#?}");
    let fix = on.iter().find(|r| r["code"] == "redundant-url").unwrap();
    assert_eq!(fix["applicability"], "unsafe");
    for (name, preamble) in [
        ("bl-url", biblatex("url=false")),
        ("bl-doi", biblatex("doi=false")),
        ("bl-type", format!("{}\n\\ExecuteBibliographyOptions[article]{{url=false}}", biblatex(""))),
    ] {
        let found = lint(name, &preamble, cite, ENTRY, |_| {});
        assert!(messages(&found, "redundant-url").is_empty(), "{name}: {found:#?}");
    }
    let per_entry = ENTRY.replace("year = {2020},", "year = {2020}, options = {url=false},");
    let found = lint("bl-entry", &biblatex(""), cite, &per_entry, |_| {});
    assert!(messages(&found, "redundant-url").is_empty(), "{found:#?}");
}

/// A link the style never prints is lost, and the finding names the option that shows it: with
/// `doi=false,url=false` one note names both options, with them on there is none.
/// Pins a `url`/`doi` silently dropped from the bibliography.
#[test]
fn biblatex_with_link_options_off_loses_the_link() {
    let cite = "\\cite{a}\n\\printbibliography";
    let off = lint("bl-off", &biblatex("doi=false,url=false"), cite, ENTRY, |_| {});
    if off.is_empty() {
        return;
    }
    let said = off.iter().find(|r| r["code"] == "unprinted-link").unwrap_or_else(|| panic!("{off:#?}"));
    assert_eq!(said["severity"], "info");
    let fix = said["fix"].as_str().unwrap_or_default();
    assert!(fix.contains("`doi=true`") && fix.contains("`url=true`"), "{fix}");
    let on = lint("bl-on2", &biblatex(""), cite, ENTRY, |_| {});
    assert!(messages(&on, "unprinted-link").is_empty(), "{on:#?}");
}

/// BibTeX with the installed `style` and `\cite{a}`.
fn bibtex(name: &str, style: &str, bib: &str) -> Vec<Record> {
    let body = format!("\\cite{{a}}\n\\bibliographystyle{{{style}}}\n\\bibliography{{refs}}");
    lint(name, "", &body, bib, |_| {})
}

/// What a `.bst` prints is what its function for the type reads: `plain.bst` reads neither `doi` nor `url`,
/// `plainnat.bst` and `abbrvnat.bst` both (the resolver link printed twice).
/// Pins naming styles instead of reading the style the run used. Skipped where the installation lacks a style.
#[test]
fn a_bst_prints_what_its_functions_read() {
    for style in ["plain", "unsrt"] {
        if !crate::support::installed_file_has(&format!("{style}.bst"), "") {
            continue;
        }
        let found = bibtex(&format!("bst-{style}"), style, ENTRY);
        assert_eq!(messages(&found, "unprinted-link").len(), 1, "{style}: {found:#?}");
        assert!(messages(&found, "redundant-url").is_empty(), "{style}");
    }
    for style in ["plainnat", "abbrvnat"] {
        if !crate::support::installed_file_has(&format!("{style}.bst"), "format.url") {
            continue;
        }
        let found = bibtex(&format!("bst-{style}"), style, ENTRY);
        assert_eq!(messages(&found, "redundant-url").len(), 1, "{style}: {found:#?}");
        assert!(messages(&found, "unprinted-link").is_empty(), "{style}");
    }
}

/// A `doi` holding a link and a `url` holding the only DOI are both fixed toward the field the style prints.
/// Pins the doubled resolver (`https://doi.org/https://doi.org/…`) and a DOI printed as a plain URL.
#[test]
fn doi_fields_hold_the_bare_doi() {
    let cite = "\\cite{a}\n\\printbibliography";
    let linked = "@article{a, author = {A}, title = {T}, journal = {J}, year = {2020},\n  doi = {https://dx.doi.org/10.1000/XYZ},\n}\n";
    let found = lint("doi-link", &biblatex(""), cite, linked, |_| {});
    if !crate::support::installed() {
        return;
    }
    let r = found.iter().find(|r| r["code"] == "malformed-doi").unwrap_or_else(|| panic!("{found:#?}"));
    assert_eq!(r["edits"][0]["replacement"], "{10.1000/XYZ}");
    let broken = linked.replace("https://dx.doi.org/10.1000/XYZ", "10.10/XYZ");
    let found = lint("doi-bad", &biblatex(""), cite, &broken, |_| {});
    assert!(messages(&found, "malformed-doi").iter().any(|m| m.contains("no DOI")), "{found:#?}");
    let in_url = "@article{a, author = {A}, title = {T}, journal = {J}, year = {2020},\n  url = {http://dx.doi.org/10.1000/xyz},\n}\n";
    let found = lint("doi-url", &biblatex(""), cite, in_url, |_| {});
    let r = found.iter().find(|r| r["code"] == "doi-in-url-field").unwrap_or_else(|| panic!("{found:#?}"));
    assert_eq!(r["applicability"], "unsafe");
    let edits: Vec<&str> = r["edits"].as_array().unwrap().iter().map(|e| e["replacement"].as_str().unwrap()).collect();
    assert_eq!(edits, ["doi", "{10.1000/xyz}"]);
}

/// A URL that cannot link where it reads is found where it is written.
/// Pins `www.` links made relative file links, spaces, `\_` in a verbatim `url` field, and a `%` in `\url`
/// inside a footnote (TeX takes it for a comment before `\url` runs).
#[test]
fn malformed_urls_in_the_document_and_the_database() {
    let body = "\\url{www.example.org}\n\\url{https://example.org/a b}\n\\footnote{\\url{https://example.org/100%25}}\n}}\n\\footnote{\\url{https://example.org/#top}}\n\\url{https://example.org/100%25}\n\\cite{a}\n\\printbibliography";
    let bib = "@online{a, author = {A}, title = {T}, year = {2020},\n  url = {https://example.org/a\\_b},\n}\n";
    let found = lint("urls", &format!("\\usepackage{{url}}\n{}", biblatex("")), body, bib, |_| {});
    if !crate::support::installed() {
        return;
    }
    let said = messages(&found, "malformed-url");
    for fault in ["no scheme", "a space", "starts a comment", "needs `\\#`", "`\\_`"] {
        assert!(said.iter().any(|m| m.contains(fault)), "{fault}: {said:#?}");
    }
    // the same `%25` at the top level is an escape `\url` reads verbatim
    assert_eq!(said.len(), 5, "{said:#?}");
}

/// Bug: `\\href{\\repo}{..}` and a `\\href{\\thefield{url}}` in a definition were read as the URL `\\repo` and reported
/// as no scheme.
#[test]
fn a_link_given_by_a_macro_is_not_judged_by_its_source() {
    let pre = "\\usepackage{hyperref}\n\\def\\repo{https://example.org/a}\n\\newcommand*\\site{\\href{\\repo}{lorem}}";
    let found = lint("macro-url", pre, "\\site{} and \\href{\\repo}{ipsum}.", "", |_| {});
    if !crate::support::installed() {
        return;
    }
    assert!(messages(&found, "malformed-url").is_empty(), "{found:#?}");
}

/// A link may run over a line end that a `%` takes away, and its second line is as little a formula as its first.
/// Pins a link wrongly said to hold a space, and the `_` of its second line wrongly said to need braces.
#[test]
fn a_link_goes_on_over_a_commented_line_end() {
    let body =
        "\\url{https://example.org/a/%\n  b_long_c_long.html} and $x_ab$.\n\\emph{\\url{https://example.org/a/%\n  b}}";
    let found = lint("joined", "\\usepackage{url}", body, "", |_| {});
    if !crate::support::installed() {
        return;
    }
    assert!(messages(&found, "malformed-url").is_empty(), "{found:#?}");
    let scripts = messages(&found, "math-script-braces");
    assert_eq!(scripts.len(), 1, "only the formula's: {scripts:#?}");
}

/// `#1` of a macro's own text is its parameter, and TeX puts the link the caller wrote there.
/// Pins `\url{#1}` in a `\newcommand` argument, reported as an unescaped `#`. A link written out in such a macro is still checked.
#[test]
fn a_macros_parameter_is_no_part_of_a_link() {
    let preamble = "\\usepackage{hyperref}\n\\newcommand*\\wrapped[2]{\\emph{#1 (#2)}}\n\
        \\newcommand*\\noted[2]{\\wrapped{\\url{#1}}{#2}}\n\\newcommand*\\named[2]{\\wrapped{\\href{https://#1}{#2}}{x}}\n\
        \\newcommand*\\fixed[1]{\\wrapped{\\url{www.example.org}}{#1}}";
    let body = "\\noted{https://example.org}{a}\n\\named{example.org}{b}\n\\fixed{c}\n\\emph{\\url{https://example.org/100%25}}\n}}";
    let found = lint("parameters", preamble, body, "", |_| {});
    if !crate::support::installed() {
        return;
    }
    let said = messages(&found, "malformed-url");
    assert!(!said.iter().any(|m| m.contains("needs `\\#`")), "{said:#?}");
    for fault in ["no scheme", "starts a comment"] {
        assert!(said.iter().any(|m| m.contains(fault)), "{fault}: {said:#?}");
    }
    assert_eq!(said.len(), 2, "{said:#?}");
}

/// Whether `\url` reads its link verbatim is a fact of the run, not of the bytes before it:
/// TeX tokenized the link before `\url` ran only when the call stands in an argument.
/// The same `#` link after each neighbour that fooled a byte scan (`\verb`, an open group, `\item`, a non-ASCII line,
/// an `\input`) is clean there, and reported in arguments (`\emph`, `\footnote`, `\section`).
/// Pins a `{` in `\verb|\textbf{|` keeping a later top-level `\url` "in an argument".
#[test]
fn a_url_is_nested_only_where_the_run_read_it_as_an_argument() {
    let link = "\\url{https://d.org/x#y}";
    let free = [
        "Code \\verb|\\textbf{| then LINK.",
        "Sign \\verb|%| then LINK.",
        "Plain LINK.",
        "{\\bfseries in a group LINK}",
        "\\begin{itemize}\\item LINK\\end{itemize}",
        "Grüße, café: LINK.",
        "\\input{part}",
    ];
    let nested = ["\\emph{LINK}", "\\footnote{LINK}", "\\section{LINK}"];
    if !crate::support::installed() {
        return;
    }
    let body: Vec<String> = free.iter().chain(&nested).map(|l| format!("{}\n", l.replace("LINK", link))).collect();
    let dir = crate::support::tmp_root().join(format!("satex-links-nested-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    std::fs::write(dir.join("part.tex"), format!("Read from a file: {link}.\n")).unwrap();
    let found = lint_at(&dir, "\\usepackage{hyperref}", &body.concat(), "", |_| {});
    let mut lines: Vec<(String, u64)> = found
        .iter()
        .filter(|r| r["code"] == "malformed-url")
        .map(|r| (r["file"].as_str().unwrap_or_default().to_string(), r["line"].as_u64().unwrap_or_default()))
        .collect();
    lines.sort();
    // the body starts on line 4 of doc.tex
    let first = 4 + free.len() as u64;
    let want: Vec<(String, u64)> = (first..first + nested.len() as u64).map(|l| ("doc.tex".into(), l)).collect();
    assert_eq!(lines, want, "{found:#?}");
}

/// A local HTTP server: what each path answers, and how many connections it took.
/// The checker's wait per request: long enough for a loaded machine to answer.
const TIMEOUT_SECONDS: u32 = 5;
/// How long `/slow` keeps its answer: past the timeout.
const SLOW_SECONDS: u32 = 4 * TIMEOUT_SECONDS;

struct Server {
    port: u16,
    connections: Arc<AtomicUsize>,
}

fn serve() -> Server {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let connections = Arc::new(AtomicUsize::new(0));
    let count = connections.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            count.fetch_add(1, Ordering::SeqCst);
            std::thread::spawn(move || {
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut line = String::new();
                let _ = reader.read_line(&mut line);
                let (method, path) = {
                    let mut words = line.split_whitespace();
                    (words.next().unwrap_or_default().to_string(), words.next().unwrap_or_default().to_string())
                };
                // the headers, to the empty line
                let mut header = String::new();
                while reader.read_line(&mut header).is_ok_and(|n| n > 2) {
                    header.clear();
                }
                let here = format!("http://127.0.0.1:{port}");
                let (status, location) = match path.as_str() {
                    "/ok" => ("200 OK", None),
                    "/old" => ("301 Moved Permanently", Some(format!("{here}/ok"))),
                    "/older" => ("308 Permanent Redirect", Some(format!("{here}/old"))),
                    "/elsewhere" => ("302 Found", Some(format!("{here}/ok"))),
                    "/gone" => ("404 Not Found", None),
                    "/nohead" if method == "HEAD" => ("405 Method Not Allowed", None),
                    "/nohead" => ("200 OK", None),
                    "/slow" => {
                        std::thread::sleep(std::time::Duration::from_secs(u64::from(SLOW_SECONDS)));
                        ("200 OK", None)
                    }
                    "/doi/10.1234/known" => ("302 Found", Some(format!("{here}/gone"))),
                    _ => ("404 Not Found", None),
                };
                let location = location.map(|l| format!("Location: {l}\r\n")).unwrap_or_default();
                let mut out = stream;
                let _ = write!(out, "HTTP/1.1 {status}\r\n{location}Content-Length: 0\r\nConnection: close\r\n\r\n");
            });
        }
    });
    Server { port, connections }
}

/// The document of the network tests: links to `server`, in the text and in a cited entry.
fn linked(server: &Server) -> (String, String) {
    let at = format!("http://127.0.0.1:{}", server.port);
    let body = format!(
        "\\url{{{at}/ok}}\n\\url{{{at}/old}}\n\\url{{{at}/older}}\n\\url{{{at}/elsewhere}}\n\\url{{{at}/gone}}\n\\url{{{at}/nohead}}\n\\url{{{at}/slow}}\n\\cite{{a}}\n\\printbibliography"
    );
    let bib = format!(
        "@online{{a, author = {{A}}, title = {{T}}, year = {{2020}},\n  doi = {{10.1234/unknown}},\n  url = {{{at}/gone}},\n}}\n@online{{b, author = {{B}}, title = {{T}}, year = {{2020}}, doi = {{10.1234/known}}}}\n"
    );
    (body, bib)
}

/// With the network on, each link gets what its host says: dead at 404, moved (fix to the chain's end) only through
/// permanent redirects, fine through a temporary one or a GET where HEAD is refused, a note when no answer comes in time.
/// A DOI is dead where the resolver says 404. Pins every branch against a server on this machine, never the internet.
#[test]
fn the_hosts_answers_make_the_findings() {
    let server = serve();
    let (body, bib) = linked(&server);
    let resolver = format!("http://127.0.0.1:{}/doi/", server.port);
    let found = lint(
        "net",
        &format!("\\usepackage{{url}}\n{}", biblatex("")),
        &body,
        &format!("{bib}@misc{{c, title={{T}}}}\n"),
        |cfg| {
            let links = &mut cfg.lints.links;
            (links.network, links.timeout, links.host_interval_ms, links.wait) = (true, TIMEOUT_SECONDS, 0, 60);
            links.private_hosts = true;
            links.doi_resolver = resolver.clone();
        },
    );
    if !crate::support::installed() {
        return;
    }
    let dead = messages(&found, "dead-link");
    let at = format!("127.0.0.1:{}", server.port);
    let has = |list: &[String], what: &str| list.iter().any(|m| m.contains(what));
    assert!(has(&dead, &format!("{at}/gone` is dead: answers 404")), "{dead:#?}");
    assert!(has(&dead, "`10.1234/unknown`, which is a DOI the resolver does not know"), "{dead:#?}");
    assert!(has(&dead, &format!("{at}/slow` gave no answer: timed out")), "{dead:#?}");
    for fine in ["/ok`", "/elsewhere`", "/nohead`", "/old`", "10.1234/known"] {
        assert!(!has(&dead, fine), "{fine}: {dead:#?}");
    }
    let slow =
        found.iter().find(|r| r["code"] == "dead-link" && r["message"].as_str().unwrap().contains("/slow")).unwrap();
    assert_eq!(slow["severity"], "info");
    let moved = messages(&found, "moved-link");
    assert!(has(&moved, &format!("{at}/old` has moved to `http://{at}/ok`")), "{moved:#?}");
    assert!(has(&moved, &format!("{at}/older` has moved to `http://{at}/ok`")), "{moved:#?}");
    assert_eq!(moved.len(), 2, "{moved:#?}");
    let fix = found.iter().find(|r| r["code"] == "moved-link").unwrap();
    assert_eq!(fix["applicability"], "unsafe");
}

/// With `lints.links.network` off (the default), the link rules ask no host, and a project's `satex.yaml` cannot turn it on.
/// Pins a lint that reaches the network unasked: the server counts every connection.
#[test]
fn with_the_network_off_no_host_is_asked() {
    let server = serve();
    let (body, bib) = linked(&server);
    let resolver = format!("http://127.0.0.1:{}/doi/", server.port);
    let found = lint("off", &format!("\\usepackage{{url}}\n{}", biblatex("")), &body, &bib, |cfg| {
        cfg.lints.links.doi_resolver = resolver.clone();
        cfg.lints.links.wait = 5;
    });
    if !crate::support::installed() {
        return;
    }
    assert!(messages(&found, "dead-link").is_empty() && messages(&found, "moved-link").is_empty());
    assert_eq!(server.connections.load(Ordering::SeqCst), 0);
    // a project's config does not switch it on
    let dir = crate::support::tmp_root().join(format!("satex-links-project-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let project = "lints:\n  links:\n    network: true\n    private_hosts: true\n    wait: 3\n    concurrency: 900\n    host_interval_ms: 0\n";
    std::fs::write(dir.join("satex.yaml"), project).unwrap();
    let cfg = crate::support::settings(&dir);
    assert!(!cfg.lints.links.network && !cfg.lints.links.private_hosts);
    let (ours, default) = (&cfg.lints.links, Config::default().lints.links);
    assert_eq!(
        (ours.wait, ours.concurrency, ours.host_interval_ms),
        (default.wait, default.concurrency, default.host_interval_ms),
        "a project sets what the hosts are put through"
    );
    let _ = std::fs::remove_dir_all(&dir);
    // nor a document's directive
    let found = lint(
        "directive",
        "\\usepackage{url}",
        &format!("%\\satex@configure{{lints.links.network=true}}\n{body}"),
        &bib,
        |_| {},
    );
    assert!(messages(&found, "dead-link").is_empty());
    assert_eq!(server.connections.load(Ordering::SeqCst), 0);
}

/// Bug: with the check on, `\url{http://127.0.0.1:…}` sent HEAD and GET to a service on the user's machine.
#[test]
fn a_link_to_this_machine_is_not_asked() {
    let server = serve();
    let port = server.port;
    let body = format!(
        "\\url{{http://127.0.0.1:{port}/ok}}\n\\url{{http://localhost:{port}/gone}}\n\\url{{http://2130706433:{port}/old}}"
    );
    let found = lint("private", "\\usepackage{url}", &body, "", |cfg| {
        let links = &mut cfg.lints.links;
        (links.network, links.timeout, links.host_interval_ms, links.wait) = (true, TIMEOUT_SECONDS, 0, 60);
    });
    if !crate::support::installed() {
        return;
    }
    assert_eq!(server.connections.load(Ordering::SeqCst), 0, "{found:#?}");
    let dead = messages(&found, "dead-link");
    assert!(dead.iter().any(|m| m.contains("lints.links.private_hosts")), "{dead:#?}");
}

/// A request tells its host what it asks for. Pins a link a macro made, which could hold what the document read, and any
/// link of a document that read a file outside its project. Only what is written out in the project is asked.
#[test]
fn only_links_written_in_the_project_are_asked() {
    let ask = |name: &str, body: &dyn Fn(&str, &std::path::Path) -> String| {
        let server = serve();
        let dir = crate::support::tmp_root().join(format!("satex-links-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        // a repository of its own ends the project there
        std::fs::create_dir_all(dir.join("project/.git")).unwrap();
        std::fs::write(dir.join("dummy.txt"), "dummy\n").unwrap();
        let body = body(&format!("http://127.0.0.1:{}", server.port), &dir.join("dummy.txt"));
        let found = lint_at(&dir.join("project"), "\\usepackage{url}", &body, "", |cfg| {
            let links = &mut cfg.lints.links;
            (links.network, links.timeout, links.host_interval_ms, links.wait) = (true, TIMEOUT_SECONDS, 0, 60);
            links.private_hosts = true;
        });
        let _ = std::fs::remove_dir_all(&dir);
        (server.connections.load(Ordering::SeqCst), found)
    };
    let (literal, _) = ask("literal", &|at, _| format!("\\url{{{at}/ok}}"));
    if !crate::support::installed() {
        return;
    }
    assert_eq!(literal, 1);
    let (made, found) = ask("made", &|at, _| format!("\\def\\x#1{{\\url{{{at}/#1}}}}\\x{{ok}}"));
    assert_eq!(made, 0, "{found:#?}");
    let (read, found) = ask("read", &|at, dummy| {
        let dummy = crate::support::tex_path(dummy);
        format!("\\newread\\r\\openin\\r={dummy} \\read\\r to\\x\\closein\\r\n\\url{{{at}/ok}}")
    });
    assert_eq!(read, 0, "{found:#?}");
    assert!(messages(&found, "foreign-read").iter().any(|m| m.contains("No link is asked for")), "{found:#?}");
    // curl would ask for each name of the set
    let (set, found) = ask("set", &|at, _| format!("\\url{{{at}/[1-9]}}"));
    assert!(set <= 2, "{set} requests: {found:#?}");
}
