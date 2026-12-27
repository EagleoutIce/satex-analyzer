//! What SaTeX reports of an analysis: lint rules and queries.

#![forbid(unsafe_code)]

// `crate::analysis` and the like name the core. Not `pub`: who needs the core depends on it.
use satex_core::{analysis, analyze, caches, engine, fixed, invariant, knowledge, plugins, project, text, tlver, util};

// A rule's findings are kept, so what it asks of the disk is noted (`clippy.toml`).
#[cfg_attr(not(test), deny(clippy::disallowed_methods))]
pub mod linter;
pub mod queries;
