//! Document caches: a run's whole [`Analysis`], one file per document and settings (a run of an
//! edited text replaces it). It is served again while the document's text,
//! the settings, the installation's trees and every file the run read or looked for are
//! unchanged. A served run executes nothing. A build cut by `limits.seconds` between runs is
//! kept with the files its next run reads, and the next process goes on from there.
//!
//! A finished build is kept with the files it left (`.aux`, `.toc`, `.bbl`): once the
//! document is edited (or `--stats` measures it), its next build starts from them, as latexmk
//! starts from files on disk. It ends when a run writes what it read, the same test as for a
//! build from nothing, mostly after one run.

use crate::project::overlay::Read;

/// Each read once.
pub fn distinct(reads: &mut Vec<Read>) {
    reads.sort_by(|a, b| (&a.path, a.asked, a.print).cmp(&(&b.path, b.asked, b.print)));
    reads.dedup();
}
