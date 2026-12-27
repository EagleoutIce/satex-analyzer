//! Asking for and downloading the packages a run lacked ([`crate::lsp::store`]).

use std::io::{BufRead, Write};
use std::path::Path;

use crate::analysis::machine::Analysis;
use crate::cli::{ask, render};
use crate::lsp::store::{Store, answered};
use crate::plugins::packages::lacking;
use crate::project::config::{Config, Consent};

fn say(out: &mut impl Write, text: &str) {
    let _ = writeln!(out, "{}", render::report(&format!("satex: {text}")));
}

/// [`offer`] on this process's terminal: a question only where a person sees it and can answer.
pub fn after(analysis: &Analysis, cfg: &Config, may_ask: bool) -> bool {
    let quiet = crate::caches::background::opted_out(|name| std::env::var_os(name));
    let interactive = !quiet && ask::possible(may_ask);
    let global = crate::project::config::global_config_file();
    offer(analysis, cfg, interactive, global.as_deref(), &mut std::io::stdin().lock(), &mut std::io::stderr())
}

/// After a run: the packages it lacked are downloaded where `texmf.missing` allows it, asked once on an `interactive`
/// terminal and recorded in `global`. Enter means not now. True when the run should be made again with them.
pub fn offer(
    analysis: &Analysis,
    cfg: &Config,
    interactive: bool,
    global: Option<&Path>,
    input: &mut impl BufRead,
    out: &mut impl Write,
) -> bool {
    let files = lacking(analysis);
    let Some(store) = Store::new(cfg).filter(|_| !files.is_empty()) else { return false };
    let mut choice = cfg.texmf.missing;
    if choice == Consent::Ask && interactive {
        let question = format!("{} (y: yes, n: never, Enter: not now)", store.question(&files));
        let Some(answer) = ask::ask(&question, None, input, out) else { return false };
        choice = answer;
        if let Err(why) = answered(choice, global) {
            say(out, &why);
        }
    }
    choice == Consent::Yes && store.bring(&files, &mut |text| say(out, text)).arrived
}
