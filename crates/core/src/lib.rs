//! The analysis core of [SaTeX](https://eagleoutice.github.io/satex-analyzer/): the TeX engine, the abstract
//! interpreter, its caches and what it knows of projects and installations.

#![cfg_attr(not(test), deny(clippy::disallowed_methods))]

#[macro_use]
extern crate satex_base;
use satex_base::push_shared;
pub use satex_base::{fixed, invariant};
pub use satex_tex::{code, text};

pub mod analysis;
pub mod caches;
pub mod engine;
pub mod knowledge;
pub mod plugins;
pub mod project;
pub mod tlver;
pub mod util;

pub use analysis::machine::{Analysis, Machine};
pub use project::config::Config;

use std::path::Path;

pub fn analyze(source: &str, path: Option<&Path>, cfg: &Config) -> Analysis {
    Machine::analyze(source, path, cfg)
}
