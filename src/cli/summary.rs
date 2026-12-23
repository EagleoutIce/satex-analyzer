use std::io::Write;

use super::{Context, Format, Output};
use crate::cli::render;
use crate::queries::query;

pub fn run(context: &Context, all: bool, depth: Option<usize>, out: &mut impl Write) -> Result<Output, String> {
    let mut detail = if all { render::Detail::full() } else { render::Detail::brief() };
    if let Some(depth) = depth {
        detail.depth = depth;
    }
    let text = match context.format {
        Format::Json => super::json_text(&query::summary_json(context.analysis))?,
        _ => render::summary(context.analysis, &query::summary(context.analysis), detail, context.links),
    };
    let _ = write!(out, "{text}");
    Ok(Output::Done)
}
