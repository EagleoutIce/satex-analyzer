//! A build's processes (latexmk, engine, BibTeX, shell escapes) form one group, so none outlives it. Unix only.
pub use crate::caches::background::alone;
pub use crate::util::process::{end, lead, output_unless};

/// in another's group the signals stay as they are
pub fn die_together() {
    #[cfg(unix)]
    {
        extern "C" fn all(_: libc::c_int) {
            // SAFETY: `kill` is async-signal-safe; process 0 names the caller's own group.
            unsafe {
                libc::kill(0, libc::SIGKILL);
            }
        }
        // The full screen's signal handler makes the same check.
        if super::board::holds_signals() {
            return;
        }
        // SAFETY: plain libc calls. The handler only calls `kill`.
        unsafe {
            if libc::getpgrp() == libc::getpid() {
                let handler = all as extern "C" fn(libc::c_int) as libc::sighandler_t;
                libc::signal(libc::SIGTERM, handler);
                libc::signal(libc::SIGHUP, handler);
            }
        }
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    #[test]
    fn a_helper_started_alone_holds_no_descriptor_of_its_starter() {
        use std::os::fd::AsRawFd;
        let handed = std::fs::File::open("/proc/self/exe").unwrap();
        let fd = handed.as_raw_fd();
        // as a wrapper hands a descriptor on: not close-on-exec
        // SAFETY: `fcntl` on a descriptor this test owns.
        unsafe { libc::fcntl(fd, libc::F_SETFD, 0) };
        let has = |alone: bool| {
            let mut command = std::process::Command::new("sh");
            command.arg("-c").arg(format!("test -e /proc/self/fd/{fd}"));
            if alone {
                super::alone(&mut command);
            }
            command.status().unwrap().success()
        };
        assert!(has(false), "the plain child lost the descriptor: the test proves nothing");
        assert!(!has(true));
    }
}
