//! A build's processes as one group, so that none outlives the build: `satex compile` runs
//! latexmk, which runs the engine, BibTeX, makeindex and what the document's shell escape starts.
//! Ending only the process one started leaves the rest running without a parent.
//!
//! Who starts a build ([`lead`]) makes it the leader of a new process group and ends that
//! group whole ([`end`]). The kernel tells the leader when its starter ends, however it ends
//! (`PR_SET_PDEATHSIG`, Linux), and a `satex compile` that leads a group ends the group with
//! itself ([`die_together`]). Unix only: elsewhere a build ends as a single process.
use std::process::{Child, Command};

/// `command` as the leader of a new process group, told (SIGTERM) when this process ends.
pub fn lead(command: &mut Command) {
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(command, 0);
    #[cfg(target_os = "linux")]
    // SAFETY: runs between fork and exec, where only async-signal-safe calls are allowed:
    // `prctl` is one and touches no memory of the parent.
    unsafe {
        std::os::unix::process::CommandExt::pre_exec(command, || {
            libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM);
            Ok(())
        });
    }
    #[cfg(not(unix))]
    let _ = command;
}

/// `command` without the descriptors this process was handed, but its standard three: a helper
/// that outlives who started it (a format dump, an analysis aside, a warm engine and its reaper)
/// must not keep open what the starter's own caller holds, such as the lock file of a wrapping
/// `flock` or a pipe someone reads to its end. They are closed as the command starts (Linux).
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

/// Ends the group `child` leads ([`lead`]) and waits for the child.
pub fn end(child: &mut Child) {
    #[cfg(unix)]
    // SAFETY: `killpg` only sends a signal. The child is not waited for yet, so its number
    // still names it and the group it leads, never a later process.
    unsafe {
        libc::killpg(child.id() as libc::pid_t, libc::SIGKILL);
    }
    let _ = child.kill();
    let _ = child.wait();
}

/// `command`'s output, unless `stop` gives a reason first: then it is killed with every process
/// it started ([`end`]), and the reason is the error.
pub(crate) fn output_unless(
    command: &mut Command,
    stop: impl Fn() -> Option<String>,
) -> std::io::Result<std::process::Output> {
    use std::process::Stdio;
    lead(command);
    let mut child = command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
    // read both pipes meanwhile: a full pipe would stall the child
    let pipe = |p: Option<Box<dyn std::io::Read + Send>>| {
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            p.map(|mut p| p.read_to_end(&mut bytes));
            bytes
        })
    };
    let out = pipe(child.stdout.take().map(|p| Box::new(p) as _));
    let err = pipe(child.stderr.take().map(|p| Box::new(p) as _));
    let mut pause = std::time::Duration::from_millis(1);
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if let Some(why) = stop() {
            end(&mut child);
            return Err(std::io::Error::new(std::io::ErrorKind::Interrupted, why));
        }
        std::thread::sleep(pause);
        pause = (pause * 2).min(std::time::Duration::from_millis(20));
    };
    Ok(std::process::Output { status, stdout: out.join().unwrap_or_default(), stderr: err.join().unwrap_or_default() })
}

/// For a build (`satex compile`): when this process leads its group (started by [`lead`], or a
/// shell's job), SIGTERM and SIGHUP end the whole group, so every tool the build started ends
/// with it. In another's group the signals stay as they are: the group is not this build's.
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
    /// A helper started [`super::alone`] has none of the descriptors its starter was handed, a
    /// plain child has them. Pins: `flock lock satex compile` held `lock` for as long as the
    /// build's warm engine, format dump or analysis aside lived (seen as a build slot kept busy).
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
