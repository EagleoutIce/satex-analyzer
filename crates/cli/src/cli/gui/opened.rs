//! The page `satex gui` hands the browser. A command line is read by every user of the machine, so the address with the
//! secret goes into a file only this user reads, and the browser is started with the file's path.

use std::io::Write;
use std::path::{Path, PathBuf};

/// Not hidden: a confined browser (Snap) reads the home folder's visible names only.
const PREFIX: &str = "satex-gui-open-";
const PAGE: &str = "open.html";

/// The folder of one server's page, removed when dropped or when a signal ends the server.
pub struct Opened(PathBuf);

impl Opened {
    pub fn page(&self) -> PathBuf {
        self.0.join(PAGE)
    }

    pub fn write(within: &Path, url: &str) -> std::io::Result<Opened> {
        remove_ended(within);
        // a new folder, or nothing: what stands there, a link too, is never written into
        let dir = within.join(format!("{PREFIX}{}", std::process::id()));
        crate::util::new_dir(&dir)?;
        let opened = Opened(dir);
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let page = format!(
            "<!doctype html><meta charset=utf-8><title>satex gui</title><meta http-equiv=refresh content=\"0;url={url}\">\
             <a href=\"{url}\">satex gui</a>\n"
        );
        options.open(opened.page())?.write_all(page.as_bytes())?;
        Ok(opened)
    }
}

impl Drop for Opened {
    fn drop(&mut self) {
        remove(&self.0);
    }
}

/// The page and its folder, nothing else that may be in it.
fn remove(dir: &Path) {
    let _ = std::fs::remove_file(dir.join(PAGE));
    let _ = std::fs::remove_dir(dir);
}

/// What servers left that were killed.
fn remove_ended(within: &Path) {
    let ended = |name: &str| name.strip_prefix(PREFIX)?.parse().ok().filter(|&pid| !super::alive(pid));
    for entry in std::fs::read_dir(within).into_iter().flatten().flatten() {
        if entry.file_name().to_str().and_then(ended).is_some() && entry.file_type().is_ok_and(|t| t.is_dir()) {
            remove(&entry.path());
        }
    }
}

/// Ctrl+C, a closed terminal or `kill` remove `opened` too, then do what they did before.
#[cfg(unix)]
pub fn remove_on_signal(opened: &Opened) {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    use std::sync::OnceLock;
    use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
    const SIGNALS: [libc::c_int; 3] = [libc::SIGINT, libc::SIGTERM, libc::SIGHUP];
    static PATHS: OnceLock<[CString; 2]> = OnceLock::new();
    static BEFORE: [AtomicUsize; 3] = [const { AtomicUsize::new(libc::SIG_DFL) }; 3];
    extern "C" fn remove_first(signal: libc::c_int) {
        let before = SIGNALS.iter().position(|&s| s == signal).map_or(libc::SIG_DFL, |i| BEFORE[i].load(SeqCst));
        // SAFETY: `unlink`, `rmdir`, `signal` and `raise` are async-signal-safe, and `get` only reads.
        unsafe {
            if let Some([page, dir]) = PATHS.get() {
                libc::unlink(page.as_ptr());
                libc::rmdir(dir.as_ptr());
            }
            libc::signal(signal, before);
            libc::raise(signal);
        }
    }
    let named = |p: &Path| CString::new(p.as_os_str().as_bytes()).ok();
    let (Some(page), Some(dir)) = (named(&opened.page()), named(&opened.0)) else { return };
    if PATHS.set([page, dir]).is_err() {
        return;
    }
    for (signal, before) in SIGNALS.into_iter().zip(&BEFORE) {
        let handler = remove_first as extern "C" fn(libc::c_int) as libc::sighandler_t;
        // SAFETY: plain libc calls. The handler makes async-signal-safe calls only.
        unsafe {
            let old = libc::signal(signal, handler);
            // one set to be ignored (`nohup`) stays ignored
            if old == libc::SIG_IGN {
                libc::signal(signal, old);
            }
            before.store(old, SeqCst);
        }
    }
}

#[cfg(not(unix))]
pub fn remove_on_signal(_: &Opened) {}
