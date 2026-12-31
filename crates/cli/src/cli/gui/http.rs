//! The HTTP of the local servers (`satex gui`, `cargo playground`), on 127.0.0.1, serving the site as a static host does.

use std::io::{BufRead, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};

pub struct Request {
    pub method: String,
    pub path: String,
    pub query: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

/// a decoded line break would end the header
pub fn location(base: &str, path: &str) -> String {
    format!("Location: {base}{}\r\n", encoded(path))
}

fn encoded(path: &str) -> percent_encoding::PercentEncode<'_> {
    percent_encoding::utf8_percent_encode(path, crate::util::url::URL_PATH)
}

/// Any program of this machine reaches the port, so the secret says it is this user.
pub struct Token<'a>(pub &'static str, pub &'a str);

impl Token<'_> {
    fn by_link(&self, request: &Request) -> bool {
        request.param("token").as_deref() == Some(self.1)
    }

    pub fn admits(&self, request: &Request) -> bool {
        let held = |c: &str| c.split_once('=').is_some_and(|(name, value)| name == self.0 && value == self.1);
        self.by_link(request) || request.header("cookie").is_some_and(|all| all.split(';').any(|c| held(c.trim())))
    }

    pub fn enter(&self, stream: &mut TcpStream, request: &Request) -> std::io::Result<bool> {
        if !self.by_link(request) {
            return Ok(false);
        }
        let cookie = format!("Set-Cookie: {}={}; HttpOnly; SameSite=Strict; Path=/\r\n", self.0, self.1); // not prose
        // the page itself goes on: the link may come from a file, and a redirect would count as that file's request, which a
        // `SameSite=Strict` cookie does not follow
        let on = format!("Refresh: 0; url={}\r\nReferrer-Policy: no-referrer\r\n", encoded(&request.path)); // not prose
        status(stream, "200 OK", &format!("{cookie}{on}"))?;
        Ok(true)
    }
}

const CONNECTIONS: usize = 256;
const SILENCE: std::time::Duration = std::time::Duration::from_secs(20);
const HEAD: u64 = 64 * 1024;

pub fn serve(listener: &std::net::TcpListener, respond: impl Fn(TcpStream) + Send + Sync + 'static) {
    let respond = std::sync::Arc::new(respond);
    for stream in listener.incoming().flatten() {
        if std::sync::Arc::strong_count(&respond) > CONNECTIONS {
            continue;
        }
        let respond = respond.clone();
        std::thread::spawn(move || respond(stream));
    }
}

/// Refused: another site's page (`Origin`), another host name (DNS rebinding), over `limit` bytes. The body is read last, so
/// nobody fills memory before it is known who asks.
pub fn accept(
    stream: &mut TcpStream,
    port: u16,
    limit: u64,
    admitted: impl Fn(&Request) -> bool,
) -> std::io::Result<Option<Request>> {
    stream.set_read_timeout(Some(SILENCE))?;
    let mut reader = std::io::BufReader::new(stream.try_clone()?).take(HEAD);
    let read = Request::head(&mut reader)?;
    let refused = match &read {
        None => Some("431 Request Header Fields Too Large"),
        Some(request) if !request.own(port) || !admitted(request) => Some("403 Forbidden"),
        // A chunked body read as none would save an empty file.
        Some(request) if request.header("transfer-encoding").is_some() => Some("411 Length Required"),
        Some(request) if request.length() > limit => Some("413 Content Too Large"),
        Some(_) => None,
    };
    let (Some(mut request), None) = (read, refused) else {
        status(stream, refused.unwrap_or_default(), "")?;
        // closed over bytes still unread, the connection is reset and the answer may be lost: the first of them are taken
        stream.shutdown(std::net::Shutdown::Write)?;
        stream.set_read_timeout(Some(std::time::Duration::from_secs(1)))?;
        reader.set_limit(HEAD);
        let _ = std::io::copy(&mut reader, &mut std::io::sink());
        return Ok(None);
    };
    let length = request.length();
    reader.set_limit(length);
    // Memory grows with what arrives, not with what the head announces.
    if reader.read_to_end(&mut request.body)? as u64 != length {
        return Err(std::io::ErrorKind::UnexpectedEof.into());
    }
    stream.set_read_timeout(None)?;
    Ok(Some(request))
}

impl Request {
    fn head(reader: &mut std::io::Take<std::io::BufReader<TcpStream>>) -> std::io::Result<Option<Request>> {
        let mut line = String::new();
        reader.read_line(&mut line)?;
        let mut words = line.split_whitespace();
        let (method, target) = (words.next().unwrap_or_default().to_string(), words.next().unwrap_or("/"));
        let (path, query) = target.split_once('?').unwrap_or((target, ""));
        let path = percent_encoding::percent_decode_str(path).decode_utf8_lossy().into_owned();
        let query = query.split('#').next().unwrap_or_default().to_string();
        let mut headers = Vec::new();
        loop {
            let mut line = String::new();
            let read = reader.read_line(&mut line)?;
            if reader.limit() == 0 {
                return Ok(None);
            }
            if read <= 2 {
                break;
            }
            if let Some((k, v)) = line.split_once(':') {
                headers.push((k.trim().to_ascii_lowercase(), v.trim().to_string()));
            }
        }
        Ok(Some(Request { method, path, query, headers, body: Vec::new() }))
    }

    fn length(&self) -> u64 {
        self.header("content-length").map_or(Ok(0), str::parse::<u64>).unwrap_or(u64::MAX)
    }

    /// A browser names the page behind every POST, so a page cannot leave it out.
    fn own(&self, port: u16) -> bool {
        let ours = |host: &str| ["127.0.0.1", "localhost"].iter().any(|h| host == format!("{h}:{port}"));
        self.header("host").is_some_and(ours)
            && self.header("origin").is_none_or(|o| o.strip_prefix("http://").is_some_and(ours))
    }

    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
    }

    pub fn param(&self, key: &str) -> Option<String> {
        self.query.split('&').find_map(|kv| {
            let (k, v) = kv.split_once('=')?;
            (k == key)
                .then(|| percent_encoding::percent_decode_str(&v.replace('+', " ")).decode_utf8_lossy().into_owned())
        })
    }

    fn gzip(&self) -> bool {
        self.header("accept-encoding").is_some_and(|e| e.contains("gzip"))
    }
}

pub fn send(
    stream: &mut TcpStream,
    method: &str,
    name: &str,
    cache: &str,
    encoded: bool,
    body: Vec<u8>,
) -> std::io::Result<()> {
    answer(stream, "200 OK", method, name, cache, encoded, body)
}

/// Nothing that came into the page with a text may run. No other port of this machine, the same site to the cookie, frames
/// the page to take its clicks.
fn page_policy(body: &[u8]) -> String {
    let mut scripts = "'self' blob: 'wasm-unsafe-eval'".to_string(); // not prose
    let page = String::from_utf8_lossy(body);
    let mut rest = page.as_ref();
    while let Some((attributes, after)) = rest.split_once("<script").and_then(|(_, tag)| tag.split_once('>')) {
        let Some((text, after)) = after.split_once("</script>") else { break };
        if !attributes.contains("src=") && !attributes.contains("json") {
            scripts.push_str(&format!(" 'sha256-{}'", base64(&crate::util::digest::sha256(text.as_bytes()))));
        }
        rest = after;
    }
    format!(
        // not prose
        "script-src {scripts}; script-src-attr 'none'; object-src 'self' blob:; base-uri 'none'; frame-ancestors 'self'"
    )
}

/// The bytes the hex digits `hex` spell, in base64 (RFC 4648 §4).
fn base64(hex: &str) -> String {
    const DIGITS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let bytes: Vec<u8> =
        hex.as_bytes().chunks(2).filter_map(|h| u8::from_str_radix(std::str::from_utf8(h).ok()?, 16).ok()).collect();
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let word = (0..3).fold(0u32, |w, i| w << 8 | u32::from(chunk.get(i).copied().unwrap_or(0)));
        for i in 0..4 {
            let sextet = DIGITS[(word >> (18 - 6 * i) & 63) as usize];
            out.push(if i <= chunk.len() { char::from(sextet) } else { '=' });
        }
    }
    out
}

pub fn answer(
    stream: &mut TcpStream,
    status: &str,
    method: &str,
    name: &str,
    cache: &str,
    encoded: bool,
    body: Vec<u8>,
) -> std::io::Result<()> {
    let kind = content_type(name);
    let policy = if kind.starts_with("text/html") && !encoded { page_policy(&body) } else { String::new() };
    whole(stream, status, method, (kind, &policy), cache, encoded, body)
}

/// The project chose the file's name and text, and the address and cookie are the server's, so it runs nothing.
pub fn inert(stream: &mut TcpStream, method: &str, name: &str, body: Vec<u8>) -> std::io::Result<()> {
    let kind = match content_type(name) {
        "application/pdf" => return whole(stream, "200 OK", method, ("application/pdf", ""), "no-cache", false, body),
        kind if kind.starts_with("image/") || matches!(kind, "application/json" | "application/zip") => kind,
        _ if std::str::from_utf8(&body).is_ok() => "text/plain; charset=utf-8", // not prose
        _ => "application/octet-stream",
    };
    whole(
        stream,
        "200 OK",
        method,
        // not prose
        (kind, "sandbox; default-src 'none'; style-src 'unsafe-inline'"),
        "no-cache",
        false,
        body,
    )
}

fn whole(
    stream: &mut TcpStream,
    status: &str,
    method: &str,
    (kind, policy): (&str, &str),
    cache: &str,
    encoded: bool,
    body: Vec<u8>,
) -> std::io::Result<()> {
    let mut head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {}\r\nContent-Length: {}\r\nCache-Control: {cache}\r\nVary: Accept-Encoding\r\nConnection: close\r\n",
        kind,
        body.len(),
    );
    if encoded {
        head.push_str("Content-Encoding: gzip\r\n");
    }
    head.push_str("X-Content-Type-Options: nosniff\r\n");
    if !policy.is_empty() {
        head.push_str(&format!("Content-Security-Policy: {policy}\r\n"));
    }
    // cross-origin isolated, so the page shares a SharedArrayBuffer with its worker
    head.push_str("Cross-Origin-Opener-Policy: same-origin\r\nCross-Origin-Embedder-Policy: credentialless\r\n\r\n");
    stream.write_all(head.as_bytes())?;
    if method != "HEAD" {
        stream.write_all(&body)?;
    }
    stream.flush()
}

pub fn status(stream: &mut TcpStream, status: &str, extra: &str) -> std::io::Result<()> {
    let head = format!("HTTP/1.1 {status}\r\n{extra}Content-Length: 0\r\nConnection: close\r\n\r\n");
    stream.write_all(head.as_bytes())
}

pub fn send_fresh(stream: &mut TcpStream, method: &str, name: &str, body: Vec<u8>) -> std::io::Result<()> {
    send(stream, method, name, "no-cache", false, body)
}

pub fn event_stream(stream: &mut TcpStream) -> std::io::Result<()> {
    stream
        .write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-cache\r\n\r\n: ok\n\n")?;
    stream.flush()
}

pub fn file(
    stream: &mut TcpStream,
    req: &Request,
    site: &Path,
    fill: impl Fn(&str, Vec<u8>) -> Vec<u8>,
) -> std::io::Result<()> {
    // checked before anything is told of it, or a redirect says which folders outside exist
    let inside = |path: PathBuf| path.canonicalize().ok().filter(|f| f.starts_with(site));
    let mut found = inside(site.join(req.path.trim_start_matches('/')));
    if found.as_ref().is_some_and(|f| f.is_dir()) {
        if !req.path.ends_with('/') {
            return status(stream, "301 Moved Permanently", &location("", &format!("{}/", req.path)));
        }
        found = found.and_then(|f| inside(f.join("index.html")));
    }
    let Some(file) = found.filter(|f| f.is_file()) else {
        return status(stream, "404 Not Found", "");
    };
    let name = file.file_name().and_then(|n| n.to_str()).unwrap_or_default().to_string();
    let zipped = file.with_file_name(format!("{name}.gz"));
    let encoded = req.gzip() && zipped.is_file() && !name.ends_with(".html");
    let body = crate::util::read_whole(if encoded { &zipped } else { &file })?;
    let body = if encoded { body } else { fill(&name, body) };
    send(stream, &req.method, &name, cache_control(&name), encoded, body)
}

pub fn cache_control(name: &str) -> &'static str {
    if hashed(name.split('.').next().unwrap_or_default()).is_some() {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    }
}

pub fn hashed(stem: &str) -> Option<&str> {
    stem.rsplit_once('-').filter(|(_, h)| h.len() == 12 && h.bytes().all(|b| b.is_ascii_hexdigit())).map(|(s, _)| s)
}

pub fn content_type(name: &str) -> &'static str {
    match name.rsplit('.').next().unwrap_or_default() {
        "html" => "text/html; charset=utf-8",             // not prose
        "js" | "mjs" => "text/javascript; charset=utf-8", // not prose
        "css" => "text/css; charset=utf-8",               // not prose
        "json" => "application/json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "ico" => "image/x-icon",
        "wasm" => "application/wasm",
        "gz" => "application/gzip",
        "zip" => "application/zip",
        "woff2" => "font/woff2",
        "pdf" => "application/pdf",
        "txt" | "tex" | "md" => "text/plain; charset=utf-8", // not prose
        _ => "application/octet-stream",
    }
}

pub fn bind(port: u16) -> Result<std::net::TcpListener, String> {
    (port..port.saturating_add(100))
        .find_map(|p| std::net::TcpListener::bind(("127.0.0.1", p)).ok())
        .ok_or_else(|| format!("no free port from {port} on"))
}

pub fn page(site: &Path, src: Option<&Path>, patch: impl FnOnce(&mut serde_json::Value)) -> Option<Vec<u8>> {
    let built = crate::util::read_to_string(site.join("play/index.html")).ok()?;
    let marker = "id=\"satex-play\" type=\"application/json\">";
    let m = built.find(marker)? + marker.len();
    let end = m + built[m..].find("</script>")?;
    let mut manifest: serde_json::Value = serde_json::from_str(&built[m..end].replace("<\\/", "</")).ok()?;
    if let Some(src) = src {
        manifest["worker"] = String::from_utf8(source("worker.js", src)?.1).ok()?.into();
        let schema: serde_json::Value =
            serde_json::from_slice(&crate::util::read_whole(src.join("../../satex.schema.json")).ok()?).ok()?;
        let defaults = schema["properties"]["playground"]["properties"].as_object()?.iter().map(|(k, p)| {
            let keys = p["properties"].as_object().map(|m| m.iter().map(|(n, q)| (n.clone(), q["default"].clone())));
            (k.clone(), p.get("default").cloned().or_else(|| keys.map(|m| m.collect())).unwrap_or_default())
        });
        manifest["playground"] = defaults.collect();
    }
    patch(&mut manifest);
    let json = manifest.to_string().replace("</", "<\\/");
    let Some(src) = src else {
        return Some(format!("{}{json}{}", &built[..m], &built[end..]).into_bytes());
    };
    let (lo, hi) = (built.find("<main>")? + 6, built.find("</main>")?);
    let body = crate::util::read_to_string(src.join("play.html")).ok()?;
    let filled = fill(
        &body,
        |key| match key {
            "manifest" => Some(&json),
            "root" => Some("../"),
            "playjs" => Some("play/playground.js"),
            _ => None,
        },
        |key| format!("{{{{{key}}}}}"),
    );
    Some(format!("{}{filled}{}", &built[..lo], &built[hi..]).into_bytes())
}

pub fn filled(page: &str) -> String {
    fill(
        page,
        |key| match key {
            "root" => Some("../"),
            "css" => Some("style.css"),
            "library" => Some("__satex/library"),
            _ => None,
        },
        |_| String::new(),
    )
}

fn fill<'a>(page: &str, named: impl Fn(&str) -> Option<&'a str>, other: impl Fn(&str) -> String) -> String {
    let mut out = String::new();
    let mut rest = page;
    while let Some((before, after)) = rest.split_once("{{") {
        let Some((key, after)) = after.split_once("}}") else { break };
        out.push_str(before);
        match named(key) {
            Some(value) => out.push_str(value),
            None => out.push_str(&key.strip_suffix("js").map_or_else(|| other(key), |s| format!("{s}.js"))),
        }
        rest = after;
    }
    out.push_str(rest);
    out
}

pub fn source(path: &str, src: &Path) -> Option<(String, Vec<u8>)> {
    let name = path.rsplit('/').next()?;
    let (stem, ext) = name.split_once('.')?;
    let stem = hashed(stem).unwrap_or(stem);
    let ts = src.join(format!("{stem}.ts"));
    if ext == "js" && ts.is_file() {
        let local = src.join("../../editors/vscode/node_modules/.bin/esbuild");
        let tool =
            std::env::var_os("ESBUILD").map_or(if local.is_file() { local } else { "esbuild".into() }, PathBuf::from);
        let out = std::process::Command::new(tool)
            .args(["--loader=ts", "--format=iife", "--log-level=error"])
            .stdin(crate::util::open(&ts).ok()?)
            .output();
        // Never the script of the last build in its place: the page would run old code without a word.
        let why = match out {
            Ok(out) if out.status.success() => return Some((name.to_string(), out.stdout)),
            Ok(out) => String::from_utf8_lossy(&out.stderr).trim().to_string(),
            Err(e) => format!("esbuild does not run: {e}"),
        };
        let why = format!("{} is not built: {why}", ts.display());
        eprintln!("{why}");
        return Some((name.to_string(), format!("throw new Error({})\n", serde_json::Value::from(why)).into_bytes()));
    }
    let file: PathBuf = src.join(format!("{stem}.{ext}"));
    (matches!(ext, "css" | "js") && file.is_file())
        .then(|| (name.to_string(), crate::util::read_whole(file).unwrap_or_default()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_script_that_is_not_built_says_so() {
        let dir = crate::util::TestDir::new("unbuilt");
        std::fs::write(dir.join("a.ts"), "let = ;").unwrap();
        let (name, body) = source("a-d8283f8c8028.js", &dir).unwrap();
        let body = String::from_utf8(body).unwrap();
        assert!(name.starts_with("a") && body.starts_with("throw new Error(\"") && body.contains("a.ts"), "{body}");
    }

    #[test]
    fn hashed_assets_are_kept_and_pages_asked_again() {
        assert_eq!(cache_control("site-d8283f8c8028.js"), "public, max-age=31536000, immutable");
        assert_eq!(cache_control("satex-aa1e200b2fdc.wasm"), "public, max-age=31536000, immutable");
        assert_eq!(cache_control("index.html"), "no-cache");
        assert_eq!(cache_control("guide.html"), "no-cache");
    }

    #[test]
    fn a_token_is_held_by_link_or_cookie_only() {
        let ask = |query: &str, cookie: &str| {
            let headers = vec![("cookie".to_string(), cookie.to_string())];
            let request =
                Request { method: "GET".into(), path: "/".into(), query: query.into(), headers, body: vec![] };
            Token("c", "s").admits(&request)
        };
        assert!(ask("token=s", "") && ask("", "a=b; c=s"));
        assert!(!ask("", "") && !ask("token=x", "c=x") && !ask("", "d=s"));
    }

    #[test]
    fn a_page_runs_its_own_inline_scripts_only() {
        let page = br#"<script>a()</script><script src="x.js"></script><script type="application/json">{}</script>"#;
        let policy = page_policy(page);
        assert_eq!(policy.matches("'sha256-").count(), 1, "{policy}");
        assert!(!policy.contains("unsafe-inline") && !policy.contains("'unsafe-eval'"), "{policy}");
        // RFC 4648 §10
        assert_eq!(
            (base64("666f6f62"), base64("666f6f"), base64("66")),
            ("Zm9vYg==".into(), "Zm9v".into(), "Zg==".into())
        );
    }

    #[test]
    fn a_page_is_framed_by_its_own_server_only() {
        // another port of this machine is the same site to the cookie, and could lay its frame under a click
        assert!(page_policy(b"").contains("frame-ancestors 'self'"));
    }

    #[test]
    fn a_folder_outside_the_site_looks_like_no_file() {
        let dir = crate::util::TestDir::new("outside");
        std::fs::create_dir_all(dir.join("site")).unwrap();
        std::fs::create_dir_all(dir.join("private")).unwrap();
        let site = dir.join("site").canonicalize().unwrap();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let mut client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (mut served, _) = listener.accept().unwrap();
        let path = "/../private".to_string();
        let request = Request { method: "GET".into(), path, query: String::new(), headers: vec![], body: vec![] };
        file(&mut served, &request, &site, |_, body| body).unwrap();
        drop(served);
        let mut answer = String::new();
        client.read_to_string(&mut answer).unwrap();
        assert!(answer.starts_with("HTTP/1.1 404"), "{answer}");
    }

    #[test]
    fn the_wasm_is_served_as_wasm() {
        assert_eq!(content_type("satex-aa1e200b2fdc.wasm"), "application/wasm");
        assert_eq!(content_type("pdftex-e876c77dca82.bin.gz"), "application/gzip");
        assert_eq!(content_type("index.html"), "text/html; charset=utf-8");
    }
}
