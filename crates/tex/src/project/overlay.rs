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
    /// The files read or looked for while [`log`] is on.
    static LOG: RefCell<Option<Vec<Read>>> = const { RefCell::new(None) };
    /// What [`record`] logs: the reads of files the run did not write itself.
    static OUTSIDE: RefCell<Option<Vec<Read>>> = const { RefCell::new(None) };
    /// The files the overlay held when a [`Recorder::with_open`] began: texts a user has open, never the run's own.
    static OPEN: RefCell<Vec<PathBuf>> = const { RefCell::new(Vec::new()) };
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

/// What a run asked of the world outside it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
pub enum Asked {
    /// A file's text: its [`fingerprint`].
    Text,
    /// Whether a file is there, and at how much it holds ([`sized`]).
    There,
    /// Whether a file or folder is there ([`exists`]).
    Exists,
    /// A file of the build: only the overlay's counts, as a copy an engine left on disk is not the run's ([`probed_own`]).
    Own,
    /// When a file was written, in the zone it is told in ([`dated`]).
    Date,
    /// The names a folder holds ([`names`]).
    Names,
    /// The folders a folder holds ([`folders`]).
    Folders,
    /// Whether a file's folder has it under another case ([`other_case`]).
    OtherCase,
    /// An environment variable, named by the path ([`variable`]).
    Variable,
    /// The zone the clock on the wall shows ([`zone`]).
    Zone,
    /// A file's text as a `\read` stream holds it, any line of it yet to take: its [`fingerprint`] ([`read_held`]).
    Held,
    /// The first lines of a file, as many as a `\read` stream took ([`took_lines`]): their [`lines_print`].
    Lines(u32),
}

/// What a run read, or only looked for: where, what it asked, and what it found.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Read {
    pub path: PathBuf,
    pub asked: Asked,
    /// The answer, as a number.
    pub print: u64,
}

impl Read {
    /// The file at `path` as it is now, there or not.
    pub fn of(path: &Path) -> Read {
        Read { path: path.to_path_buf(), asked: Asked::Text, print: fingerprint(path) }
    }

    /// Its file named from the folder `here`, where it lies below it: [`Read::asked_from`] another folder it is
    /// the file of that name there.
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

    /// Whether it read a file's text.
    pub fn text(&self) -> bool {
        matches!(self.asked, Asked::Text | Asked::Held)
    }

    /// Whether it is of a build file, or one the run wrote: the run's own output.
    fn own(&self) -> bool {
        own(&self.path, self.asked)
    }

    /// What a run finds now.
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

    /// Whether it is still what the run found.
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

/// The log ([`log`]) is one run's while the result lives, and the one around it goes on after, however the run ends.
pub fn own_log() -> impl Sized {
    Held::new(&LOG, Some(Vec::new()))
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
    /// The outer log's [`OPEN`].
    open: Vec<PathBuf>,
    live: bool,
}

impl Recorder {
    pub fn start() -> Recorder {
        let outer = OUTSIDE.with_borrow_mut(|log| log.replace(Vec::new()));
        // The open texts stay named: what is logged in here goes to the outer log too, whose answer they change.
        Recorder { outer, open: OPEN.with_borrow(Clone::clone), live: true }
    }

    /// [`Recorder::start`], for an answer kept beside open documents: the texts the overlay holds now count as files.
    pub fn with_open() -> Recorder {
        let recorder = Recorder::start();
        OPEN.set(FILES.with_borrow(|files| files.keys().cloned().collect()));
        recorder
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

/// Logs `reads` where [`record`] logs, those of files outside the build: what a kept verdict or the part of
/// a run taken from an earlier one read, as it was found then.
pub fn served(reads: &[Read]) {
    if recording() {
        let outside: Vec<Read> = reads.iter().filter(|r| outside(&r.path, r.asked)).cloned().collect();
        OUTSIDE.with_borrow_mut(|log| log.as_mut().map(|l| l.extend(outside)));
    }
}

/// Logs `reads` in every log that is open, as when they were made: what is kept of work done before stands on them.
pub fn logged_again(reads: &[Read]) {
    if LOG.with_borrow_mut(|log| log.as_mut().map(|l| l.extend(reads.iter().cloned()))).is_some()
        && reads.iter().any(Read::own)
    {
        OWN.set(true);
    }
    served(reads);
}

/// Stops [`record`]: what it logged.
pub fn recorded() -> Vec<Read> {
    OUTSIDE.with_borrow_mut(Option::take).unwrap_or_default()
}

/// `f`, whose reads no log keeps: work beside a run, which what the run depends on leaves out.
pub fn aside<T>(f: impl FnOnce() -> T) -> T {
    let _logs = (Held::new(&LOG, None), Held::new(&OUTSIDE, None));
    f()
}

/// `f`, whose reads the logs keep only where it answers `Ok`: a kept result that does not stand here is not used,
/// so the run does not depend on what it asked.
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

/// `f`, and what it read, kept from the logs around it: the caller hands it to them later ([`logged_again`]).
pub fn held<T>(f: impl FnOnce() -> T) -> (T, Vec<Read>) {
    let logs = (Held::new(&LOG, Some(Vec::new())), Held::new(&OUTSIDE, Some(Vec::new())));
    let out = f();
    let mut reads = logs.0.end().unwrap_or_default();
    reads.extend(logs.1.end().unwrap_or_default());
    crate::caches::document::distinct(&mut reads);
    (out, reads)
}

/// `f`, and what it read or looked for, the overlay's files included: what an answer it gives stands on. A log
/// around it takes the same.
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

/// Whether [`record`]'s log takes a question: of a file the run did not write.
fn outside(path: &Path, asked: Asked) -> bool {
    !own(path, asked) || asked != Asked::Own && OPEN.with_borrow(|open| !open.is_empty() && open.contains(&key(path)))
}

/// Notes a question in the logs that are open. Its print is taken before a log is held: taking it may ask in turn.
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
    push(path, Asked::Own, || own_presence(path));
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
    push(path, Asked::There, || presence(path));
}

/// Whether a run finds a file at `path`, noted as looked for.
pub fn is_file(path: &Path) -> bool {
    sized(path) > 0
}

/// Whether a file or folder is on disk at `path`, noted as looked for.
pub fn exists(path: &Path) -> bool {
    push(path, Asked::Exists, || u64::from(path.exists()));
    path.exists()
}

/// What the folder `dir` holds, sorted, noted as asked.
pub fn names(dir: &Path) -> Vec<PathBuf> {
    walked(dir);
    listed(dir, false).into_iter().map(|name| dir.join(name)).collect()
}

/// Notes that a run asked what the folder `dir` holds: a name that comes or goes is another answer.
pub fn walked(dir: &Path) {
    push(dir, Asked::Names, || names_print(dir, false));
}

/// The name as on disk of a file that is `path` but for the case, noted as asked.
pub fn other_case(path: &Path) -> Option<String> {
    push(path, Asked::OtherCase, || other_case_print(path));
    let name = path.file_name()?.to_str()?;
    listed(&crate::project::paths::dir_of(path), false).into_iter().find_map(|entry| {
        let entry = entry.to_str()?;
        // The names before the file test: a stat per entry was a hot cost.
        (entry.eq_ignore_ascii_case(name) && entry != name && path.with_file_name(entry).is_file())
            .then(|| entry.to_string())
    })
}

fn other_case_print(path: &Path) -> u64 {
    aside(|| other_case(path)).map_or(0, |name| bytes_hash(name.as_bytes()) | 1)
}

/// Notes that a run looks in every folder `dir` holds.
pub fn folders(dir: &Path) {
    push(dir, Asked::Folders, || names_print(dir, true));
}

/// The names in `dir`, sorted, or only those of its folders kpathsea enters ([`crate::project::paths::below`]).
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

/// The digest of [`listed`].
pub fn names_print(dir: &Path, folders: bool) -> u64 {
    let mut digest = crate::util::digest::Digest::new();
    listed(dir, folders).iter().for_each(|name| digest.write(name.as_encoded_bytes()));
    digest.0
}

/// The environment variable `name`, noted as asked.
pub fn variable(name: &str) -> Option<String> {
    push(Path::new(name), Asked::Variable, || variable_print(Path::new(name)));
    std::env::var(name).ok()
}

fn variable_print(name: &Path) -> u64 {
    std::env::var_os(name).map_or(0, |v| bytes_hash(v.as_encoded_bytes()) | 1)
}

/// The zone the clock on the wall shows now, noted as asked.
pub fn zone() -> Option<time::UtcOffset> {
    push(Path::new("the time zone"), Asked::Zone, zone_print);
    time::UtcOffset::current_local_offset().ok()
}

fn zone_print() -> u64 {
    time::UtcOffset::current_local_offset().map_or(0, |z| i64::from(z.whole_seconds()) as u64 | 1 << 32)
}

/// Notes that a run looked for `path` and at how much it holds, and says which:
/// 0 not there, 1 empty, else 1 + the number of decimal digits of its size in bytes.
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

/// A file's time and zone as a cache stamp: 0 for none.
pub fn stamp_of(time: Option<time::OffsetDateTime>) -> u64 {
    let mut digest = crate::util::digest::Digest::new();
    time.map_or(0, |t| {
        digest.word(t.unix_timestamp_nanos() as u64);
        digest.word(i64::from(t.offset().whole_seconds()) as u64);
        digest.0 | 1
    })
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

/// What `path` holds now, as a hash: the overlay's text, else the file's bytes ([`content_hash`]), else 0.
pub fn fingerprint(path: &Path) -> u64 {
    content_hash(path).map_or(0, |hash| hash.max(1))
}

/// The [`fingerprint`] of a file holding `bytes`, never that of no file: an empty text hashes to 0.
pub fn print_of(bytes: &[u8]) -> u64 {
    bytes_hash(bytes).max(1)
}

/// Logs a read of `path`'s text that took it from elsewhere (a cache stamped with it): a run
/// that resumes past it holds only while the text does.
pub fn noted(path: &Path) {
    push(path, Asked::Text, || fingerprint(path));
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
    let path = &super::paths::behind_link(path)?;
    let original = crate::util::read(path).unwrap_or_default();
    let text = if crlf(&original) { to_crlf(text) } else { text.to_string() };
    // Latin-1 is what `read_to_string` decoded, and only it reverses byte for byte;
    // a fix that inserts a character outside it leaves no choice but UTF-8.
    let latin1 = std::str::from_utf8(&original).is_err() && text.chars().all(|c| c as u32 <= 0xFF);
    let bytes = if latin1 { text.chars().map(|c| c as u32 as u8).collect() } else { text.into_bytes() };
    crate::util::write_atomic(path, &bytes)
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
    push(path, Asked::Text, || bytes.as_ref().map_or(0, |b| print_of(b)));
    bytes
}

/// [`read_bytes`] for a `\read` stream: the text counts as read whole while the stream may take any line
/// of it, and [`took_lines`] says how far it went.
pub fn read_held(path: &Path) -> std::io::Result<Vec<u8>> {
    let bytes = read_bytes_unlogged(path);
    push(path, Asked::Held, || bytes.as_ref().map_or(0, |b| print_of(b)));
    bytes
}

/// One more line into a print of a file's first lines.
fn line_print(before: u64, line: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::hash::DefaultHasher::new();
    (before, line).hash(&mut hasher);
    hasher.finish().max(1)
}

/// The print of a file's first `k` lines, `lines`. 0 where it has fewer: a stream there met the end.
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

/// How many of its first lines the `\read` streams of a run with log `reads` took of the file at `path`, when
/// that is all the run read of its text. `None` for a file read otherwise too (`\input`, its size, a stream
/// that met its end), and for one no stream read.
pub fn lines_taken(reads: &[Read], path: &Path) -> Option<u32> {
    let mut taken = None;
    for r in reads.iter().filter(|r| r.path.components().eq(path.components())) {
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
        // The overlay holds a file as it is written, so its bytes are its.
        Some(text) => Ok(text.into_bytes()),
        None => crate::util::read(path),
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

/// The [`print_of`] each text a user gave that holds characters only a run may write, so no run is taken to have written it.
static FOREIGN: std::sync::Mutex<std::collections::BTreeSet<u64>> =
    std::sync::Mutex::new(std::collections::BTreeSet::new());

/// Holds a text the user gave: an editor's buffer, a fix, standard input.
pub fn set(path: &Path, text: String) {
    if crate::engine::source::foreign(&text).is_some() {
        FOREIGN.lock().unwrap_or_else(|e| e.into_inner()).insert(print_of(text.as_bytes()));
    }
    set_written(path, text);
}

/// The characters the engine reads in the `bytes` of `path`, and what of them was no UTF-8. Only a file that a run
/// wrote gives satex's own characters.
pub fn decode(path: &Path, bytes: &[u8]) -> (String, Option<crate::engine::source::Invalid>) {
    let written = bytes.contains(&0xF4)
        && holds(path)
        && !FOREIGN.lock().unwrap_or_else(|e| e.into_inner()).contains(&print_of(bytes));
    match written {
        true => crate::engine::source::decode_written(bytes),
        false => crate::engine::source::decode_counted(bytes),
    }
}

/// Holds a text a run wrote.
pub fn set_written(path: &Path, text: String) {
    FILES.with(|files| files.borrow_mut().insert(key(path), text));
}

pub fn remove(path: &Path) {
    FILES.with(|files| files.borrow_mut().remove(&key(path)));
}

/// Files that stand in the overlay while it lives, however the work they are for ends, and what stood there before.
pub struct Placed(Vec<(PathBuf, Option<String>)>);

/// Puts each text at its path until the result is dropped, by [`set`] or [`set_written`].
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
        // the last first: a path put twice gets back what stood before both
        for (at, was) in self.0.drain(..).rev() {
            match was {
                Some(text) => set_written(&at, text),
                None => remove(&at),
            }
        }
    }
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

/// What the overlay holds, for a thread that works for this one ([`with_files`]).
pub fn files() -> HashMap<PathBuf, String> {
    FILES.with_borrow(Clone::clone)
}

/// `f` with `files` as the overlay ([`files`]).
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

    /// Every question a run asks of the disk is noted while it is recorded, so each is asked here with
    /// both logs open. Bug pinned: the print of `other_case` asked in turn while the log was held, and every
    /// document with a missing `\input` ended in "satex hit a bug".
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

    /// A resumed run asks about every file it read, and a name no entry has is told apart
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
    }

    /// A run that looked for a file and found none says another thing than one that read an empty file.
    /// Bug pinned: both had print 0, so an answer kept without the file stood when an empty one came.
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

    /// A build's run keeps its state after it read a file of the build ([`own_read`]), however the read came
    /// into its log. Bug pinned: one made inside [`logged`], or logged again from a kept answer, was in the log untold.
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
