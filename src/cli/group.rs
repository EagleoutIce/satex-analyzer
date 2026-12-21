//! A build's processes as one group, so none outlives the build: `satex compile` runs latexmk,
//! which runs the engine, BibTeX, makeindex and the document's shell escape. Ending only the
//! process one started leaves the rest running without a parent.
//!
//! Whoever starts a build ([`lead`]) leads a new process group and ends it whole ([`end`]). The
//! kernel tells the leader when its starter ends, however it ends (`PR_SET_PDEATHSIG`, Linux), and
//! a `satex compile` leading a group ends it with itself ([`die_together`]). Unix only: elsewhere a
//! build ends as a single process.
use std::process::Command;

pub use crate::util::process::{end, lead, output_unless};

/// `command` without the descriptors this process was handed, only its standard three. A helper that
/// outlives its starter (a format dump, an analysis aside, a warm engine and its reaper) must not keep
/// what the starter's caller holds, such as a wrapping `flock` lock file or a pipe someone reads to its
/// end. They are closed as the command starts (Linux).
pub fn alone(command: &mut Command) {
    #[cfg(target_os = "linux")]
    // SAFETY: runs between fork and exec, where only async-signal-safe calls are allowed:
    // `close_range` is a plain system call. It only marks the descriptors close-on-exec, so the
    // pipe that reports a failed exec to the parent still works. It is called raw: glibc before
    // 2.34 (the aarch64 cross image) has no wrapper, and a kernel before 5.11 just says ENOSYS.
    unsafe {
        std::os::unix::process::CommandExt::pre_exec(command, || {
            libc::syscall(libc::SYS_close_range, 3, libc::c_uint::MAX, libc::CLOSE_RANGE_CLOEXEC);
            Ok(())
        });
    }
    #[cfg(not(target_os = "linux"))]
    let _ = command;
}

/// For a build (`satex compile`): if this process leads its group (started by [`lead`], or a shell's
/// job), SIGTERM and SIGHUP end the whole group, so every tool the build started ends too. In another's
/// group the signals stay as they are.
pub fn die_together() {
    #[cfg(unix)]
    {
        extern "C" fn all(_: libc::c_int) {
            // SAFETY: `kill` is async-signal-safe; process 0 names the caller's own group.
            unsafe {
                libc::kill(0, libc::SIGKILL);
            }
        }
        // The full screen's handler does this too, after giving the terminal back.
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
    /// A helper started by [`super::alone`] lacks the descriptors its starter was handed, unlike a plain
    /// child. Pins: `flock lock satex compile` held `lock` for as long as the build's warm engine, format
    /// dump or analysis aside lived (seen as a build slot kept busy).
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
