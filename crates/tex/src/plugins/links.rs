//! Links as a bibliography writes them: DOI spellings, URL faults, and whether a
//! link still leads somewhere. The hosts are asked by curl, and answers are kept on disk.

use std::collections::{HashMap, HashSet, VecDeque};
use std::net::{IpAddr, SocketAddr, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

/// The DOI in `text` in any spelling: bare, `doi:`, a resolver link, URL-encoded,
/// in BibTeX braces or with LaTeX escapes. Case is kept, [`doi_key`] compares.
/// `None` if nothing reads as `10.⟨digits⟩/⟨suffix⟩`.
pub fn doi(text: &str) -> Option<String> {
    let mut plain = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '{' | '}' => {}
            // `\_` and its kin stand for the character
            '\\' if chars.peek().is_some_and(|n| !n.is_ascii_alphabetic()) => plain.extend(chars.next()),
            c => plain.push(c),
        }
    }
    let decoded = percent_encoding::percent_decode_str(&plain).decode_utf8_lossy().into_owned();
    let lower = decoded.to_ascii_lowercase();
    // the first `10.⟨digits⟩/` that starts a word: not the `10.` of a host or a number
    let at = lower.match_indices("10.").map(|m| m.0).find(|&at| {
        let before = lower[..at].chars().next_back();
        let rest = &lower[at + 3..];
        let digits = rest.find(|c: char| !c.is_ascii_digit() && c != '.').unwrap_or(rest.len());
        before.is_none_or(|b| !b.is_ascii_alphanumeric() && b != '.')
            && digits > 0
            && rest[digits..].starts_with('/')
            && rest[..1].bytes().all(|b| b.is_ascii_digit())
    })?;
    let mut d = decoded[at..].trim_end().to_string();
    // closing punctuation and an unopened bracket are the sentence's
    loop {
        let open = |o: char, c: char| d.matches(o).count() < d.matches(c).count();
        match d.chars().next_back() {
            Some('.' | ',' | ';' | ':' | '"' | '\'' | '>') => _ = d.pop(),
            Some(')') if open('(', ')') => _ = d.pop(),
            Some(']') if open('[', ']') => _ = d.pop(),
            _ => break,
        }
    }
    let (prefix, suffix) = d.split_once('/')?;
    (!suffix.is_empty() && !prefix.is_empty()).then_some(d)
}

/// The form two spellings of one DOI share: DOIs ignore ASCII case.
pub fn doi_key(doi: &str) -> String {
    doi.to_ascii_lowercase()
}

/// Whether `doi` has DOI syntax: `10.`, a registrant of four to nine digits, `/`, a suffix without spaces.
pub fn valid_doi(doi: &str) -> bool {
    let Some((prefix, suffix)) = doi.split_once('/') else { return false };
    let Some(code) = prefix.strip_prefix("10.") else { return false };
    let mut parts = code.split('.');
    let registrant = parts.next().unwrap_or_default();
    (4..=9).contains(&registrant.len())
        && code.split('.').all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
        && !suffix.is_empty()
        && !suffix.contains(char::is_whitespace)
}

/// The host of `url` written in its scheme's `//` part, lowercase, without port or user.
pub fn host(url: &str) -> Option<String> {
    let rest = url.split_once("://")?.1;
    let authority = rest.split(['/', '?', '#']).next()?;
    let authority = authority.rsplit('@').next()?;
    let host = match authority.strip_prefix('[') {
        Some(v6) => v6.split(']').next()?,
        None => authority.split(':').next()?,
    };
    Some(host.to_lowercase())
}

/// The DOI a link names: `doi:10.…`, or a `url` on `resolver` or its subdomain.
pub fn doi_of_url(url: &str, resolver: &str) -> Option<String> {
    let url = url.trim();
    if url.get(..4).is_some_and(|s| s.eq_ignore_ascii_case("doi:")) {
        return doi(url);
    }
    let (Some(h), Some(r)) = (host(url), host(resolver)) else { return None };
    let r = r.strip_prefix("www.").unwrap_or(&r);
    let on = h == r || h.ends_with(&format!(".{r}"));
    on.then(|| doi(url.split_once("://")?.1.split_once('/')?.1)).flatten()
}

/// What is wrong with `url` as a link, `None` if nothing. `verbatim`: the text
/// reaches the link as written, so a backslash is a fault.
pub fn url_fault(url: &str, verbatim: bool) -> Option<String> {
    let url = url.trim();
    if url.is_empty() {
        return Some("is empty".into());
    }
    if url.contains(char::is_whitespace) {
        return Some("has a space".into());
    }
    let scheme = url.split_once(':').map(|s| s.0).filter(|s| {
        s.starts_with(|c: char| c.is_ascii_alphabetic())
            && s.chars().all(|c| c.is_ascii_alphanumeric() || "+.-".contains(c))
    });
    let Some(scheme) = scheme else { return Some("has no scheme such as `https://`".into()) };
    if verbatim && let Some(at) = url.find('\\') {
        let escape: String = url[at..].chars().take(2).collect();
        return Some(format!("has `{escape}`, kept in the link as written"));
    }
    let bad_escape = url.match_indices('%').any(|(at, _)| {
        let hex = url.as_bytes().get(at + 1..at + 3);
        !hex.is_some_and(|h| h.iter().all(u8::is_ascii_hexdigit))
    });
    if bad_escape {
        return Some("has a `%` that starts no escape".into());
    }
    if url[scheme.len() + 1..].starts_with("//") {
        let h = host(url).unwrap_or_default();
        if h.is_empty() && !scheme.eq_ignore_ascii_case("file") {
            return Some("has no host".into());
        }
        let label = |l: &str| {
            !l.is_empty()
                && !l.starts_with('-')
                && !l.ends_with('-')
                && l.chars().all(|c| c.is_alphanumeric() || c == '-')
        };
        if !h.is_empty() && !h.contains(':') && !h.trim_end_matches('.').split('.').all(label) {
            return Some(format!("has the host `{h}`, which is no host name"));
        }
    } else if ["http", "https", "ftp", "ws", "wss"].iter().any(|s| scheme.eq_ignore_ascii_case(s)) {
        // RFC 9110 § 4.2: these name a host behind `//`
        return Some(format!("has no `//` after `{scheme}:`, so it names no host"));
    }
    None
}

/// What a link checker finds of a link.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Answer {
    Ok,
    /// Gone: the host says so (404, 410), or no such host exists.
    Dead(String),
    /// Only permanent redirects lead to an answer: where it now stands.
    Moved(String),
    /// No answer, or one that says nothing of the link (a timeout, 403, 503).
    Unreachable(String),
}

/// What to ask: `url`, and whether only its first answer counts (a DOI resolver
/// redirects registered DOIs and 404s the rest).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Probe {
    pub url: String,
    pub first: bool,
}

impl Probe {
    fn key(&self) -> String {
        format!("{} {}", if self.first { "first" } else { "follow" }, self.url)
    }
}

/// How the hosts are asked: `lints.links` in `satex.yaml`.
#[derive(Clone, Debug)]
pub struct Net {
    pub timeout: Duration,
    pub redirects: u32,
    /// Whether addresses that are not on the public internet are asked too.
    pub private_hosts: bool,
    pub concurrency: usize,
    pub host_interval: Duration,
    pub cache_days: u32,
    /// Where answers are kept between runs. None: in this process only.
    pub dir: Option<PathBuf>,
}

/// An answer and when it came (Unix seconds).
type Kept = (Answer, i64);

#[derive(Default)]
struct State {
    /// Per cache directory, the answers known.
    known: HashMap<Option<PathBuf>, HashMap<String, Kept>>,
    asked: HashSet<(Option<PathBuf>, String)>,
    queue: VecDeque<(Net, Probe)>,
    workers: usize,
    /// When each host may be asked next.
    hosts: HashMap<String, Instant>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);
static DONE: Condvar = Condvar::new();

fn now() -> i64 {
    time::OffsetDateTime::now_utc().unix_timestamp()
}

fn cache_file(dir: &Path) -> PathBuf {
    dir.join("links.postcard")
}

/// Answers kept in `dir`. Unreachable ones are asked again in a new process.
fn load(dir: Option<&Path>) -> HashMap<String, Kept> {
    let all: HashMap<String, Kept> = dir.and_then(|d| crate::caches::kept(&cache_file(d))).unwrap_or_default();
    all.into_iter().filter(|(_, (a, _))| !matches!(a, Answer::Unreachable(_))).collect()
}

/// Answers to `probes` known now or within `wait`. Others are asked on for a later call.
/// At most `net.concurrency` requests run at once, one per host per `net.host_interval`,
/// and answers younger than `net.cache_days` are reused.
pub fn answers(probes: &[Probe], net: &Net, wait: Duration) -> HashMap<Probe, Answer> {
    crate::util::seen::note(crate::util::seen::OPEN);
    let deadline = Instant::now() + wait;
    let fresh = i64::from(net.cache_days) * 86_400;
    let mut guard = crate::util::lock(&STATE);
    let state = guard.get_or_insert_default();
    let dir = net.dir.clone();
    if !state.known.contains_key(&dir) {
        state.known.insert(dir.clone(), load(dir.as_deref()));
    }
    for p in probes {
        let known = state.known.get(&dir).and_then(|k| k.get(&p.key()));
        if known.is_some_and(|(_, at)| now() - at < fresh) || !state.asked.insert((dir.clone(), p.key())) {
            continue;
        }
        state.queue.push_back((net.clone(), p.clone()));
    }
    let want = net.concurrency.max(1).min(state.workers + state.queue.len());
    while state.workers < want {
        state.workers += 1;
        std::thread::spawn(work);
    }
    loop {
        let asked = &guard.get_or_insert_default().asked;
        let pending = probes.iter().any(|p| asked.contains(&(dir.clone(), p.key())));
        let left = deadline.saturating_duration_since(Instant::now());
        if !pending || left.is_zero() {
            break;
        }
        guard = DONE.wait_timeout(guard, left).unwrap_or_else(|e| e.into_inner()).0;
    }
    let state = guard.get_or_insert_default();
    let known = state.known.get(&dir);
    probes.iter().filter_map(|p| Some((p.clone(), known?.get(&p.key())?.0.clone()))).collect()
}

/// A worker: asks what the queue holds, each host no faster than its interval.
fn work() {
    loop {
        let mut guard = crate::util::lock(&STATE);
        let state = guard.get_or_insert_default();
        let Some((net, probe)) = state.queue.pop_front() else {
            state.workers -= 1;
            return;
        };
        let h = host(&probe.url).unwrap_or_default();
        let at = state.hosts.get(&h).copied().unwrap_or_else(Instant::now).max(Instant::now());
        state.hosts.insert(h, at + net.host_interval);
        drop(guard);
        std::thread::sleep(at.saturating_duration_since(Instant::now()));
        // a bug leaves the link unanswered, not asked for ever
        let answer = crate::util::guard::caught(|| ask(&probe, &net));
        let answer = answer.unwrap_or_else(|bug| Answer::Unreachable(bug.message("here")));
        let mut guard = crate::util::lock(&STATE);
        let state = guard.get_or_insert_default();
        let known = state.known.entry(net.dir.clone()).or_default();
        known.insert(probe.key(), (answer, now()));
        if let Some(dir) = &net.dir {
            crate::caches::keep(&cache_file(dir), known);
        }
        state.asked.remove(&(net.dir.clone(), probe.key()));
        DONE.notify_all();
    }
}

/// Whether `ip` is a host of the public internet: not this machine, its network or an address set aside.
fn public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let [a, b, c, _] = v4.octets();
            !(matches!(a, 0 | 10 | 127 | 224..)
                || (a, b) == (169, 254)
                || (a, b) == (192, 168)
                || (a == 172 && (16..32).contains(&b))
                || (a == 100 && (64..128).contains(&b))
                || (a == 198 && (b == 18 || b == 19))
                || matches!((a, b, c), (192, 0, 0 | 2) | (198, 51, 100) | (203, 0, 113)))
        }
        IpAddr::V6(v6) => {
            let s = v6.segments();
            // an IPv4 address inside an IPv6 one (mapped, NAT64) is judged as itself
            if let Some(v4) = v6.to_ipv4_mapped() {
                return public(IpAddr::V4(v4));
            }
            if s[..6] == [0x64, 0xff9b, 0, 0, 0, 0] {
                let [a, b] = s[6].to_be_bytes();
                let [c, d] = s[7].to_be_bytes();
                return public(IpAddr::V4([a, b, c, d].into()));
            }
            // global unicast, without documentation and 6to4 (which wraps any IPv4 address)
            (s[0] & 0xe000) == 0x2000 && s[0] != 0x2002 && (s[0], s[1]) != (0x2001, 0xdb8)
        }
    }
}

/// The address a request to `url` must connect to. Refused: one that is not public, whatever name or notation
/// leads to it. `None` behind a proxy that alone can resolve the name; else an unresolved name is curl's error 6.
fn address(url: &str, proxied: bool) -> Result<Option<SocketAddr>, (i32, String)> {
    let refused = || (-2, "not asked, no address of the public internet (`lints.links.private_hosts`)".to_string());
    // curl decodes `%31`, folds Unicode digits and dots and knows names of its own: only a plain name is judged
    let plain = |c: char| c.is_ascii_alphanumeric() || ".-_:".contains(c);
    let h = host(url).filter(|h| h.chars().all(plain) && h != "localhost" && !h.ends_with(".localhost"));
    let h = h.ok_or_else(refused)?;
    let found: Vec<SocketAddr> = match (h.as_str(), 443).to_socket_addrs() {
        Ok(found) => found.collect(),
        Err(_) if proxied => return Ok(None),
        Err(e) => return Err((6, e.to_string())),
    };
    match found.iter().all(|a| public(a.ip())) {
        true => Ok(found.first().copied()),
        false => Err(refused()),
    }
}

/// One curl request: the status and redirect target, or curl's exit code and message.
fn request(url: &str, head: bool, net: &Net) -> Result<(u16, String), (i32, String)> {
    let null = if cfg!(windows) { "NUL" } else { "/dev/null" };
    let mut cmd = std::process::Command::new("curl");
    cmd.args([
        "-sS",
        "--globoff",
        "-o",
        null,
        "--proto",
        "=http,https",
        "--noproxy",
        "localhost,127.0.0.1,::1",
        "-A",
        "satex",
    ]);
    cmd.args(["--max-time", &net.timeout.as_secs().max(1).to_string(), "-w", "%{http_code} %{redirect_url}"]);
    cmd.arg(if head { "-I" } else { "-r0-0" });
    if !net.private_hosts {
        let proxied = ["http_proxy", "https_proxy", "HTTPS_PROXY", "all_proxy", "ALL_PROXY"]
            .iter()
            .any(|v| std::env::var_os(v).is_some_and(|p| !p.is_empty()));
        // connect to the address that was judged: no second lookup, no other reading of the URL
        if let Some(at) = address(url, proxied)?
            && !proxied
        {
            let ip = if at.is_ipv6() { format!("[{}]", at.ip()) } else { at.ip().to_string() };
            cmd.args(["--connect-to", &format!("::{ip}:")]);
        }
    }
    let out = cmd.arg("--").arg(url).output().map_err(|e| (-1, format!("curl: {e}")))?;
    let said = String::from_utf8_lossy(&out.stdout).to_string();
    let (code, to) = said.split_once(' ').unwrap_or((&said, ""));
    match (out.status.code(), code.parse::<u16>()) {
        (Some(0), Ok(code)) if code > 0 => Ok((code, to.trim().to_string())),
        (exit, _) => {
            let err = String::from_utf8_lossy(&out.stderr);
            let err = err.trim().trim_start_matches("curl: ");
            let err = err.split_once(") ").map_or(err, |e| e.1);
            Err((exit.unwrap_or(-1), err.to_string()))
        }
    }
}

/// What the host of `probe` says, following redirects as far as `net.redirects`.
fn ask(probe: &Probe, net: &Net) -> Answer {
    let (mut at, mut permanent, mut hops) = (probe.url.clone(), true, 0);
    loop {
        // some hosts answer no HEAD: ask again by GET for one byte
        let answer = match request(&at, true, net) {
            Ok((code, _)) if code >= 400 => request(&at, false, net),
            other => other,
        };
        let (code, to) = match answer {
            Ok(answer) => answer,
            // curl's "Could not resolve host"
            Err((6, _)) => return Answer::Dead("no such host".into()),
            Err((28, _)) => return Answer::Unreachable("timed out".into()),
            Err((_, why)) => return Answer::Unreachable(why),
        };
        match code {
            300..=399 if !to.is_empty() => {
                if probe.first {
                    return Answer::Ok;
                }
                hops += 1;
                if hops > net.redirects {
                    return Answer::Unreachable("redirects too often".into());
                }
                permanent &= matches!(code, 301 | 308);
                at = to;
            }
            200..=299 if hops > 0 && permanent && at != probe.url => return Answer::Moved(at),
            200..=299 => return Answer::Ok,
            404 | 410 => return Answer::Dead(format!("answers {code}")),
            code => return Answer::Unreachable(format!("answers {code}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A host as written in a URL: port, user and IPv6 brackets dropped.
    #[test]
    fn hosts() {
        assert_eq!(host("https://user@Example.org:8080/x").as_deref(), Some("example.org"));
        assert_eq!(host("http://[::1]:80/").as_deref(), Some("::1"));
        assert_eq!(host("mailto:a@b"), None);
    }

    /// Only addresses of the public internet are asked, in any notation.
    #[test]
    fn public_addresses() {
        for host in ["93.184.216.34", "[2606:4700::1111]"] {
            assert!(address(&format!("https://{host}/"), false).is_ok(), "{host}");
        }
        for host in [
            "127.0.0.1",
            "2130706433",
            "0x7f.1",
            "10.0.0.1",
            "172.20.0.1",
            "192.168.1.1",
            "169.254.169.254",
            "100.64.0.1",
            "0.0.0.0",
            "[::1]",
            "[::ffff:127.0.0.1]",
            "[fe80::1]",
            "[fd00::1]",
            "[2002:7f00:1::]",
            "localhost",
            "a.localhost",
            "%31%32%37.0.0.1",
            "u@127.0.0.1",
        ] {
            assert!(address(&format!("http://{host}:80/x"), false).is_err(), "{host}");
        }
    }

    /// The faults a URL can have, and URLs that have none.
    #[test]
    fn url_faults() {
        let fault = |u: &str| url_fault(u, true).unwrap_or_default();
        assert!(fault("www.example.org").contains("no scheme"));
        assert!(fault("https://exa mple.org").contains("space"));
        assert!(fault("https:///path").contains("no host"));
        assert!(fault("https:/example.org/x").contains("no `//`"));
        assert!(fault("https://exa_mple.org/").contains("no host name"));
        assert!(fault("https://example.org/a\\_b").contains("`\\_`"));
        assert!(fault("https://example.org/100%").contains("`%`"));
        for fine in ["https://example.org/a%20b?x=1#y", "mailto:a@example.org", "http://[::1]:8080/", "file:///srv/x"] {
            assert_eq!(url_fault(fine, true), None, "{fine}");
        }
    }
}

#[cfg(test)]
mod broken_input {
    use super::*;

    /// A link a document wrote is judged, whatever it is.
    #[test]
    fn no_link_is_too_broken() {
        const OWN: [&str; 20] = [
            "https://", "http://", "doi:", "10.", "/", ":", "@", "[", "]", "%", "%2", "?", "#", "\\", "{", "}",
            "doi.org/", "www.", "..", "=",
        ];
        for text in crate::util::broken(&OWN, 10, 10_000) {
            doi(&text);
            doi_key(&text);
            valid_doi(&text);
            host(&text);
            doi_of_url(&text, "https://doi.org/");
            doi_of_url(&text, &text);
            url_fault(&text, false);
            url_fault(&text, true);
        }
    }
}
