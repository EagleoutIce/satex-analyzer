//! A program satex starts and may have to stop, with everything it started in turn:
//! `crate::cli::group` says when a build's are.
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

/// What `kpsewhich args` prints (in `dir`, if given), empty if it cannot run.
pub fn kpsewhich(args: &[&str], dir: Option<&std::path::Path>) -> String {
    let mut command = Command::new("kpsewhich");
    command.args(args).current_dir(dir.unwrap_or(std::path::Path::new(".")));
    command.output().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default()
}

/// Sends `signal` (`TERM`, `INT`, `KILL`) to the process `pid` by `kill(1)`.
pub fn kill(pid: impl std::fmt::Display, signal: &str) {
    let _ = Command::new("kill").args([format!("-{signal}"), pid.to_string()]).status();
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
pub fn output_unless(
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
