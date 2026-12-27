//! What TeX works with, below the interpreter: tokens, meanings, values and the environment, fonts, the record of a
//! run, the configuration with its plugins, and the files installed. `satex-core` runs on it.

#![cfg_attr(not(test), deny(clippy::disallowed_methods))]

#[macro_use]
extern crate satex_base;
use satex_base::{fixed, invariant, push_shared, util};

pub mod analysis;
pub mod caches;
pub mod code;
pub mod engine;
pub mod knowledge;
pub mod plugins;
pub mod project;
pub mod text;
pub mod tlver;

/// The digest of this crate's source, in the name of a cache that only this crate makes.
pub const GUARD: &str = env!("SATEX_TEX_GUARD");
