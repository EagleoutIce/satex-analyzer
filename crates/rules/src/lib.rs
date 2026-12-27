//! The lint rules of SaTeX. An edit here rebuilds this crate and the program only: the editor and the
//! commands know a rule by its code, texts and function, which [`linter::install`] gives them.

#![forbid(unsafe_code)]

// `crate::analysis` and the like name the core. Not `pub`: who needs the core depends on it.
use satex_core::{analysis, caches, engine, fixed, plugins, project, text, tlver, util};
use satex_reports::queries;

// A rule's findings are kept, so what it asks of the disk is noted (`clippy.toml`).
#[cfg_attr(not(test), deny(clippy::disallowed_methods))]
pub mod linter;
