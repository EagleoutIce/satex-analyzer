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
    fn lenses(&self, analysis: &Analysis, doc: &Text, path: &str) -> Vec<CodeLens> {
        crate::lsp::dialogs::lenses(analysis, doc, path, crate::lsp::dialogs::Kind::Float)
    }
}
