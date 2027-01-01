//! File contents standing in for what is on disk: `satex lint --fix` applies its edits here,
//! reruns the analysis on them, and writes files only once the fixes settle. The interpreter runs on
//! one thread, so the overlay is that thread's.

use crate::caches::format::content_hash;
use crate::fixed::HashMap;
use crate::util::digest::bytes_hash;
use crate::util::slot::Held;
use std::cell::RefCell;
use std::path::{Path, PathBuf};

thread_local! {
    static FILES: RefCell<HashMap<PathBuf, String>> = RefCell::new(HashMap::default());
    static LOG: RefCell<Option<Vec<Read>>> = const { RefCell::new(None) };
    static OUTSIDE: RefCell<Option<Vec<Read>>> = const { RefCell::new(None) };
    static OPEN: RefCell<Vec<PathBuf>> = const { RefCell::new(Vec::new()) };
    static OWN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub fn own_read(clear: bool) -> bool {
    match clear {
        true => OWN.replace(false),
        false => OWN.get(),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
pub enum Asked {
    Text,
    There,
    Exists,
    /// Only the overlay's copy counts: a copy an engine left on disk is not the run's.
    Own,
    Date,
    Names,
    Folders,
    OtherCase,
    Variable,
    Zone,
    Held,
    Lines(u32),
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Read {
    pub path: PathBuf,
    pub asked: Asked,
    pub print: u64,
}

impl Read {
    pub fn of(path: &Path) -> Read {
        Read { path: path.to_path_buf(), asked: Asked::Text, print: fingerprint(path) }
    }

    pub fn relative_to(mut self, here: &Path) -> Read {
        if let Ok(rest) = self.path.strip_prefix(here) {
            self.path = rest.to_path_buf();
        }
        self
    }

    pub fn asked_from(mut self, here: &Path) -> Read {
        if !matches!(self.asked, Asked::Variable | Asked::Zone) {
            self.path = here.join(&self.path);
        }
        self
    }

    pub fn text(&self) -> bool {
        matches!(self.asked, Asked::Text | Asked::Held)
    }

    fn own(&self) -> bool {
        own(&self.path, self.asked)
    }

    fn found(&self) -> u64 {
        match self.asked {
            Asked::Text | Asked::Held => fingerprint(&self.path),
            Asked::Lines(k) => read_bytes_unlogged(&self.path)
                .map_or(0, |b| lines_print(decode(&self.path, &b).0.lines().take(k as usize), k)),
            Asked::There => presence(&self.path),
            Asked::Exists => u64::from(self.path.exists()),
            Asked::Own => own_presence(&self.path),
            Asked::Date => stamp_of(modified(&self.path)),
            Asked::Names => names_print(&self.path, false),
            Asked::Folders => names_print(&self.path, true),
            Asked::OtherCase => other_case_print(&self.path),
            Asked::Variable => variable_print(&self.path),
            Asked::Zone => zone_print(),
        }
    }

    pub fn holds(&self) -> bool {
        self.print == self.found()
    }

    pub fn renew(&mut self) {
        self.print = self.found();
    }
}

pub fn log(on: bool) -> Vec<Read> {
    LOG.with_borrow_mut(|log| std::mem::replace(log, on.then(Vec::new))).unwrap_or_default()
}

pub fn own_log() -> impl Sized {
    Held::new(&LOG, Some(Vec::new()))
}

pub fn record() -> bool {
    OUTSIDE.with_borrow_mut(|log| log.is_none() && log.replace(Vec::new()).is_none())
}

pub fn recording() -> bool {
    OUTSIDE.with_borrow(Option::is_some)
}

pub struct Recorder {
    outer: Option<Vec<Read>>,
    open: Vec<PathBuf>,
    live: bool,
}

impl Recorder {
    pub fn start() -> Recorder {
        let outer = OUTSIDE.with_borrow_mut(|log| log.replace(Vec::new()));
        // The open texts stay named: what is logged in here goes to the outer log too, whose answer they change.
        Recorder { outer, open: OPEN.with_borrow(Clone::clone), live: true }
    }

    pub fn with_open() -> Recorder {
        let recorder = Recorder::start();
        OPEN.set(FILES.with_borrow(|files| files.keys().cloned().collect()));
        recorder
    }

    pub fn reads(mut self) -> Vec<Read> {
        self.end()
    }

    fn end(&mut self) -> Vec<Read> {
        if !std::mem::replace(&mut self.live, false) {
            return Vec::new();
        }
        let inner = recorded();
        OPEN.set(std::mem::take(&mut self.open));
        if let Some(outer) = self.outer.take() {
            OUTSIDE.set(Some(outer));
            served(&inner);
        }
        inner
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        self.end();
    }
}

pub fn served(reads: &[Read]) {
    if recording() {
        let outside: Vec<Read> = reads.iter().filter(|r| outside(&r.path, r.asked)).cloned().collect();
        OUTSIDE.with_borrow_mut(|log| log.as_mut().map(|l| l.extend(outside)));
    }
}

pub fn logged_again(reads: &[Read]) {
    if LOG.with_borrow_mut(|log| log.as_mut().map(|l| l.extend(reads.iter().cloned()))).is_some()
        && reads.iter().any(Read::own)
    {
        OWN.set(true);
    }
    served(reads);
}

pub fn recorded() -> Vec<Read> {
    OUTSIDE.with_borrow_mut(Option::take).unwrap_or_default()
}

pub fn aside<T>(f: impl FnOnce() -> T) -> T {
    let _logs = (Held::new(&LOG, None), Held::new(&OUTSIDE, None));
    f()
}

pub fn tried<T, E>(f: impl FnOnce() -> Result<T, E>) -> Result<T, E> {
    let logs = [&LOG, &OUTSIDE];
    let before = logs.map(|log| log.with_borrow(|l| l.as_ref().map_or(0, Vec::len)));
    let own = OWN.get();
    let out = f();
    if out.is_err() {
        for (log, len) in logs.into_iter().zip(before) {
            log.with_borrow_mut(|l| l.as_mut().map(|l| l.truncate(len)));
        }
        OWN.set(own);
    }
    out
}

pub fn held<T>(f: impl FnOnce() -> T) -> (T, Vec<Read>) {
    let logs = (Held::new(&LOG, Some(Vec::new())), Held::new(&OUTSIDE, Some(Vec::new())));
    let out = f();
    let mut reads = logs.0.end().unwrap_or_default();
    reads.extend(logs.1.end().unwrap_or_default());
    crate::caches::document::distinct(&mut reads);
    (out, reads)
}

pub fn logged<T>(f: impl FnOnce() -> T) -> (T, Vec<Read>) {
    struct Outer(Option<Vec<Read>>, bool);
    impl Drop for Outer {
        fn drop(&mut self) {
            let own = self.1 || self.0.is_some() && OWN.get();
            LOG.set(self.0.take());
            OWN.set(own);
        }
    }
    let mut outer = Outer(LOG.replace(Some(Vec::new())), own_read(true));
    let out = f();
    let mut reads = LOG.take().unwrap_or_default();
    crate::caches::document::distinct(&mut reads);
    if let Some(log) = &mut outer.0 {
        log.extend(reads.iter().cloned());
    }
    (out, reads)
}

fn own(path: &Path, asked: Asked) -> bool {
    asked == Asked::Own || !matches!(asked, Asked::Variable | Asked::Zone) && holds(path)
}

fn outside(path: &Path, asked: Asked) -> bool {
    !own(path, asked) || asked != Asked::Own && OPEN.with_borrow(|open| !open.is_empty() && open.contains(&key(path)))
}

/// The print is taken before a log is held, as taking it may ask in turn.
fn push(path: &Path, asked: Asked, print: impl FnOnce() -> u64) {
    let logged = LOG.with_borrow(Option::is_some);
    let outside = recording() && outside(path, asked);
    if !logged && !outside {
        return;
    }
    let print = print();
    let read = || Read { path: path.to_path_buf(), asked, print };
    if logged {
        LOG.with_borrow_mut(|log| log.as_mut().map(|l| l.push(read())));
        if own(path, asked) {
            OWN.set(true);
        }
    }
    if outside {
        OUTSIDE.with_borrow_mut(|log| log.as_mut().map(|l| l.push(read())));
    }
}

pub const NO_FILE: &str = "<input>";

pub fn is_empty() -> bool {
    FILES.with_borrow(|files| files.keys().all(|k| k.ends_with(NO_FILE)))
}

pub fn probed_own(path: &Path) {
    push(path, Asked::Own, || own_presence(path));
}

fn own_presence(path: &Path) -> u64 {
    use std::hash::{Hash, Hasher};
    text(path).map_or(0, |t| {
        let mut hasher = std::hash::DefaultHasher::new();
        t.hash(&mut hasher);
        hasher.finish().max(1)
    })
}

pub fn probed(path: &Path) {
    push(path, Asked::There, || presence(path));
}

pub fn is_file(path: &Path) -> bool {
    sized(path) > 0
}

pub fn exists(path: &Path) -> bool {
    push(path, Asked::Exists, || u64::from(path.exists()));
    path.exists()
}

pub fn names(dir: &Path) -> Vec<PathBuf> {
    walked(dir);
    listed(dir, false).into_iter().map(|name| dir.join(name)).collect()
}

pub fn walked(dir: &Path) {
    push(dir, Asked::Names, || names_print(dir, false));
}

pub fn other_case(path: &Path) -> Option<String> {
    push(path, Asked::OtherCase, || other_case_print(path));
    let name = path.file_name()?.to_str()?;
    listed(&crate::project::paths::dir_of(path), false).into_iter().find_map(|entry| {
        let entry = entry.to_str()?;
        (entry.eq_ignore_ascii_case(name) && entry != name && path.with_file_name(entry).is_file())
            .then(|| entry.to_string())
    })
}

fn other_case_print(path: &Path) -> u64 {
    aside(|| other_case(path)).map_or(0, |name| bytes_hash(name.as_bytes()) | 1)
}

pub fn folders(dir: &Path) {
    push(dir, Asked::Folders, || names_print(dir, true));
}

fn listed(dir: &Path, folders: bool) -> Vec<std::ffi::OsString> {
    let enters = |e: &std::fs::DirEntry| {
        !e.file_name().as_encoded_bytes().starts_with(b".")
            && e.file_type().is_ok_and(|t| t.is_dir() || t.is_symlink() && e.path().is_dir())
    };
    let entries = std::fs::read_dir(dir).into_iter().flatten().flatten();
    let mut names: Vec<_> = entries.filter(|e| !folders || enters(e)).map(|e| e.file_name()).collect();
    names.sort();
    names
}

pub fn names_print(dir: &Path, folders: bool) -> u64 {
    let mut digest = crate::util::digest::Digest::new();
    listed(dir, folders).iter().for_each(|name| digest.write(name.as_encoded_bytes()));
    digest.0
}

pub fn variable(name: &str) -> Option<String> {
    push(Path::new(name), Asked::Variable, || variable_print(Path::new(name)));
    std::env::var(name).ok()
}

fn variable_print(name: &Path) -> u64 {
    std::env::var_os(name).map_or(0, |v| bytes_hash(v.as_encoded_bytes()) | 1)
}

pub fn zone() -> Option<time::UtcOffset> {
    push(Path::new("the time zone"), Asked::Zone, zone_print);
    time::UtcOffset::current_local_offset().ok()
}

fn zone_print() -> u64 {
    time::UtcOffset::current_local_offset().map_or(0, |z| i64::from(z.whole_seconds()) as u64 | 1 << 32)
}

pub fn sized(path: &Path) -> u64 {
    probed(path);
    presence(path)
}

/// When the file on disk at `path` was last written, noted as asked (`\pdffilemoddate`). None for no file
/// and for one the overlay holds: text under edit has no time yet. Told in the local zone, which is as much
/// an input as the time.
pub fn dated(path: &Path) -> Option<time::OffsetDateTime> {
    push(path, Asked::Date, || stamp_of(modified(path)));
    modified(path)
}

fn modified(path: &Path) -> Option<time::OffsetDateTime> {
    if holds(path) {
        return None;
    }
    let at = time::OffsetDateTime::from(std::fs::metadata(path).ok()?.modified().ok()?);
    Some(at.to_offset(time::UtcOffset::local_offset_at(at).unwrap_or(time::UtcOffset::UTC)))
}

pub fn stamp_of(time: Option<time::OffsetDateTime>) -> u64 {
    let mut digest = crate::util::digest::Digest::new();
    time.map_or(0, |t| {
        digest.word(t.unix_timestamp_nanos() as u64);
        digest.word(i64::from(t.offset().whole_seconds()) as u64);
        digest.0 | 1
    })
}

fn presence(path: &Path) -> u64 {
    held_len(path).map_or(0, |len| 1 + u64::from(len.checked_ilog10().map_or(0, |d| d + 1)))
}

fn held_len(path: &Path) -> Option<u64> {
    match text(path) {
        Some(text) => Some(text.len() as u64),
        None => std::fs::metadata(path).ok().filter(std::fs::Metadata::is_file).map(|m| m.len()),
    }
}

pub fn len(path: &Path) -> Option<u64> {
    noted(path);
    held_len(path)
}

pub fn fingerprint(path: &Path) -> u64 {
    content_hash(path).map_or(0, |hash| hash.max(1))
}

pub fn print_of(bytes: &[u8]) -> u64 {
    bytes_hash(bytes).max(1)
}

pub fn noted(path: &Path) {
    push(path, Asked::Text, || fingerprint(path));
}

pub fn peek_bytes(path: &Path) -> std::io::Result<Vec<u8>> {
    read_bytes_unlogged(path)
}

pub fn peek(path: &Path) -> Option<String> {
    String::from_utf8(read_bytes_unlogged(path).ok()?).ok()
}

pub fn read_to_string(path: &Path) -> std::io::Result<String> {
    read_bytes(path).map(crate::engine::source::read_text)
}

/// `body` as [`read_to_string`] gave it for `path`, with the places of that file.
pub fn text_of(path: &Path, body: String) -> crate::text::Text {
    crate::text::Text::decoded(body, eight_bit(path))
}

pub fn eight_bit(path: &Path) -> bool {
    crate::util::read(path).is_ok_and(|bytes| std::str::from_utf8(&bytes).is_err())
}

/// Writes `text` back as the file on disk is encoded: latin-1 if [`read_to_string`] decoded it so,
/// and CRLF endings kept, so a fix's bare `\n` leaves no mixed endings. The original is read again,
/// since a fix may name a file this thread never read.
pub fn write(path: &Path, text: &str) -> std::io::Result<()> {
    let path = &super::paths::behind_link(path)?;
    let original = crate::util::read(path).unwrap_or_default();
    let text = if crlf(&original) { to_crlf(text) } else { text.to_string() };
    // Latin-1 is what `read_to_string` decoded, and only it reverses byte for byte;
    // a fix that inserts a character outside it leaves no choice but UTF-8.
    let latin1 = std::str::from_utf8(&original).is_err() && text.chars().all(|c| c as u32 <= 0xFF);
    let mut bytes: Vec<u8> = if latin1 { text.chars().map(|c| c as u32 as u8).collect() } else { text.into_bytes() };
    // the mark that reading took off stays in the file
    let mark = &original[..original.len() - crate::engine::source::without_bom(&original).len()];
    if !bytes.starts_with(mark) {
        bytes.splice(..0, mark.iter().copied());
    }
    crate::util::write_atomic(path, &bytes)
}

fn crlf(bytes: &[u8]) -> bool {
    let feeds = bytes.iter().filter(|&&b| b == b'\n').count();
    let returns = bytes.windows(2).filter(|w| w == b"\r\n").count();
    feeds > 0 && feeds == returns
}

fn to_crlf(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\n', "\r\n")
}

pub fn read_bytes(path: &Path) -> std::io::Result<Vec<u8>> {
    let bytes = read_bytes_unlogged(path);
    push(path, Asked::Text, || bytes.as_ref().map_or(0, |b| print_of(b)));
    bytes
}

pub fn read_held(path: &Path) -> std::io::Result<Vec<u8>> {
    let bytes = read_bytes_unlogged(path);
    push(path, Asked::Held, || bytes.as_ref().map_or(0, |b| print_of(b)));
    bytes
}

fn line_print(before: u64, line: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::hash::DefaultHasher::new();
    (before, line).hash(&mut hasher);
    hasher.finish().max(1)
}

fn lines_print<'l>(lines: impl Iterator<Item = &'l str>, k: u32) -> u64 {
    let (mut print, mut n) = (1, 0);
    for line in lines {
        (print, n) = (line_print(print, line), n + 1);
    }
    if n == k { print } else { 0 }
}

/// Notes that a `\read` stream took the last of `lines`, the first lines of `path`: all the run saw of the
/// file there. The entry of the line before moves on, so a file read to line k leaves one entry per stretch
/// of the log, not k.
pub fn took_lines(path: &Path, lines: &[String]) {
    let (k, Some(last)) = (lines.len() as u32, lines.last()) else { return };
    LOG.with_borrow_mut(|log| {
        let Some(log) = log.as_mut() else { return };
        match log.last_mut() {
            Some(r) if r.asked == Asked::Lines(k - 1) && r.path == path => {
                (r.asked, r.print) = (Asked::Lines(k), line_print(r.print, last));
            }
            _ => log.push(Read {
                path: path.to_path_buf(),
                asked: Asked::Lines(k),
                print: lines_print(lines.iter().map(String::as_str), k),
            }),
        }
    });
}

pub fn lines_taken(reads: &[Read], path: &Path) -> Option<u32> {
    let mut taken = None;
    let text = reads.iter().filter(|r| matches!(r.asked, Asked::Text | Asked::Lines(_)));
    for r in text.filter(|r| r.path.components().eq(path.components())) {
        match r.asked {
            Asked::Text => return None,
            Asked::Lines(k) => taken = taken.max(Some(k)),
            _ => {}
        }
    }
    taken
}

fn read_bytes_unlogged(path: &Path) -> std::io::Result<Vec<u8>> {
    match text(path) {
        // decoded from an 8-bit file, it is read as that file would hold it
        Some(text) => Ok(match eight_bit(path) && text.chars().all(|c| c as u32 <= 0xFF) {
            true => text.chars().map(|c| c as u32 as u8).collect(),
            false => text.into_bytes(),
        }),
        None => crate::util::read(path),
    }
}

/// Resolves the directory only (symlinks, `..`, Windows short names), as the overlay may hold a
/// file that does not exist.
fn key(path: &Path) -> PathBuf {
    let absolute = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    match (absolute.parent(), absolute.file_name()) {
        (Some(dir), Some(name)) => std::fs::canonicalize(dir).map_or(absolute.clone(), |dir| dir.join(name)),
        _ => absolute,
    }
}

static FOREIGN: std::sync::Mutex<std::collections::BTreeSet<u64>> =
    std::sync::Mutex::new(std::collections::BTreeSet::new());

pub fn set(path: &Path, text: String) {
    if crate::engine::source::foreign(&text).is_some() {
        FOREIGN.lock().unwrap_or_else(|e| e.into_inner()).insert(print_of(text.as_bytes()));
    }
    set_written(path, text);
}

pub fn decode(path: &Path, bytes: &[u8]) -> (String, Option<crate::engine::source::Invalid>) {
    let written = bytes.contains(&0xF4)
        && holds(path)
        && !FOREIGN.lock().unwrap_or_else(|e| e.into_inner()).contains(&print_of(bytes));
    match written {
        true => crate::engine::source::decode_written(bytes),
        false => crate::engine::source::decode_counted(bytes),
    }
}

pub fn set_written(path: &Path, text: String) {
    FILES.with(|files| files.borrow_mut().insert(key(path), text));
}

pub fn remove(path: &Path) {
    FILES.with(|files| files.borrow_mut().remove(&key(path)));
}

pub struct Placed(Vec<(PathBuf, Option<String>)>);

pub fn placed<'a>(put: fn(&Path, String), files: impl IntoIterator<Item = (&'a Path, String)>) -> Placed {
    let mut out = Placed(Vec::new());
    for (at, new) in files {
        out.0.push((at.to_path_buf(), text(at)));
        put(at, new);
    }
    out
}

impl Drop for Placed {
    fn drop(&mut self) {
        for (at, was) in self.0.drain(..).rev() {
            match was {
                Some(text) => set_written(&at, text),
                None => remove(&at),
            }
        }
    }
}

/// A key keeps the file's name, so most reads are told apart without resolving the directory, which
/// costs system calls.
fn held_key(files: &HashMap<PathBuf, String>, path: &Path) -> Option<PathBuf> {
    let name = path.file_name().filter(|n| !files.is_empty() && *n != "." && *n != "..");
    if name.is_some_and(|n| !files.keys().any(|k| k.file_name() == Some(n))) {
        return None;
    }
    (!files.is_empty()).then(|| key(path))
}

pub fn text(path: &Path) -> Option<String> {
    FILES.with_borrow(|files| files.get(&held_key(files, path)?).cloned())
}

pub fn holds(path: &Path) -> bool {
    FILES.with_borrow(|files| held_key(files, path).is_some_and(|k| files.contains_key(&k)))
}

pub fn files() -> HashMap<PathBuf, String> {
    FILES.with_borrow(Clone::clone)
}

pub fn with_files<T>(files: HashMap<PathBuf, String>, f: impl FnOnce() -> T) -> T {
    crate::util::slot::within(&FILES, files, f).0
}

pub fn clear() {
    FILES.with(|files| files.borrow_mut().clear());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> crate::util::TestDir {
        crate::util::TestDir::new(&format!("overlay-{name}"))
    }

    #[test]
    fn every_spelling_of_a_path_reaches_one_entry() {
        let dir = scratch("spelling");
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        set(&dir.join("sub/../f.tex"), "x".into());
        let resolved = std::fs::canonicalize(&dir).unwrap().join("f.tex");
        assert_eq!(text(&resolved).as_deref(), Some("x"));
        assert_eq!(read_to_string(&dir.join("f.tex")).unwrap(), "x");
        remove(&resolved);
        assert!(!holds(&dir.join("f.tex")));
    }

    #[test]
    fn a_question_asked_twice_is_logged_once() {
        let dir = scratch("asked-twice");
        let ask = |name: &str| read_to_string(&dir.join(name)).is_ok();
        let (_, reads) = logged(|| (ask("a.tex"), ask("b.tex"), ask("a.tex")));
        let (_, once) = logged(|| (ask("a.tex"), ask("b.tex")));
        assert!(!once.is_empty());
        assert_eq!(reads, once);
    }

    #[test]
    fn every_question_may_be_asked_while_a_run_is_recorded() {
        let dir = scratch("asked-recorded");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("Mark.tex"), "x").unwrap();
        let recorder = Recorder::start();
        log(true);
        for path in [dir.join("Mark.tex"), dir.join("mark.tex"), dir.join("none.tex"), dir.to_path_buf()] {
            probed_own(&path);
            probed(&path);
            let _ = (is_file(&path), exists(&path), sized(&path), len(&path));
            walked(&path);
            other_case(&path);
            folders(&path);
            dated(&path);
            let _ = (read_to_string(&path).ok(), read_bytes(&path).ok(), peek(&path));
        }
        variable("PATH");
        zone();
        let asked = log(false);
        assert!(asked.iter().any(|r| r.asked == Asked::OtherCase), "{asked:?}");
        let outside = recorder.reads();
        assert!(asked.iter().chain(&outside).all(Read::holds), "nothing changed meanwhile");
    }

    #[test]
    fn a_file_named_like_no_entry_is_told_apart_and_the_entry_still_found() {
        let dir = scratch("named");
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        set(&dir.join("a.tex"), "x".into());
        assert!(holds(&dir.join("sub/../a.tex")));
        assert_eq!(text(&dir.join("./a.tex")).as_deref(), Some("x"));
        assert!(!holds(&dir.join("sub/a.tex")));
        assert!(!holds(&dir.join("b.tex")));
        assert_eq!(text(&dir.join("b.tex")), None);
        remove(&dir.join("a.tex"));
    }

    #[test]
    fn an_empty_file_is_another_answer_than_none() {
        let dir = scratch("empty");
        let path = dir.join("file");
        let (none, held) = (Read::of(&path), logged(|| read_held(&path).is_err()).1);
        set(&path, String::new());
        assert!(!none.holds() && held.iter().all(|r| !r.holds()), "an empty text came");
        assert!(Read::of(&path).holds());
        remove(&path);
        std::fs::write(&path, "").unwrap();
        assert!(!none.holds(), "an empty file came");
        let empty = Read::of(&path);
        std::fs::remove_file(&path).unwrap();
        assert!(!empty.holds() && none.holds(), "the file went");
    }

    #[test]
    fn an_own_read_is_told_however_it_came_into_the_log() {
        let dir = scratch("own");
        let path = dir.join("file");
        set_written(&path, "x".into());
        let reads = logged(|| read_bytes(&path).is_ok()).1;
        assert!(!own_read(true), "no log was open around it");
        for way in ["inside a log", "logged again"] {
            log(true);
            own_read(true);
            match way {
                "logged again" => logged_again(&reads),
                _ => _ = logged(|| read_bytes(&path).is_ok()),
            }
            assert!(own_read(true), "{way}");
            assert_eq!(log(false), reads, "{way}");
        }
        remove(&path);
    }

    #[test]
    fn a_crlf_file_keeps_its_line_endings() {
        let dir = scratch("crlf");
        let path = dir.join("file");
        std::fs::write(&path, b"a\r\nb\r\n").unwrap();
        let text = read_to_string(&path).unwrap();
        write(&path, &text.replace("b", "b\nc")).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"a\r\nb\r\nc\r\n");
    }

    #[test]
    fn an_lf_file_keeps_its_line_endings() {
        let dir = scratch("lf");
        let path = dir.join("file");
        std::fs::write(&path, b"a\nb\n").unwrap();
        write(&path, "a\nb\nc\n").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"a\nb\nc\n");
    }

    #[test]
    fn a_latin_1_file_is_written_back_as_latin_1() {
        let dir = scratch("latin1");
        let path = dir.join("file");
        std::fs::write(&path, b"caf\xe9 -- x\n").unwrap();
        let text = read_to_string(&path).unwrap();
        assert!(text.contains("café"));
        write(&path, &text.replace("--", "-x-")).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"caf\xe9 -x- x\n");
    }
}
