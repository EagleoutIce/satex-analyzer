//! A definition's hover text, one statement per line (`type_plugins.pretty`). The hover card is
//! built with the macro's other facts in [`crate::lsp::handlers`], which reads this plugin's
//! settings; the plugin gives them a switch, a place in the lists and a name.

use super::TypePlugin;
use crate::analysis::roles::Ty;
use crate::project::config::TypePlugins;

pub(super) struct Pretty;

impl TypePlugin for Pretty {
    fn name(&self) -> &'static str {
        "pretty"
    }
    fn category(&self) -> &'static str {
        "hover"
    }
    fn about(&self) -> &'static str {
        "a definition's replacement text, one statement per line, groups and conditionals indented"
    }
    fn types(&self) -> &'static [Ty] {
        &[Ty::Cs]
    }
    fn features(&self) -> &'static [&'static str] {
        &["hover"]
    }
    fn enabled(&self, cfg: &TypePlugins) -> bool {
        cfg.pretty.enabled
    }
}
