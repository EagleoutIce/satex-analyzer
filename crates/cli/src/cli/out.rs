use std::io::{self, Write};
use std::sync::Mutex;

static FAILED: Mutex<Option<io::Error>> = Mutex::new(None);

pub fn failed(error: &io::Error) {
    let mut first = crate::util::lock(&FAILED);
    first.get_or_insert_with(|| match error.raw_os_error() {
        Some(code) => io::Error::from_raw_os_error(code),
        None => io::Error::new(error.kind(), error.to_string()),
    });
}

/// On a terminal, `write!` output goes through [`super::render::terminal_safe`], as documents' text reaches it. Control codes
/// satex means are written as bytes.
pub struct Out(anstream::AutoStream<io::StdoutLock<'static>>, bool);

pub fn stdout() -> Out {
    Out(anstream::stdout().lock(), io::IsTerminal::is_terminal(&io::stdout()))
}

impl Write for Out {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.write(bytes).inspect_err(failed)
    }

    fn write_all(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.0.write_all(bytes).inspect_err(failed)
    }

    fn write_fmt(&mut self, args: std::fmt::Arguments<'_>) -> io::Result<()> {
        match self.1 {
            true => self.write_all(super::render::terminal_safe(&args.to_string()).as_bytes()),
            false => self.0.write_fmt(args).inspect_err(failed),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        self.0.flush().inspect_err(failed)
    }
}

/// a reader that went away (`| head`) has what it wanted
pub fn written() -> Result<(), String> {
    let _ = stdout().flush();
    match crate::util::lock(&FAILED).as_ref() {
        Some(error) if error.kind() != io::ErrorKind::BrokenPipe => Err(format!("standard output: {error}")),
        _ => Ok(()),
    }
}
