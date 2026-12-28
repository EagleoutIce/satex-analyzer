//! What clients take from the server instead of lists of their own. A client trusts exactly these commands.

use lsp_types::Command;
use serde_json::{Value as Json, json};

pub const FILE: &str = "editors/vscode/src/registry.json";

#[derive(Clone, Copy)]
pub enum Cmd {
    OpenDialog,
    OpenView,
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

    pub fn command(self, title: &str, args: Vec<Json>) -> Command {
        Command { title: title.into(), command: self.id().into(), arguments: Some(args) }
    }

    pub fn link(self, shown: &str, args: Vec<Json>) -> String {
        format!("[{shown}]({})", self.target(args))
    }

    pub fn link_tip(self, shown: &str, args: Vec<Json>, tip: &str) -> String {
        format!("[{shown}]({} \"{tip}\")", self.target(args))
    }

    fn target(self, args: Vec<Json>) -> String {
        format!("command:{}?{}", self.id(), crate::util::url::encode(&Json::Array(args).to_string()))
    }
}

pub fn registry() -> Json {
    json!({ "commands": Cmd::ALL.map(Cmd::id), "plugins": super::plugins::registry() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initialize_sends_the_registry() {
        let sent = super::super::server_capabilities().experimental.unwrap_or_default();
        assert_eq!(sent["satex"], registry());
        assert_eq!(sent["satex"]["commands"].as_array().map(Vec::len), Some(Cmd::ALL.len()));
        assert!(sent["satex"]["plugins"].as_array().is_some_and(|p| p.iter().any(|p| p["manages"].is_string())));
    }

    #[test]
    fn a_link_keeps_its_arguments_inside() {
        let link = Cmd::ApplyEdit.link("1 cm", vec![json!("file:///a b.tex"), json!(") ]")]);
        let target = link.strip_prefix("[1 cm](command:satex.applyEdit?").and_then(|l| l.strip_suffix(')')).unwrap();
        assert!(!target.contains([' ', ')', '(']), "{target}");
    }
}
