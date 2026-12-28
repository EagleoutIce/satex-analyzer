use super::TypePlugin;
use crate::analysis::machine::Analysis;
use crate::text::Text;
use lsp_types::CodeLens;

pub(super) struct Table;

impl TypePlugin for Table {
    meta!(
        table,
        "widget",
        &[],
        &["lens", "actions", "dialog"],
        "a grid dialog for each tabular, booktabs and siunitx rewrites"
    );
    fn lenses(&self, analysis: &Analysis, doc: &Text, path: &str) -> Vec<CodeLens> {
        crate::lsp::dialogs::lenses(analysis, doc, path, crate::lsp::dialogs::Kind::Table)
    }
}
