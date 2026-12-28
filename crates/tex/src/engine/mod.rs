pub mod builtins;
pub mod commands;
pub mod engines;
pub mod env;
pub mod exec;
pub mod hyph;
pub mod kanji;
pub mod linebreak;
pub mod loader;
pub mod mode;
pub mod native;
pub mod otf;
pub mod scan;
pub mod source;
pub mod tex;
pub mod tfm;
pub mod umath;
pub mod value;

named_enum! {
    #[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Deserialize, serde::Serialize)]
    #[serde(rename_all = "lowercase")]
    pub enum Kernel {
        #[serde(rename = "latex2e")]
        Latex => "latex2e",
        Plain => "plain",
        Amstex => "amstex",
        Context => "context",
        None => "none",
    }
}
