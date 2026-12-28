use super::TypePlugin;
use crate::analysis::roles::Ty;

pub(super) struct Pretty;

impl TypePlugin for Pretty {
    meta!(
        pretty,
        "hover",
        &[Ty::Cs],
        &["hover"],
        "a definition's replacement text, one statement per line, groups and conditionals indented"
    );
}
