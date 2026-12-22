//! The exit status of the `satex` binary: one list, so `main`, the full-screen views and the
//! documentation say the same.

/// How a command ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Exit {
    /// The command ran and, for `lint`, found nothing over `lints.fail-on`.
    Ok = 0,
    /// The command could not run, a build failed, an output file could not be written, `compat`
    /// found a release that lacks a use, or `lint` found what `lints.fail-on` fails on.
    Failed = 1,
    /// The command line did not parse (clap's own exit).
    Usage = 2,
    /// Ctrl+C in a full-screen view.
    Interrupted = 130,
    /// The reader of standard output went away (SIGPIPE).
    Pipe = 141,
}

impl Exit {
    pub fn code(self) -> i32 {
        self as i32
    }

    pub fn exit(self) -> ! {
        std::process::exit(self.code())
    }
}
