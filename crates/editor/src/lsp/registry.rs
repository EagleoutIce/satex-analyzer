//! What clients take from the server instead of lists of their own: the commands satex's
//! links and lenses run (a client trusts exactly these) and each type plugin's identity, its
//! manager's label included. Sent in `initialize` (`capabilities.experimental.satex`), written by
//! `satex-doc` to [`FILE`] for the clients' tests.

use lsp_types::Command;
use serde_json::{Value as Json, json};

/// Where `satex-doc` writes [`registry`]: the VS Code extension's tests import it, the playground
/// and the extension read the server's at runtime.
pub const FILE: &str = "editors/vscode/src/registry.json";

/// A client command a card's link, a lens or an action runs.
#[derive(Clone, Copy)]
pub enum Cmd {
    /// A table, image or float dialog: `[{uri, position}]`.
    OpenDialog,
    /// A plugin's view, or its manager: `[uri, position, plugin]`.
    OpenView,
    /// Writes text over a range of the hovered file: `[uri, range, text, exact]`.
    ApplyEdit,
}

impl Cmd {
    pub const ALL: [Cmd; 3] = [Cmd::OpenDialog, Cmd::OpenView, Cmd::ApplyEdit];

    pub const fn id(self) -> &'static str {
        match self {
            Cmd::OpenDialog => "satex.openDialog",
            Cmd::OpenView => "satex.openView",
            Cmd::ApplyEdit => "satex.applyEdit",
        }
    }

    /// The command for a lens, an action or a completion item.
    pub fn command(self, title: &str, args: Vec<Json>) -> Command {
        Command { title: title.into(), command: self.id().into(), arguments: Some(args) }
    }

    /// A markdown link `[shown](command:…)` that runs it with `args`.
    pub fn link(self, shown: &str, args: Vec<Json>) -> String {
        format!("[{shown}]({})", self.target(args))
    }

    /// [`Self::link`] with a tooltip.
    pub fn link_tip(self, shown: &str, args: Vec<Json>, tip: &str) -> String {
        format!("[{shown}]({} \"{tip}\")", self.target(args))
    }

    fn target(self, args: Vec<Json>) -> String {
        format!("command:{}?{}", self.id(), crate::util::url::encode(&Json::Array(args).to_string()))
    }
}

/// The registry: `{commands, plugins}`, each plugin `{name, category, features, about, manages?}`.
pub fn registry() -> Json {
    json!({ "commands": Cmd::ALL.map(Cmd::id), "plugins": super::plugins::registry() })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Clients build their trusted commands and manager menus from `initialize`: the registry must
    /// be there, whole. An empty one would leave every card link dead and every menu empty.
    #[test]
    fn initialize_sends_the_registry() {
        let sent = super::super::server_capabilities().experimental.unwrap_or_default();
        assert_eq!(sent["satex"], registry());
        assert_eq!(sent["satex"]["commands"].as_array().map(Vec::len), Some(Cmd::ALL.len()));
        assert!(sent["satex"]["plugins"].as_array().is_some_and(|p| p.iter().any(|p| p["manages"].is_string())));
    }

    /// A link's arguments stay inside it: a space or `)` in them would end the markdown link early.
    #[test]
    fn a_link_keeps_its_arguments_inside() {
        let link = Cmd::ApplyEdit.link("1 cm", vec![json!("file:///a b.tex"), json!(") ]")]);
        let target = link.strip_prefix("[1 cm](command:satex.applyEdit?").and_then(|l| l.strip_suffix(')')).unwrap();
        assert!(!target.contains([' ', ')', '(']), "{target}");
    }
}
