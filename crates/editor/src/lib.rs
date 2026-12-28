#![cfg_attr(not(test), deny(clippy::disallowed_methods))]

use satex_core::{analysis, caches, engine, fixed, knowledge, plugins, project, text, util};
use satex_reports::{linter, queries};

pub mod lsp;
