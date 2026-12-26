//! A definition's hover text, one statement per line (`type_plugins.pretty`). The hover card is
//! built with the macro's other facts in [`crate::lsp::handlers`], which reads this plugin's
//! settings; the plugin gives them a switch, a place in the lists and a name.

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
