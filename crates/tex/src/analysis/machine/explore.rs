//! Undecided choices (SEMANTICS.md § 14).
//!
//! A choice the run cannot decide goes through [`Machine::branch`]. A main-loop command reruns from its start for each
//! combination of arms, so a choice inside a scan is as exact as one in the main loop. Paths wait on a worklist and
//! join where they reach the same place. None is dropped. A branching command is a loop head: its joined state grows to
//! a fixpoint and is widened after `widen_after` passes.

/// The prefix of the names [`Machine::one_of`] makes.
pub const ONE_OF: &str = "one of:";
