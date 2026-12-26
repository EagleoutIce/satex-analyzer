//! Building the database: one shard per release (its files, digests and identification lines), blobs of the
//! names each file defines (keyed by the file's bytes and the kernel it ran under), and `build`, which joins
//! them into the interval-encoded [`Store`].

/// The engines' rows: `bin/pdftex` provides the primitives that release's `pdftex` has.
pub const ENGINES: &str = "bin/";
