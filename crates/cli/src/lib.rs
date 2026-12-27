//! The commands of `satex`: their arguments, output and terminal, all over an analysis. The program parses and starts them.

#![cfg_attr(not(test), deny(clippy::disallowed_methods))]

#[macro_use]
extern crate satex_base;
// `crate::analysis` and the like name the core. Not `pub`: who needs the core depends on it.
use satex_core::{Config, analysis, analyze, caches, engine, fixed, plugins, project, text, tlver, util};
#[cfg(feature = "lsp")]
use satex_editor::lsp;
use satex_reports::{linter, queries};

pub mod cli;
