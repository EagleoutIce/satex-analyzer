//! SaTeX: static analysis for TeX and LaTeX.
#![forbid(unsafe_code)]
//!
//! An abstract interpreter that runs a document the way the engine would: the real
//! `latex.ltx`, expl3 and package code, with the TeX, e-TeX, pdfTeX and XeTeX primitives
//! implemented in Rust. It records definitions, uses, a dependency graph, occurrences
//! (labels, citations, environments) and the places it could not decide. Unknown values
//! stay unknown, undecided conditionals run on every path, and budgets bound every run.
//! The semantics are in [`SEMANTICS.md`](https://eagleoutice.github.io/satex-analyzer/SEMANTICS).
//!
//! The `satex` command-line tool is the main interface (`lint`, `explain`, `slice`,
//! `query`, `summary`, `lsp`, …), see the [documentation](https://eagleoutice.github.io/satex-analyzer/).
//! As a library:
//!
//! ```no_run
//! use satex::project::config::Config;
//! use satex::analysis::machine::Machine;
//!
//! let source = r"\documentclass{article}\newcommand\hi[1]{Hi #1}\begin{document}\hi{you}\end{document}";
//! let analysis = Machine::analyze(source, None, &Config::default());
//! for def in &analysis.facts.defs {
//!     println!("{} at {}", analysis.interner.cs(def.name), def.span);
//! }
//! for finding in satex::linter::lint(&analysis) {
//!     println!("{}", finding["message"]);
//! }
//! ```
//!
//! Entry points: [`analysis::machine::Machine::analyze`] runs a document,
//! [`queries::query`] answers questions about the result, [`linter`] reports findings,
//! and [`project::config::Config`] holds every `satex.yaml` setting.

#![cfg_attr(not(test), deny(clippy::disallowed_methods))]

pub use satex_cli::cli;
pub use satex_core::{Analysis, Config, Machine, analyze, invariant};
pub use satex_core::{analysis, caches, engine, fixed, knowledge, plugins, project, text, tlver, util};
#[cfg(feature = "lsp")]
pub use satex_editor::lsp;
pub use satex_reports::queries;
pub use satex_rules::linter;

pub const SOURCE_ID: &str = env!("SATEX_SOURCE_ID");

/// Without this call a library user gets no plugin rows, and every page is typeset anew.
pub fn install() {
    linter::install();
    #[cfg(feature = "lsp")]
    {
        _ = caches::document::JUDGE.set(lsp::output_fresh);
        _ = queries::request::TYPE_PLUGINS.set(lsp::type_plugins);
    }
}
