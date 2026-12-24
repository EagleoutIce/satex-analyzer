#[macro_use]
pub(crate) mod names;
pub mod color;
pub(crate) mod digest;
pub mod equiv;
pub mod guard;
pub mod keys;
pub(crate) mod markdown;
pub(crate) mod nearest;
pub mod process;
pub mod progress;
pub(crate) mod stamp;
pub mod timing;
pub mod url;

/// `count word`, with an `s` unless the count is one ("1 file", "3 files").
pub fn plural(count: usize, word: &str) -> String {
    format!("{count} {word}{}", if count == 1 { "" } else { "s" })
}

/// The processors this process may use, 1 where the system does not say.
pub fn cores() -> usize {
    std::thread::available_parallelism().map_or(1, usize::from)
}

/// `m` locked, even if a panicking holder poisoned it (the data stays usable).
pub fn lock<T>(m: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// A hidden temporary file beside `target`, unique per process and call, to rename into its place.
pub(crate) fn temporary_for(target: &std::path::Path) -> std::path::PathBuf {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let name = target.file_name().unwrap_or_default().to_string_lossy();
    target.with_file_name(format!(".{name}.{}-{n}.tmp", std::process::id()))
}

/// Writes `bytes` to `target` whole or not at all: to a [`temporary_for`] it, renamed over it. No reader sees
/// half a file, and two writers never share a temporary. A missing folder is made, a link's target is
/// replaced, the file's permissions stay, and a failure leaves no temporary. What is no regular file (a pipe,
/// a device) is written in place: a rename would replace it.
pub fn write_atomic(target: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    let target = &std::fs::canonicalize(target).unwrap_or_else(|_| target.to_path_buf());
    let old = std::fs::metadata(target).ok();
    if old.as_ref().is_some_and(|m| !m.is_file()) {
        return std::io::Write::write_all(&mut std::fs::OpenOptions::new().write(true).open(target)?, bytes);
    }
    let temporary = temporary_for(target);
    let write = || std::fs::write(&temporary, bytes);
    write()
        .or_else(|e| match target.parent() {
            Some(dir) if e.kind() == std::io::ErrorKind::NotFound => {
                std::fs::create_dir_all(dir).and_then(|()| write())
            }
            _ => Err(e),
        })
        .and_then(|()| old.map_or(Ok(()), |m| std::fs::set_permissions(&temporary, m.permissions())))
        .and_then(|()| std::fs::rename(&temporary, target))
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

/// Text for a terminal: the styles and file links satex writes (`ESC [ … m`,
/// `ESC ] 8 ; ; … ESC \`) stay, and every other control character, which a
/// document's text or a file name may carry, shows as `�`: nothing printed
/// moves the cursor, clears the screen or retitles the terminal.
pub fn terminal_safe(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        let kept = match c {
            '\x1b' => {
                let style = rest[1..].strip_prefix('[').and_then(|r| {
                    let params = r.find(|c: char| !c.is_ascii_digit() && c != ';' && c != ':')?;
                    r[params..].starts_with('m').then_some(2 + params + 1)
                });
                // not prose: an OSC 8 hyperlink
                let link = rest[1..].strip_prefix("]8;").and_then(|r| {
                    let end = r.find("\x1b\\")?;
                    (!r[..end].contains(|c: char| c.is_control())).then_some(4 + end + 2)
                });
                style.or(link)
            }
            '\n' | '\t' => Some(1),
            c if acts(c) => None,
            c => Some(c.len_utf8()),
        };
        match kept {
            Some(n) => {
                out.push_str(&rest[..n]);
                rest = &rest[n..];
            }
            None => {
                out.push('\u{FFFD}');
                rest = &rest[c.len_utf8()..];
            }
        }
    }
    out
}

/// A message of satex's as every one is printed: [`terminal_safe`], and a line break in it (in a file's name, in what
/// a tool said) starts no line at the margin, where satex's own messages start.
pub fn message_text(text: &str) -> String {
    let mut lines = text.split('\n');
    let first = lines.next().unwrap_or_default().to_string();
    let hung = |l: &str| if l.is_empty() || l.starts_with(' ') { format!("\n{l}") } else { format!("\n  {l}") };
    terminal_safe(&(first + &lines.map(hung).collect::<String>()))
}

/// `text` if it fits `limit` terminal columns, else its start with `…` in the last one. Every text that is
/// cut short is cut here.
pub fn elide(text: &str, limit: usize) -> String {
    use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};
    if text.width() <= limit {
        return text.to_string();
    }
    let mut used = 0;
    let fits = |c: &char| {
        used += c.width().unwrap_or(0);
        used < limit
    };
    text.chars().take_while(fits).chain(['…']).collect()
}

/// The time since the Unix epoch (zero if the clock is before it).
pub fn unix_now() -> std::time::Duration {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default()
}

/// `f` of each item, on a thread each where one starts, else here: the browser's build has none,
/// and `std::thread::scope`'s `spawn` panicked there ("failed to spawn thread"). The results in order.
pub(crate) fn spread<T: Send, R: Send>(items: Vec<T>, f: impl Fn(T) -> R + Sync) -> Vec<R> {
    use std::sync::Mutex;
    let cells: Vec<Mutex<Option<T>>> = items.into_iter().map(|t| Mutex::new(Some(t))).collect();
    let f = &f;
    let take = |cell: &Mutex<Option<T>>| lock(cell).take();
    std::thread::scope(|scope| {
        let handles: Vec<_> = (cells.iter())
            .map(|cell| std::thread::Builder::new().spawn_scoped(scope, || take(cell).map(f)).ok())
            .collect();
        (handles.into_iter().zip(&cells))
            .map(|(handle, cell)| match handle {
                Some(h) => h.join().unwrap_or_else(|e| std::panic::resume_unwind(e)),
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
#[cfg(test)]
pub(crate) fn eventually(mut done: impl FnMut() -> bool) -> bool {
    (0..100).any(|_| {
        done() || {
            std::thread::sleep(std::time::Duration::from_millis(20));
            false
        }
    }) || done()
}

#[cfg(test)]
mod tests {
    /// Intuition: a pool starts no more threads than it is given, whatever the work. Pins the pools that
    /// counted cores themselves (reading a package cache took 8 threads at `--threads 1`), and a pool
    /// handing back its results out of order.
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
}
