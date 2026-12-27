// a table of cases names its columns in its first line, not in a type
#![allow(clippy::type_complexity)]
// Count allocations as the binary does, so `limits.memory` stops a runaway
// analysis in a test instead of the machine running out.
#[global_allocator]
static ALLOCATOR: satex::analysis::budget::Counted = satex::analysis::budget::Counted;

// One integration test binary: the modules below were standalone files before
// the merge, so libtest schedules every test across all cores, and cargo links one binary, not 49.

/// Parts a long list of documents splits into: `parts!` makes one test per part.
pub const PARTS: usize = 8;

// `parts!` writes its tests out by hand.
const _: () = assert!(PARTS == 8);

/// `$name::part_0` … `part_7`: one test per part `k` of [`PARTS`], each calling `$run(k)`.
/// Run one after another, a test of many documents took minutes alone at the
/// end of the suite, so its parts run side by side. Filters by the old name
/// still match every part.
macro_rules! parts {
    ($(#[$meta:meta])* $name:ident => $run:ident) => {
        $(#[$meta])*
        mod $name {
            #[test] fn part_0() { super::$run(0) }
            #[test] fn part_1() { super::$run(1) }
            #[test] fn part_2() { super::$run(2) }
            #[test] fn part_3() { super::$run(3) }
            #[test] fn part_4() { super::$run(4) }
            #[test] fn part_5() { super::$run(5) }
            #[test] fn part_6() { super::$run(6) }
            #[test] fn part_7() { super::$run(7) }
        }
    };
}

/// Part `k` of `items`: every [`PARTS`]-th from the `k`-th, so the parts hold each item once.
pub fn part<T>(items: impl IntoIterator<Item = T>, k: usize) -> impl Iterator<Item = T> {
    items.into_iter().skip(k).step_by(PARTS)
}

mod archive;
mod asks;
mod assertions;
mod bbl;
mod bibdb;
mod bibdb_outside;
mod bounds;
mod budgets;
mod build_lints;
mod cache_agreement;
mod cache_background;
mod cache_ci;
mod cache_cli;
mod cache_concurrency;
mod cache_faults;
mod cache_semantics;
mod chktex;
mod cjk;
mod classes;
mod cli_checks;
mod cli_rules;
mod clones;
mod coldwarm;
mod colors;
mod compile;
#[cfg(unix)]
mod completions;
mod compliance_matrix;
mod context;
mod controls;
mod corpus;
mod cost;
mod counterexamples;
mod crash;
mod depp;
mod determinism;
mod differential;
mod digits;
mod distribution_guard;
mod docs;
mod document_cache;
mod documents;
mod dropped_runs;
mod early;
mod edges;
mod encoding;
mod endinput;
mod engine;
mod engine_trace;
mod engine_truth;
mod explain;
mod fast_oracle;
mod feature_model;
mod files;
mod fix;
mod fonts;
mod footprint;
mod format_flags;
mod formats_amstex;
mod formats_latex;
mod formats_macros;
mod formats_plain;
mod formats_unicode;
mod fragment;
mod fundamentals;
mod gui;
mod incremental;
#[cfg(unix)]
mod infra;
mod install;
mod join;
mod keys_corpus;
mod l3build;
mod latex;
mod layering;
mod layout;
mod lean;
mod libraries;
mod limits;
mod links;
mod lint_contexts;
mod lint_watch;
mod lists;
mod literate;
mod lsp;
mod lua;
mod luatex_primitives;
mod malformed;
mod manuals;
mod math;
mod monotonicity;
mod mutation;
mod no_hang;
mod no_installation;
mod observed;
mod offers;
mod oracle;
mod outline;
#[cfg(unix)]
mod outside;
mod package_cache;
mod package_clones;
mod packages;
mod part_of;
mod paths;
mod plain_jobs;
mod positions;
mod primitives;
mod probe_reuse;
mod produces;
mod profiles;
mod progressive;
mod query_reading;
mod quick_fixes;
mod reference_learned_names;
mod rename;
mod reports;
mod roots;
mod rule_cases;
mod safe_fixes;
mod sandbox;
mod semantics;
mod semantics_coverage;
mod slice;
mod slice_build;
mod spacing_cycle;
mod stubs;
mod style_prompt;
mod successors;
mod support;
mod tables;
mod tagging;
mod templates;
mod termination;
mod tex_compliance;
mod tex_end;
mod tex_semantics;
mod texlive_compat;
mod tlver;
mod trace_range;
mod trials;
mod trust;
mod typed_mistakes;
mod typeset_glyphs;
mod umath;
mod unit_cases;
mod units;
mod untrusted;
mod updates;
mod user_settings;
mod uses;
mod warm;
mod write_set;
mod xref;
