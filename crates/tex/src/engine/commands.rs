//! Engine primitives beyond the interpreter's core: glue and token-list parameters,
//! `last_item` quantities, font tables, and typesetting, output and diagnostic commands.
//! Each reads exactly the operands the engine reads (tex.web parts 30 and 49, etex_man
//! § 3, the pdfTeX manual) and answers with the engine's value where typesetting does not decide it.

/// tex.web § 1253 and § 1264: interaction levels, `\batchmode` = 0 up to
/// `\errorstopmode` = 3.
pub const ERROR_STOP_MODE: i64 = 3;
