use std::io::Write;

use super::{Context, Format, Output};

pub fn run(context: &Context, out: &mut impl Write) -> Result<Output, String> {
    let analysis = context.analysis;
    let files = analysis.file_names();
    let text = match context.format {
        Format::Json => super::json_text(&analysis.graph.to_json(&analysis.interner, &files))?,
        _ => analysis.graph.to_dot(&analysis.interner, &files) + "\n",
    };
    let _ = write!(out, "{text}");
    Ok(Output::Done)
}
