//! Standard output: one writer that remembers the first error, so that a command whose output was
//! lost fails ([`written`]) while each place that writes goes on as if it had been written.

use std::io::{self, Write};
use std::sync::Mutex;

static FAILED: Mutex<Option<io::Error>> = Mutex::new(None);

/// Remembers an error of standard output for [`written`].
pub fn failed(error: &io::Error) {
    let mut first = FAILED.lock().unwrap_or_else(|e| e.into_inner());
    first.get_or_insert_with(|| match error.raw_os_error() {
        Some(code) => io::Error::from_raw_os_error(code),
        None => io::Error::new(error.kind(), error.to_string()),
    });
}

/// Standard output, colored as the terminal and `--color` say.
pub struct Out(anstream::AutoStream<io::StdoutLock<'static>>);

/// Standard output for a command: what every `write!` of its text goes to.
pub fn stdout() -> Out {
    Out(anstream::stdout().lock())
}

impl Write for Out {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.write(bytes).inspect_err(failed)
    }

    fn write_all(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.0.write_all(bytes).inspect_err(failed)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.0.flush().inspect_err(failed)
    }
}

/// Whether all output so far arrived. A reader that went away (`| head`) has what it wanted.
pub fn written() -> Result<(), String> {
    let _ = stdout().flush();
    match FAILED.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        Some(error) if error.kind() != io::ErrorKind::BrokenPipe => Err(format!("standard output: {error}")),
        _ => Ok(()),
    }
}
