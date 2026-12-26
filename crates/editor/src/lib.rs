//! SaTeX's language server.

// `crate::analysis` and the like name the layers below. Not `pub`: who needs one depends on it.
use satex_core::{analysis, caches, engine, fixed, knowledge, plugins, project, text, util};
use satex_reports::{linter, queries};

pub mod lsp;
