#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Exit {
    /// The command ran and, for `lint`, found nothing over `lints.fail-on`.
    Ok = 0,
    /// The command could not run, a build failed, an output file could not be written, `lint` found what `lints.fail-on` fails on, or a query nothing of a name it was asked for.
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
