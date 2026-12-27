#[macro_use]
pub mod names;
pub mod building;
pub mod color;
pub mod digest;
pub mod ends;
pub mod equiv;
pub mod guard;
pub mod keys;
pub mod kpathsea;
pub mod markdown;
pub mod nearest;
pub mod process;
pub mod progress;
pub mod seen;
pub mod slot;
pub mod stamp;
pub mod style;
pub use style::terminal_safe;
pub mod url;
pub mod work;

/// `count word`, with an `s` unless the count is one ("1 file", "3 files").
pub fn plural(count: usize, word: &str) -> String {
    format!("{count} {word}{}", if count == 1 { "" } else { "s" })
}

/// Up to `most` of `pieces` in a row, the same for a `seed` on every machine: the broken input a parser is tested on.
#[doc(hidden)]
pub fn scrambled(seed: u64, pieces: &[&str], most: usize) -> String {
    // xorshift64*
    let mut state = seed.wrapping_add(1).wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    let mut below = |n: usize| {
        state ^= state >> 12;
        state ^= state << 25;
        state ^= state >> 27;
        (state.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 33) as usize % n.max(1)
    };
    (0..below(most + 1)).map(|_| pieces[below(pieces.len())]).collect()
}

/// What no reader of outside text expects, TeX's marks among it, mixed into [`broken`]'s pieces.
const HOSTILE: [&str; 22] = [
    "\\",
    "{",
    "}",
    "[",
    "]",
    "%",
    "",
    " ",
    "\n",
    "\r",
    "\t",
    "é",
    "ß",
    "\u{301}",
    "😀",
    "\u{feff}",
    "\0",
    "a",
    "1",
    "-1",
    "99999999999999999999",
    ".",
];

/// `count` [`scrambled`] texts of up to `most` pieces, from a reader's own delimiters and [`HOSTILE`].
#[doc(hidden)]
pub fn broken<'a>(own: &[&'a str], most: usize, count: u64) -> impl Iterator<Item = String> + use<'a> {
    let pieces: Vec<&str> = own.iter().copied().chain(HOSTILE).collect();
    (0..count).map(move |seed| scrambled(seed, &pieces, most))
}

/// A `valid` binary file cut at each length, with each byte overwritten, and random bytes under its first ones.
#[doc(hidden)]
pub fn damaged(valid: &[u8]) -> impl Iterator<Item = Vec<u8>> + '_ {
    let cut = (0..=valid.len()).map(|n| valid[..n].to_vec());
    let overwritten = (0..valid.len()).flat_map(move |i| {
        [0x00, 0x01, 0x7f, 0x80, 0xff].map(|b| {
            let mut out = valid.to_vec();
            out[i] = b;
            out
        })
    });
    let random = (0..2000u64).map(move |seed| {
        let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
        let mut next = || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state >> 32) as u8
        };
        let kept = usize::from(next()) % (valid.len().min(32) + 1);
        let mut out = valid[..kept].to_vec();
        out.extend((0..usize::from(next())).map(|_| next()));
        out
    });
    cut.chain(overwritten).chain(random)
}

/// The processors this process may use, 1 where the system does not say.
pub fn cores() -> usize {
    std::thread::available_parallelism().map_or(1, usize::from)
}

/// `m` locked, even if a panicking holder poisoned it (the data stays usable).
pub fn lock<T>(m: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Moves whenever work goes on: a step of a run, a rule, a file read. Where it stands still for longer than
/// `limits.seconds` allows, the process ends (`analysis::budget::hold`).
pub static BEAT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Work goes on ([`BEAT`]).
#[inline]
pub fn beat() {
    BEAT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}

/// `limits.file`: the longest file read, 0 for none ([`read`]).
static LONGEST: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(256 << 20);

/// Sets `limits.file`.
pub fn set_longest(bytes: u64) {
    LONGEST.store(bytes, std::sync::atomic::Ordering::Relaxed);
}

/// The error of a file not read for `why`, named once.
fn refused(path: &std::path::Path, why: String) -> std::io::Error {
    static SAID: std::sync::Mutex<std::collections::BTreeSet<std::path::PathBuf>> =
        std::sync::Mutex::new(std::collections::BTreeSet::new());
    if lock(&SAID).insert(path.to_path_buf()) {
        progress::message(format_args!("satex: {} is not read: {why}", path.display()));
    }
    std::io::Error::other(why)
}

/// A regular file, opened to read. Any other is refused before it is opened: opening a pipe waits for its writer.
/// Every file a project may bring is opened here (`tests/it/layering.rs`).
pub fn open(path: impl AsRef<std::path::Path>) -> std::io::Result<std::fs::File> {
    let path = path.as_ref();
    beat();
    match std::fs::metadata(path)? {
        meta if meta.is_dir() => Err(std::io::ErrorKind::IsADirectory.into()),
        meta if !meta.is_file() => Err(refused(path, "no regular file".into())),
        _ => std::fs::File::open(path),
    }
}

/// How long a named pipe may stand without a writer.
#[cfg(unix)]
const WRITER: std::time::Duration = std::time::Duration::from_secs(5);

/// Whether `path` names an open file or a device (`/dev/stdout`, `/proc/self/fd/1`), and not a file in a memory folder
/// (`/dev/shm`).
fn of_the_system(path: &std::path::Path) -> bool {
    let folder = path.parent().and_then(|dir| dir.canonicalize().ok()).unwrap_or_default();
    folder.starts_with("/proc") || ["/dev", "/dev/fd"].iter().any(|dir| folder == std::path::Path::new(dir))
}

/// What the user names as the input, also a pipe. One in a folder that nothing writes to is an error after
/// [`WRITER`], never a wait for ever: the folder may have brought it.
pub fn open_given(path: &std::path::Path) -> std::io::Result<Box<dyn std::io::Read>> {
    #[cfg(unix)]
    {
        use std::os::{fd::AsRawFd, unix::fs::FileTypeExt, unix::fs::OpenOptionsExt};
        // `<(…)` and stdin have had their writer
        if std::fs::metadata(path)?.file_type().is_fifo() && !of_the_system(path) {
            let mut file = std::fs::File::options().read(true).custom_flags(libc::O_NONBLOCK).open(path)?;
            let (began, mut first) = (std::time::Instant::now(), [0]);
            let read = loop {
                match std::io::Read::read(&mut file, &mut first) {
                    Ok(0) if began.elapsed() > WRITER => {
                        return Err(std::io::Error::other("a pipe that nothing writes to"));
                    }
                    Ok(0) => std::thread::sleep(std::time::Duration::from_millis(10)),
                    // a writer that has yet to write
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break 0,
                    read => break read?,
                }
            };
            // SAFETY: sets the flags of a descriptor `file` owns.
            if unsafe { libc::fcntl(file.as_raw_fd(), libc::F_SETFL, 0) } < 0 {
                return Err(std::io::Error::last_os_error());
            }
            return Ok(Box::new(std::io::Read::chain(std::io::Cursor::new(first[..read].to_vec()), file)));
        }
    }
    Ok(Box::new(std::fs::File::open(path)?))
}

/// The first `most` bytes of the file at `path`.
pub fn head(path: impl AsRef<std::path::Path>, most: u64) -> std::io::Result<Vec<u8>> {
    let mut out = Vec::new();
    std::io::Read::read_to_end(&mut std::io::Read::take(open(path)?, most), &mut out)?;
    Ok(out)
}

/// All of the file at `path`, however long: what TeX reads or satex wrote, to compare or copy it.
pub fn read_whole(path: impl AsRef<std::path::Path>) -> std::io::Result<Vec<u8>> {
    head(path, u64::MAX)
}

/// What [`open`] opens, with its permissions, put at `to` as [`write_atomic`] puts a file.
pub fn copy(from: impl AsRef<std::path::Path>, to: impl AsRef<std::path::Path>) -> std::io::Result<u64> {
    let mut source = open(from)?;
    let mode = source.metadata()?.permissions();
    place(to.as_ref(), Some(mode), |file| std::io::copy(&mut source, file))
}

/// The bytes of a file someone else wrote: a regular one ([`open`]) no longer than `limits.file`, so a disk's worth
/// of zeros takes no memory.
pub fn read(path: impl AsRef<std::path::Path>) -> std::io::Result<Vec<u8>> {
    let path = path.as_ref();
    if path == std::path::Path::new("/dev/null") {
        return Ok(Vec::new());
    }
    let file = open(path)?;
    let meta = file.metadata()?;
    let longest = LONGEST.load(std::sync::atomic::Ordering::Relaxed);
    let most = if longest == 0 { u64::MAX } else { longest };
    let too_long = || format!("longer than limits.file ({})", bytesize::ByteSize::b(longest).display().iec());
    if meta.len() > most {
        return Err(refused(path, too_long()));
    }
    let mut out = Vec::with_capacity(meta.len() as usize);
    // It may have grown since.
    std::io::Read::read_to_end(&mut std::io::Read::take(file, most.saturating_add(1)), &mut out)?;
    if out.len() as u64 > most { Err(refused(path, too_long())) } else { Ok(out) }
}

/// [`read`], as text.
pub fn read_to_string(path: impl AsRef<std::path::Path>) -> std::io::Result<String> {
    String::from_utf8(read(path)?).map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))
}

/// A hidden temporary file beside `target`, unique per process and call, to rename into its place.
pub fn temporary_for(target: &std::path::Path) -> std::path::PathBuf {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let name = target.file_name().unwrap_or_default().to_string_lossy();
    // a file system takes 255 bytes, some fewer
    let name = &name[..name.floor_char_boundary(100)];
    target.with_file_name(format!(".{name}.{}-{n}.tmp", std::process::id()))
}

/// The name of the file that `name` is a temporary of ([`temporary_for`]), as far as it was kept.
pub fn temporary_of(name: &str) -> Option<&str> {
    let (name, unique) = name.strip_prefix('.')?.strip_suffix(".tmp")?.rsplit_once('.')?;
    let (pid, n) = unique.split_once('-')?;
    [pid, n].iter().all(|n| n.parse::<u64>().is_ok()).then_some(name)
}

/// A file made anew beside `target`, to rename into its place, and its path. Never one that stands there already:
/// a link planted under a guessed name would be followed.
pub fn fresh_beside(target: &std::path::Path) -> std::io::Result<(std::path::PathBuf, std::fs::File)> {
    loop {
        let path = temporary_for(target);
        match std::fs::File::create_new(&path) {
            // left by a killed process of the same number: the next name
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            made => return made.map(|file| (path, file)),
        }
    }
}

/// A folder made anew beside `target`. A process number alone names none: containers that share the folder
/// have the same ones. For this user alone.
pub fn fresh_dir(target: &std::path::Path) -> std::io::Result<std::path::PathBuf> {
    loop {
        let path = temporary_for(target);
        match new_dir(&path) {
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            made => return made.map(|()| path),
        }
    }
}

/// [`fresh_dir`] among the temporary files: others write there too, so no name in it is ever fixed or taken up again.
#[allow(clippy::disallowed_methods)] // its name is new and its folder this user's
pub fn fresh_temp(name: &str) -> std::io::Result<std::path::PathBuf> {
    fresh_dir(&std::env::temp_dir().join(name))
}

/// A new folder for this user alone under `root`, `<process>-<its start>-<name>-<count>`. Those of processes that
/// ended without removing theirs go first, where `/proc` tells: a killed process cleans up nothing.
pub fn process_folder(root: &std::path::Path, name: &str) -> std::io::Result<std::path::PathBuf> {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    private_dir(root)?;
    remove_ended(root);
    let pid = std::process::id();
    let start = started(pid).unwrap_or_default();
    loop {
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let path = root.join(format!("{pid}-{start}-{name}-{n}"));
        match new_dir(&path) {
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            made => return made.map(|()| path),
        }
    }
}

/// When the process `pid` started, in the system's ticks: with its number it names one process for good.
fn started(pid: u32) -> Option<String> {
    let stat = read_to_string(format!("/proc/{pid}/stat")).ok()?;
    // field 22; the command before it, in parentheses, may hold spaces
    stat.rsplit_once(')')?.1.split_whitespace().nth(19).map(str::to_string)
}

/// Removes the [`process_folder`]s under `root` whose process has ended. Other names are not ours.
fn remove_ended(root: &std::path::Path) {
    if !std::path::Path::new("/proc/self").exists() {
        return;
    }
    for entry in std::fs::read_dir(root).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let mut fields = name.to_str().unwrap_or_default().splitn(3, '-');
        let (Some(Ok(pid)), Some(start)) = (fields.next().map(str::parse::<u32>), fields.next()) else { continue };
        if started(pid).as_deref() != Some(start) {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

/// A test's folder among the temporary files, removed when dropped, also by a panic.
#[doc(hidden)]
pub struct TestDir(std::path::PathBuf);

impl TestDir {
    /// A [`process_folder`], so a killed test's goes with the next test run. Not hidden: a search passes over hidden
    /// folders.
    #[allow(clippy::disallowed_methods)] // its name is new and its folder this user's
    pub fn new(name: &str) -> Self {
        let root = std::env::temp_dir().join("satex-testdirs");
        Self(process_folder(&root, name).expect("a folder for the test"))
    }
}

impl std::ops::Deref for TestDir {
    type Target = std::path::Path;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl AsRef<std::path::Path> for TestDir {
    fn as_ref(&self) -> &std::path::Path {
        &self.0
    }
}

impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Writes `bytes` to `target` whole or not at all: to a [`fresh_beside`] it, renamed over the name. No reader sees
/// half a file, two writers never share a temporary, and a link at the name is replaced, never followed: a project
/// or a restored cache may bring one that points at a file of the user. A missing folder is made, the file's
/// permissions stay, and a failure leaves no temporary. What is no regular file (a pipe, `/dev/stdout`) is written in place.
pub fn write_atomic(target: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    // `/dev/stdout` is a link of the system's, to the terminal, a pipe or the file the shell opened
    if std::fs::metadata(target).is_ok_and(|m| !m.is_file() || of_the_system(target)) {
        return std::io::Write::write_all(&mut std::fs::OpenOptions::new().append(true).open(target)?, bytes);
    }
    replace(target, bytes)
}

/// [`write_atomic`] where no device can stand: what is there is replaced, whatever it is.
fn replace(target: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    let old = std::fs::symlink_metadata(target).ok().filter(|m| m.is_file()).map(|m| m.permissions());
    place(target, old, |file| std::io::Write::write_all(file, bytes))
}

/// Puts what `write` writes at `target`, with the permissions `mode`: to a [`fresh_beside`] it, renamed over the name.
fn place<T>(
    target: &std::path::Path,
    mode: Option<std::fs::Permissions>,
    write: impl FnOnce(&mut std::fs::File) -> std::io::Result<T>,
) -> std::io::Result<T> {
    let (temporary, mut file) = fresh_beside(target).or_else(|e| match target.parent() {
        Some(dir) if e.kind() == std::io::ErrorKind::NotFound => {
            std::fs::create_dir_all(dir).and_then(|()| fresh_beside(target))
        }
        _ => Err(e),
    })?;
    write(&mut file)
        .and_then(|made| mode.map_or(Ok(()), |m| std::fs::set_permissions(&temporary, m)).map(|()| made))
        .and_then(|made| {
            drop(file);
            std::fs::rename(&temporary, target).map(|()| made)
        })
        .inspect_err(|_| drop(std::fs::remove_file(&temporary)))
}

/// Whether a terminal acts on `c` instead of showing it: a control, or a mark that reorders the line's text.
pub fn acts(c: char) -> bool {
    c.is_control() || matches!(c, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
}

/// `text` as one line for a terminal, what [`acts`] in it as `�`: a file may have any name.
pub fn one_line(text: &str) -> String {
    text.chars().map(|c| if acts(c) { '\u{FFFD}' } else { c }).collect()
}

/// Lines a tool printed, for a terminal: every character that [`acts`] shows as `�`, as TeX prints the name of a file
/// as it is.
pub fn tool_text(text: &str) -> String {
    let shown = |c| if acts(c) && !matches!(c, '\n' | '\t') { '\u{FFFD}' } else { c };
    text.chars().filter(|c| *c != '\r').map(shown).collect()
}

/// A message of satex's as every one is printed: [`terminal_safe`], and a line break in it (in a file's name, in what
/// a tool said) starts no line at the margin, where satex's own messages start.
pub fn message_text(text: &str) -> String {
    let mut lines = text.split('\n');
    let first = lines.next().unwrap_or_default().to_string();
    let hung = |l: &str| if l.is_empty() || l.starts_with(' ') { format!("\n{l}") } else { format!("\n  {l}") };
    terminal_safe(&(first + &lines.map(hung).collect::<String>()))
}

/// `relative` below `root` as a path to write to, its folders made. An error when a name in it is no plain one
/// (`..`, a drive) or a folder on the way is a link out of `root`. `root` itself is the caller's word and may be a link.
pub fn place_within(root: &std::path::Path, relative: &std::path::Path) -> std::io::Result<std::path::PathBuf> {
    use std::io::{Error, ErrorKind};
    let outside = || Error::other(format!("{} leads out of {}", relative.display(), root.display()));
    let names: Vec<_> = (relative.components())
        .filter(|c| *c != std::path::Component::CurDir)
        .map(|c| if let std::path::Component::Normal(n) = c { Some(n) } else { None })
        .collect::<Option<_>>()
        .ok_or_else(outside)?;
    let (name, folders) = names.split_last().ok_or_else(outside)?;
    let root = if root.as_os_str().is_empty() { std::path::Path::new(".") } else { root };
    std::fs::create_dir_all(root)?;
    let root = std::fs::canonicalize(root)?;
    let mut at = root.clone();
    for folder in folders {
        at.push(folder);
        match std::fs::canonicalize(&at) {
            Ok(real) if real.starts_with(&root) => at = real,
            Ok(_) => return Err(outside()),
            // a dangling link has no target yet, and making the folder fails on it
            Err(e) if e.kind() == ErrorKind::NotFound => std::fs::create_dir(&at)?,
            Err(e) => return Err(e),
        }
    }
    Ok(at.join(name))
}

/// `bytes` as the file at [`place_within`] `root`, whole or not at all, in place of what a project may have prepared
/// under that name: a link, a pipe.
pub fn write_within(root: &std::path::Path, relative: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    replace(&place_within(root, relative)?, bytes)
}

/// `path` emptied, to append to: a log that other processes write to as well.
pub fn fresh_log(path: &std::path::Path) -> std::io::Result<std::fs::File> {
    write_atomic(path, b"")?;
    std::fs::OpenOptions::new().append(true).open(path)
}

/// `path` to append to, made where it is missing, and an error where a link stands that is not the system's.
#[allow(clippy::disallowed_methods)] // follows no link
pub fn append(path: &std::path::Path) -> std::io::Result<std::fs::File> {
    let mut options = std::fs::File::options();
    options.append(true).create(true);
    #[cfg(unix)]
    if !of_the_system(path) {
        std::os::unix::fs::OpenOptionsExt::custom_flags(&mut options, libc::O_NOFOLLOW);
    }
    options.open(path)
}

/// `path` to read and write, never truncated, and an error where a link stands. Windows locks only a handle opened
/// so, not one to append.
#[allow(clippy::disallowed_methods)] // follows no link
pub fn open_rw(path: &std::path::Path, create: bool) -> std::io::Result<std::fs::File> {
    let mut options = std::fs::File::options();
    options.read(true).write(true).create(create).truncate(false);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::custom_flags(&mut options, libc::O_NOFOLLOW);
    options.open(path)
}

/// Makes `dir` and what is missing above it, for this user alone: caches hold what was read from the documents.
/// A folder that is there keeps its permissions, a shared cache is the user's choice.
pub fn private_dir(dir: &std::path::Path) -> std::io::Result<()> {
    private().recursive(true).create(dir)
}

/// The folder `dir` made for this user alone, an error where anything stands.
pub fn new_dir(dir: &std::path::Path) -> std::io::Result<()> {
    private().create(dir)
}

fn private() -> std::fs::DirBuilder {
    #[allow(unused_mut)]
    let mut builder = std::fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder
}

/// [`private_dir`] for a folder that only satex names: one an older satex made open to others is closed to them.
pub fn own_dir(dir: &std::path::Path) -> std::io::Result<()> {
    private_dir(dir)?;
    #[cfg(unix)]
    std::fs::set_permissions(dir, std::os::unix::fs::PermissionsExt::from_mode(0o700))?;
    Ok(())
}

/// `text` if it fits `limit` terminal columns, else its start with `…` in the last one. Every text that is
/// cut short is cut here.
pub fn elide(text: &str, limit: usize) -> String {
    match unicode_width::UnicodeWidthStr::width(text) <= limit {
        true => text.to_string(),
        false => format!("{}…", split_at_width(text, limit.saturating_sub(1)).0),
    }
}

/// `text` parted behind the most of it that fits `limit` terminal columns. A character and the marks on it
/// (an accent, an emoji's selector) stay together.
pub fn split_at_width(text: &str, limit: usize) -> (&str, &str) {
    use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};
    let (mut used, mut chars) = (0, text.char_indices().peekable());
    while let Some((at, _)) = chars.next() {
        while chars.next_if(|(_, c)| c.width() == Some(0)).is_some() {}
        used += text[at..chars.peek().map_or(text.len(), |next| next.0)].width();
        if used > limit {
            return text.split_at(at);
        }
    }
    (text, "")
}

/// The time since the Unix epoch (zero if the clock is before it).
pub fn unix_now() -> std::time::Duration {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default()
}

/// `f` of each item, on a thread each where one starts, else here: the browser's build has none,
/// and `std::thread::scope`'s `spawn` panicked there ("failed to spawn thread"). The results in order.
pub fn spread<T: Send, R: Send>(items: Vec<T>, f: impl Fn(T) -> R + Sync) -> Vec<R> {
    use std::sync::Mutex;
    let cells: Vec<Mutex<Option<T>>> = items.into_iter().map(|t| Mutex::new(Some(t))).collect();
    let f = &f;
    let take = |cell: &Mutex<Option<T>>| lock(cell).take();
    let guarded = guard::guarded();
    std::thread::scope(|scope| {
        let handles: Vec<_> = (cells.iter())
            .map(|cell| {
                std::thread::Builder::new().spawn_scoped(scope, || guard::run(guarded, || take(cell).map(f))).ok()
            })
            .collect();
        (handles.into_iter().zip(&cells))
            .map(|(handle, cell)| match handle {
                Some(h) => match h.join().unwrap_or_else(|e| (Err(e), None)) {
                    (Ok(r), _) => r,
                    (Err(payload), at) => guard::resume(payload, at),
                },
                // no thread started: the item is still in its cell
                None => take(cell).map(f),
            })
            .map(|r| r.expect("each item runs once"))
            .collect()
    })
}

/// `f` of each item on up to `workers` threads (`Limits::workers` in the configuration says how many
/// a run may start), the results in order. One worker is the caller itself. Every pool of work is this one.
pub fn parallel<T: Sync, R: Send>(workers: usize, items: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let workers = workers.min(items.len());
    if workers <= 1 {
        return items.iter().map(f).collect();
    }
    let next = AtomicUsize::new(0);
    let work = |_| {
        let mut done = Vec::new();
        while let Some((i, item)) = Some(next.fetch_add(1, Ordering::Relaxed)).and_then(|i| Some((i, items.get(i)?))) {
            done.push((i, f(item)));
            beat();
        }
        done
    };
    let mut all: Vec<(usize, R)> = spread((0..workers).collect(), work).into_iter().flatten().collect();
    all.sort_unstable_by_key(|(i, _)| *i);
    all.into_iter().map(|(_, r)| r).collect()
}

/// Waits up to 2 s for `done`. A lock this process released stays held while a process
/// another thread spawns has yet to `exec`: the child holds a copy of every open file
/// until then (with one thread spawning, 17 % of releases were still held right after,
/// target/scratch/forkflock). So a test asks for released, not released at once.
pub fn eventually(mut done: impl FnMut() -> bool) -> bool {
    (0..100).any(|_| {
        done() || {
            std::thread::sleep(std::time::Duration::from_millis(20));
            false
        }
    }) || done()
}

/// Diagnostic codes, fact tags and metadata are `&'static str`; cached ones are interned once per process.
pub fn leak(text: &str) -> &'static str {
    static SEEN: std::sync::Mutex<Vec<&'static str>> = std::sync::Mutex::new(Vec::new());
    let mut seen = lock(&SEEN);
    if let Some(found) = seen.iter().find(|s| **s == text) {
        return found;
    }
    let leaked: &'static str = Box::leak(text.to_string().into_boxed_str());
    seen.push(leaked);
    leaked
}

static PROGRAM: std::sync::OnceLock<String> = std::sync::OnceLock::new();

/// Names the program for what it keeps ([`program_id`]): a digest of all its source. The first call counts.
pub fn set_program_id(id: &str) {
    let _ = PROGRAM.set(id.to_string());
}

/// What tells this program from another build. Values its rules and queries computed are kept under it.
/// A program that never said goes by its own file.
pub fn program_id() -> &'static str {
    PROGRAM.get_or_init(|| {
        let file = std::env::current_exe().and_then(|exe| Ok((std::fs::metadata(&exe)?, exe)));
        file.map_or_else(
            |_| format!("process-{}", std::process::id()),
            |(m, exe)| format!("{}-{}-{:?}", exe.display(), m.len(), m.modified().ok()),
        )
    })
}

#[cfg(test)]
mod tests {
    /// Pins the pools that counted cores themselves (reading a package cache took 8 threads at `--threads 1`), and a
    /// pool handing back its results out of order.
    #[test]
    fn a_pool_starts_no_more_threads_than_the_limit() {
        let items: Vec<u32> = (0..64).collect();
        for workers in [1, 3] {
            let seen = std::sync::Mutex::new(std::collections::HashSet::new());
            let doubled = super::parallel(workers, &items, |n| {
                super::lock(&seen).insert(std::thread::current().id());
                std::thread::sleep(std::time::Duration::from_millis(1));
                n * 2
            });
            assert_eq!(doubled, items.iter().map(|n| n * 2).collect::<Vec<_>>(), "in order");
            let seen = seen.into_inner().unwrap();
            assert!(seen.len() <= workers, "{} threads for {workers}", seen.len());
            assert_eq!(workers == 1, seen.contains(&std::thread::current().id()), "one worker is the caller");
        }
    }

    /// Every way to write leaves alone the file that a link at its name points to: the link goes, or the write fails.
    #[cfg(unix)]
    #[test]
    fn a_write_never_goes_through_a_link() {
        let dir = super::TestDir::new("through");
        let (theirs, from) = (dir.join("theirs"), dir.join("from"));
        std::fs::write(&from, "ours\n").unwrap();
        type Way<'a> = (&'a str, &'a dyn Fn(&std::path::Path) -> bool);
        let ways: [Way; 5] = [
            ("write_atomic", &|p| super::write_atomic(p, b"ours\n").is_ok()),
            ("copy", &|p| super::copy(&from, p).is_ok()),
            ("fresh_log", &|p| super::fresh_log(p).is_ok()),
            ("append", &|p| super::append(p).is_ok()),
            ("open_rw", &|p| super::open_rw(p, true).is_ok()),
        ];
        for (name, way) in ways {
            for there in [true, false] {
                let _ = std::fs::remove_file(&theirs);
                if there {
                    std::fs::write(&theirs, "theirs\n").unwrap();
                }
                let at = dir.join(format!("{name}-{there}"));
                std::os::unix::fs::symlink(&theirs, &at).unwrap();
                let wrote = way(&at);
                assert_eq!(std::fs::read_to_string(&theirs).ok().as_deref(), there.then_some("theirs\n"), "{name}");
                assert_eq!(wrote, !at.is_symlink(), "{name}: written in the link's place, or refused");
            }
        }
    }

    /// A folder satex makes is this user's alone, and one an older satex left open is closed.
    #[cfg(unix)]
    #[test]
    fn own_folders_are_private() {
        use std::os::unix::fs::PermissionsExt;
        let mode = |p: &std::path::Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        let dir = super::TestDir::new("private");
        assert_eq!(mode(&dir), 0o700);
        let old = dir.join("old");
        std::fs::create_dir(&old).unwrap();
        std::fs::set_permissions(&old, PermissionsExt::from_mode(0o755)).unwrap();
        super::own_dir(&old).unwrap();
        assert_eq!(mode(&old), 0o700);
    }

    /// A temporary's name gives its file's back, and no other name does.
    #[test]
    fn a_temporary_is_known_by_its_name() {
        let made = super::temporary_for(std::path::Path::new("dir/a.postcard"));
        assert_eq!(super::temporary_of(made.file_name().unwrap().to_str().unwrap()), Some("a.postcard"));
        for theirs in ["notes.tmp", ".notes.tmp", ".notes.1.tmp", ".notes.a-1.tmp"] {
            assert_eq!(super::temporary_of(theirs), None, "{theirs}");
        }
    }

    /// A file is replaced whatever its name's length, and in a memory folder, where the text was appended to the old.
    #[test]
    fn a_file_is_replaced() {
        for (root, name) in [(std::env::temp_dir(), "é".repeat(120)), ("/dev/shm".into(), "main.tex".into())] {
            let dir = root.join(format!("satex-replaced-{}", std::process::id()));
            if std::fs::create_dir_all(&dir).is_err() {
                continue;
            }
            let target = dir.join(name);
            std::fs::write(&target, "old\n").unwrap();
            let wrote = super::write_atomic(&target, b"new\n");
            let got = std::fs::read_to_string(&target);
            let _ = std::fs::remove_dir_all(&dir);
            wrote.unwrap();
            assert_eq!(got.unwrap(), "new\n", "{}", target.display());
        }
    }
}

#[cfg(test)]
mod broken_input {
    use super::*;

    /// Any line is cut to any width.
    #[test]
    fn no_line_is_too_broken() {
        for text in broken(&["\u{1b}[", "m", "  ", "- "], 14, 10_000) {
            one_line(&text);
            tool_text(&text);
            terminal_safe(&text);
            message_text(&text);
            for limit in [0, 1, 2, 5, usize::MAX] {
                elide(&text, limit);
                split_at_width(&text, limit);
                crate::util::progress::wrap(&text, limit, "  ");
            }
        }
    }
}
