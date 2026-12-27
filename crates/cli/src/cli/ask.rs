//! Yes or no questions on the terminal.

use std::io::{BufRead, Write};

use crate::project::config::Consent;

/// Whether a person sees a question of this process and can answer it. `may_ask`: the command reads no terminal input
/// of its own.
pub fn possible(may_ask: bool) -> bool {
    use crate::util::progress::terminal;
    may_ask && terminal(std::io::stdin()) && terminal(std::io::stdout()) && terminal(std::io::stderr())
}

/// The answer to `question`, asked a second time after a word that is none. Enter gives `on_enter`. `None` leaves the
/// question open, as the end of the input does.
pub fn ask(
    question: &str,
    on_enter: Option<Consent>,
    input: &mut impl BufRead,
    out: &mut impl Write,
) -> Option<Consent> {
    for _ in 0..2 {
        let _ = write!(out, "satex: {question} ");
        let _ = out.flush();
        let mut line = String::new();
        if input.read_line(&mut line).is_err() || line.is_empty() {
            return None;
        }
        match line.trim().to_ascii_lowercase().as_str() {
            "" => return on_enter,
            "y" | "yes" => return Some(Consent::Yes),
            "n" | "no" => return Some(Consent::No),
            _ => {}
        }
        let _ = writeln!(out, "satex: answer y or n");
    }
    None
}
