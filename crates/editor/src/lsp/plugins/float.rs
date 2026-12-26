//! Floats: the environments whose code reaches `\\@float`. Their placement `[htbp!]` has a hover
//! card of toggles, completion of the letters and a dialog, in [`crate::lsp::dialogs`].

use super::TypePlugin;
use crate::analysis::machine::Analysis;
use crate::text::Text;
use lsp_types::CodeLens;

pub(super) struct Float;

impl TypePlugin for Float {
    meta!(
        float,
        "widget",
        &[],
        &["lens", "hover", "complete", "dialog"],
        "a float's placement: what each letter lets LaTeX do, completion and a dialog of toggles"
    );
    // the run's environments trigger it, not a type of the text (`dialogs::targets`)
    fn lenses(&self, analysis: &Analysis, doc: &Text, path: &str) -> Vec<CodeLens> {
        crate::lsp::dialogs::lenses(analysis, doc, path, crate::lsp::dialogs::Kind::Float)
    }
}
