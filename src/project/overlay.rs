//! File contents standing in for what is on disk: `satex lint --fix` applies its edits here,
//! reruns the analysis on them, and writes files only once the fixes settle. The interpreter runs on
//! one thread, so the overlay is that thread's.

use crate::fixed::HashMap;
use std::cell::RefCell;
use std::path::{Path, PathBuf};

thread_local! {
    static FILES: RefCell<HashMap<PathBuf, String>> = RefCell::new(HashMap::default());
    /// The files read or looked for while [`log`] is on.
    static LOG: RefCell<Option<Vec<Read>>> = const { RefCell::new(None) };
    /// What [`record`] logs: the reads of files the run did not write itself.
    static OUTSIDE: RefCell<Option<Vec<Read>>> = const { RefCell::new(None) };
    /// Each file's [`fingerprint`] by its size and time.
    static PRINTS: RefCell<HashMap<PathBuf, (Stamp, u64)>> = RefCell::new(HashMap::default());
    /// Whether [`log`] took a read of a build's own file since [`own_read`] last asked.
    static OWN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Whether the log took a read of a file the build writes (or one the overlay holds) since `clear` last ran.
/// A run keeps its state right after such a read.
pub fn own_read(clear: bool) -> bool {
    match clear {
        true => OWN.replace(false),
        false => OWN.get(),
    }
}

/// A file's size and time.
type Stamp = (u64, std::time::SystemTime);

/// A file a run read, or only looked for: its path, and what it found.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Read {
    pub path: PathBuf,
    /// Whether it was only looked for.
    pub probe: bool,
    /// Whether only the overlay counts: a file of the build, whose copy
    /// an engine left on disk is not the run's ([`probed_own`]).
    pub own: bool,
    /// Whether only its time was asked ([`dated`]): `print` is that time.
    #[serde(default)]
    pub dated: bool,
    /// Its [`fingerprint`], or whether it was there.
    pub print: u64,
}

impl Read {
    /// The file at `path` as it is now, there or not.
    pub fn of(path: &Path) -> Read {
        Read { path: path.to_path_buf(), probe: false, own: false, dated: false, print: fingerprint(path) }
    }

    /// What a run finds of the file now.
    fn found(&self) -> u64 {
        match (self.own, self.probe) {
            _ if self.dated => stamp_of(modified(&self.path)),
            (true, _) => own_presence(&self.path),
            (_, true) => presence(&self.path),
            _ => fingerprint(&self.path),
        }
    }

    /// Whether the file is still what the run found.
    pub fn holds(&self) -> bool {
        self.print == self.found()
    }

    /// The file as it is now is what the run finds: for a run that goes on inside the file.
    pub fn renew(&mut self) {
        self.print = self.found();
    }
}

/// Starts logging the files read on this thread, or stops it: what was logged comes back.
pub fn log(on: bool) -> Vec<Read> {
    LOG.with_borrow_mut(|log| std::mem::replace(log, on.then(Vec::new))).unwrap_or_default()
}

/// Starts logging the reads of files outside the overlay on this thread,
/// unless it is on already: whether it started.
pub fn record() -> bool {
    OUTSIDE.with_borrow_mut(|log| log.is_none() && log.replace(Vec::new()).is_none())
}

/// Whether [`record`] logs on this thread.
pub fn recording() -> bool {
    OUTSIDE.with_borrow(Option::is_some)
}

/// [`record`] for as long as it lives: work that unwinds leaves no log on. Inside another
/// log it logs apart, and what it logged goes to the outer one too when it ends: a verdict
/// kept inside a kept lint holds on its reads, and so does the lint.
pub struct Recorder {
    /// The outer log, set aside while this one logs.
    outer: Option<Vec<Read>>,
    live: bool,
}

impl Recorder {
    pub fn start() -> Recorder {
        let outer = OUTSIDE.with_borrow_mut(|log| log.replace(Vec::new()));
        Recorder { outer, live: true }
    }

    /// What was logged since the start.
    pub fn reads(mut self) -> Vec<Read> {
        self.end()
    }

    fn end(&mut self) -> Vec<Read> {
        if !std::mem::replace(&mut self.live, false) {
            return Vec::new();
        }
        let inner = recorded();
        if let Some(mut outer) = self.outer.take() {
            outer.extend(inner.iter().cloned());
            OUTSIDE.set(Some(outer));
        }
        inner
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        self.end();
    }
}

/// Logs `reads` where [`record`] logs: what a kept verdict served in its place read.
pub fn served(reads: &[Read]) {
    OUTSIDE.with_borrow_mut(|log| log.as_mut().map(|l| l.extend(reads.iter().cloned())));
}

/// Stops [`record`]: what it logged.
pub fn recorded() -> Vec<Read> {
    OUTSIDE.with_borrow_mut(Option::take).unwrap_or_default()
}

/// `f`, whose reads no log keeps: work beside a run, which what the run depends on leaves out.
pub fn aside<T>(f: impl FnOnce() -> T) -> T {
    let logs = (LOG.take(), OUTSIDE.take());
    let out = f();
    LOG.set(logs.0);
    OUTSIDE.set(logs.1);
    out
}

fn push(path: &Path, probe: bool, own: bool, print: impl FnOnce() -> u64) {
    push_kind(path, probe, own, false, print)
}

fn push_kind(path: &Path, probe: bool, own: bool, dated: bool, print: impl FnOnce() -> u64) {
    let print = std::cell::LazyCell::new(print);
    let read = || Read { path: path.to_path_buf(), probe, own, dated, print: *print };
    if LOG.with_borrow_mut(|log| log.as_mut().map(|l| l.push(read()))).is_some() && (own || holds(path)) {
        OWN.set(true);
    }
    // A build file, or one the run wrote, is the run's own output.
    if !own && recording() && !holds(path) {
        OUTSIDE.with_borrow_mut(|log| log.as_mut().map(|l| l.push(read())));
    }
}

/// The name of a document read from no file. Its text is in the overlay under it (`satex -f -`), so
/// what reads the document by its name finds it.
pub const NO_FILE: &str = "<input>";

/// Whether the overlay holds no file. [`NO_FILE`] is none: what is kept for a document has its text.
pub fn is_empty() -> bool {
    FILES.with_borrow(|files| files.keys().all(|k| k.ends_with(NO_FILE)))
}

/// Notes that a run looked for `path`, a file of the build: only the
/// overlay's copy counts, so the log changes when the overlay does.
pub fn probed_own(path: &Path) {
    push(path, true, true, || own_presence(path));
}

/// What the overlay holds at `path`, as a hash, or 0.
fn own_presence(path: &Path) -> u64 {
    use std::hash::{Hash, Hasher};
    text(path).map_or(0, |t| {
        let mut hasher = std::hash::DefaultHasher::new();
        t.hash(&mut hasher);
        hasher.finish().max(1)
    })
}

/// Notes that a run looked for `path`, which is a file or not.
pub fn probed(path: &Path) {
    push(path, true, false, || presence(path));
}

/// Notes that a run looked for `path` and at how much it holds, and says which:
/// 0 not there, 1 empty, else 1 + the number of decimal digits of its size in bytes.
pub fn sized(path: &Path) -> u64 {
    probed(path);
    presence(path)
}

/// When the file on disk at `path` was last written, noted as asked (`\pdffilemoddate`). None for no file
/// and for one the overlay holds: text under edit has no time yet.
pub fn dated(path: &Path) -> Option<std::time::SystemTime> {
    push_kind(path, true, false, true, || stamp_of(modified(path)));
    modified(path)
}

fn modified(path: &Path) -> Option<std::time::SystemTime> {
    (!holds(path)).then(|| std::fs::metadata(path).ok()?.modified().ok()).flatten()
}

/// A file's time as a cache stamp: 0 for none.
pub fn stamp_of(time: Option<std::time::SystemTime>) -> u64 {
    time.and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_nanos() as u64 | 1)
}

/// What a run that only looks for `path` sees: 0 not there, 1 empty, else 1 + the digits of its size.
/// The digits stand through most edits, so a macro taking the size apart char by char (l3file's
/// `\tl_if_blank:nF`) reads one known length.
fn presence(path: &Path) -> u64 {
    held_len(path).map_or(0, |len| 1 + u64::from(len.checked_ilog10().map_or(0, |d| d + 1)))
}

/// The bytes of the file a run finds at `path`, the overlay's before the disk's. None: no file.
fn held_len(path: &Path) -> Option<u64> {
    match text(path) {
        Some(text) => Some(text.len() as u64),
        None => std::fs::metadata(path).ok().filter(std::fs::Metadata::is_file).map(|m| m.len()),
    }
}

/// [`held_len`] for a run that asks the size itself (`lfs.attributes`): it holds while the text does.
pub fn len(path: &Path) -> Option<u64> {
    noted(path);
    held_len(path)
}

/// What `path` holds now, as a hash: the overlay's text, else the file's bytes, else missing.
/// A file is read again only once its size or time changed.
pub fn fingerprint(path: &Path) -> u64 {
    let stamp = |m: std::fs::Metadata| Some((m.len(), m.modified().ok()?));
    let on_disk = !holds(path);
    let stamp = on_disk.then(|| std::fs::metadata(path).ok().and_then(stamp)).flatten();
    if let Some(stamp) = stamp
        && let Some((kept, print)) = PRINTS.with_borrow(|prints| prints.get(path).copied())
        && kept == stamp
    {
        return print;
    }
    let print = hash(&read_bytes_unlogged(path));
    if let Some(stamp) = stamp {
        PRINTS.with_borrow_mut(|prints| prints.insert(path.to_path_buf(), (stamp, print)));
    }
    print
}

/// The [`fingerprint`] of a file holding `bytes`.
pub fn print_of(bytes: &[u8]) -> u64 {
    hash(&Ok(bytes.to_vec()))
}

fn hash(bytes: &std::io::Result<Vec<u8>>) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::hash::DefaultHasher::new();
    bytes.as_ref().ok().hash(&mut hasher);
    hasher.finish()
}

/// Logs a read of `path`'s text that took it from elsewhere (a cache stamped with it): a run
/// that resumes past it holds only while the text does.
pub fn noted(path: &Path) {
    push(path, false, false, || fingerprint(path));
}

/// [`read_bytes`], not logged as a read of the run.
pub fn peek_bytes(path: &Path) -> std::io::Result<Vec<u8>> {
    read_bytes_unlogged(path)
}

/// The text at `path` when it is UTF-8, not logged as a read of the run: what [`set`] puts back as it was.
pub fn peek(path: &Path) -> Option<String> {
    String::from_utf8(read_bytes_unlogged(path).ok()?).ok()
}

/// [`crate::engine::source::read_text`] of [`read_bytes`].
pub fn read_to_string(path: &Path) -> std::io::Result<String> {
    read_bytes(path).map(crate::engine::source::read_text)
}

/// Writes `text` back as the file on disk is encoded: latin-1 if [`read_to_string`] decoded it so,
/// and CRLF endings kept, so a fix's bare `\n` leaves no mixed endings. The original is read again,
/// since a fix may name a file this thread never read.
pub fn write(path: &Path, text: &str) -> std::io::Result<()> {
    let original = std::fs::read(path).unwrap_or_default();
    let text = if crlf(&original) { to_crlf(text) } else { text.to_string() };
    match std::str::from_utf8(&original) {
        Ok(_) => std::fs::write(path, text),
        // Latin-1 is what `read_to_string` decoded, and only it reverses byte for byte;
        // a fix that inserts a character outside it leaves no choice but UTF-8.
        Err(_) if text.chars().all(|c| c as u32 <= 0xFF) => {
            std::fs::write(path, text.chars().map(|c| c as u32 as u8).collect::<Vec<u8>>())
        }
        Err(_) => std::fs::write(path, text),
    }
}

/// Whether every line ending in `bytes` is a CRLF.
fn crlf(bytes: &[u8]) -> bool {
    let feeds = bytes.iter().filter(|&&b| b == b'\n').count();
    let returns = bytes.windows(2).filter(|w| w == b"\r\n").count();
    feeds > 0 && feeds == returns
}

fn to_crlf(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\n', "\r\n")
}

/// A file's bytes, as [`crate::engine::source::decode`] wants them: what the
/// overlay holds for it, or what is on disk.
pub fn read_bytes(path: &Path) -> std::io::Result<Vec<u8>> {
    let bytes = read_bytes_unlogged(path);
    push(path, false, false, || hash(&bytes));
    bytes
}

fn read_bytes_unlogged(path: &Path) -> std::io::Result<Vec<u8>> {
    match text(path) {
        // The overlay holds a file as it is written, so its bytes are its.
        Some(text) => Ok(text.into_bytes()),
        None => std::fs::read(path),
    }
}

/// The one name `path` names: its directory with symlinks, `..` and short names (`RUNNER~1`,
/// `/var` for `/private/var`) resolved, so every spelling reaches one entry. The overlay may hold a
/// file that does not exist, so only its directory is resolved.
fn key(path: &Path) -> PathBuf {
    let absolute = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    match (absolute.parent(), absolute.file_name()) {
        (Some(dir), Some(name)) => std::fs::canonicalize(dir).map_or(absolute.clone(), |dir| dir.join(name)),
        _ => absolute,
    }
}

pub fn set(path: &Path, text: String) {
    FILES.with(|files| files.borrow_mut().insert(key(path), text));
}

pub fn remove(path: &Path) {
    FILES.with(|files| files.borrow_mut().remove(&key(path)));
}

/// `path`'s [`key`] where the overlay may hold it. A key keeps the file's own name, so most reads
/// are told apart without resolving the directory, which costs a system call per component (in the
/// browser a walk of the file system at every file a resumed run checks).
fn held_key(files: &HashMap<PathBuf, String>, path: &Path) -> Option<PathBuf> {
    let name = path.file_name().filter(|n| !files.is_empty() && *n != "." && *n != "..");
    if name.is_some_and(|n| !files.keys().any(|k| k.file_name() == Some(n))) {
        return None;
    }
    (!files.is_empty()).then(|| key(path))
}

/// What the overlay holds at `path`, never what is on disk.
pub fn text(path: &Path) -> Option<String> {
    FILES.with_borrow(|files| files.get(&held_key(files, path)?).cloned())
}

/// Whether the overlay holds `path`.
pub fn holds(path: &Path) -> bool {
    FILES.with_borrow(|files| held_key(files, path).is_some_and(|k| files.contains_key(&k)))
}

pub fn clear() {
    FILES.with(|files| files.borrow_mut().clear());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!("satex-overlay-{name}-{}", std::process::id()));
        let _ = std::fs::remove_file(&path);
        path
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
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Intuition: a resumed run asks about every file it read, and a name no entry has is told apart
    /// without resolving its directory (`held_key`). Pins that a same-named file elsewhere is not held,
    /// while every spelling of the held file is.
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
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_crlf_file_keeps_its_line_endings() {
        let path = scratch("crlf");
        std::fs::write(&path, b"a\r\nb\r\n").unwrap();
        let text = read_to_string(&path).unwrap();
        write(&path, &text.replace("b", "b\nc")).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"a\r\nb\r\nc\r\n");
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn an_lf_file_keeps_its_line_endings() {
        let path = scratch("lf");
        std::fs::write(&path, b"a\nb\n").unwrap();
        write(&path, "a\nb\nc\n").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"a\nb\nc\n");
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn a_latin_1_file_is_written_back_as_latin_1() {
        let path = scratch("latin1");
        std::fs::write(&path, b"caf\xe9 -- x\n").unwrap();
        let text = read_to_string(&path).unwrap();
        assert!(text.contains("café"));
        write(&path, &text.replace("--", "-x-")).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"caf\xe9 -x- x\n");
        let _ = std::fs::remove_file(&path);
    }
}
