use std::io::Write;

use super::{Context, Format, Output};
use crate::queries::graph_view::{self, Asked};

/// The dependency graph as one document, DOT or JSON.
pub fn run(context: &Context, asked: &Asked, out: &mut impl Write) -> Result<Output, String> {
    let analysis = context.analysis;
    let files = analysis.file_names();
    let json = context.format == Format::Json;
    let view = graph_view::view(analysis, context.source, asked, json)?;
    let left = view.as_ref().and_then(|view| graph_view::left_out(analysis, view));
    let text = if json {
        let mut graph = analysis.graph.to_json(&analysis.interner, &files, view.as_ref());
        if let Some(left) = left {
            graph["omitted"] = left.into();
        }
        super::json_text(&graph)?
    } else {
        let mut dot = analysis.graph.to_dot(&analysis.interner, &files, view.as_ref());
        // a DOT comment, within the graph: nothing follows its `}`
        if let Some(left) = left
            && let Some(end) = dot.rfind('}')
        {
            dot.insert_str(end, &format!("  // {left}\n"));
        }
        dot + "\n"
    };
    let _ = write!(out, "{text}");
    Ok(Output::Done)
}
