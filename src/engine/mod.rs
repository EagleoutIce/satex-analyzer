pub mod builtins;
pub mod commands;
pub(crate) mod direction;
pub mod env;
pub mod exec;
pub mod hyph;
pub mod linebreak;
pub mod loader;
pub mod mode;
pub mod native;
pub mod otf;
pub mod pdfbox;
pub mod scan;
pub mod source;
pub mod tex;
pub mod tfm;
pub(crate) mod ucommands;
pub(crate) mod umath;
pub mod value;

named_enum! {
    /// The format a run starts from. satex interprets the LaTeX2e kernel `latex.ltx`.
    /// ConTeXt is only recognized: its kernel targets ConTeXt's Lua layer, so ConTeXt support is EXPERIMENTAL.
    #[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Deserialize, serde::Serialize)]
    #[serde(rename_all = "lowercase")]
    pub enum Kernel {
        #[serde(rename = "latex2e")]
        Latex => "latex2e",
        /// `plain.tex`: Knuth's macros, interpreted like the LaTeX kernel since they are ordinary TeX (The TeXbook, appendix B).
        Plain => "plain",
        /// `amstex.ini`: plain TeX with AMS-TeX loaded (`\input plain \input amstex \dump`), the format `amstex` runs.
        Amstex => "amstex",
        Context => "context",
        /// No kernel at all: the engine's primitives and nothing else.
        None => "none",
    }
}
