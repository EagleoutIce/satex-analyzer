use super::TypePlugin;
use crate::analysis::machine::Analysis;
use crate::analysis::roles::{FileKind, Ty};
use crate::text::Text;
use lsp_types::CodeLens;

pub(super) struct Image;

impl TypePlugin for Image {
    meta!(
        image,
        "widget",
        &[Ty::File(FileKind::Graphic)],
        &["lens", "actions", "dialog"],
        "a crop, rotate and size dialog for each figure, written as graphicx options"
    );
    fn lenses(&self, analysis: &Analysis, doc: &Text, path: &str) -> Vec<CodeLens> {
        crate::lsp::dialogs::lenses(analysis, doc, path, crate::lsp::dialogs::Kind::Image)
    }
}
