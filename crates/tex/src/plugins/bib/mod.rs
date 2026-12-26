//! The bibliography databases a document names: where `\bibliography{refs}`
//! finds `refs.bib`, and the keys its entries declare.

named_enum! {
    /// The tool that makes a biblatex document's `.bbl` when neither its
    /// `backend=` option nor `% !BIB program` names one.
    #[derive(Clone, Copy, PartialEq, Eq, Debug, Default, serde::Deserialize, serde::Serialize)]
    #[serde(rename_all = "lowercase")]
    pub enum Backend {
        #[default]
        Biber => "biber",
        Bibtex => "bibtex",
    }
}

/// `bib:` in `satex.yaml`.
#[derive(Clone, Debug, serde::Deserialize, serde::Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct BibConfig {
    pub backend: Backend,
    /// Whether a build run makes the `.bbl` itself when it first looks for it, from what it
    /// cited so far ([`crate::analysis::machine::Machine`]'s `early_tool_file`). Off, the
    /// bibliography tool runs between two runs only, as in a LaTeX build.
    pub early: bool,
    /// The `\bibliographystyle` quick fixes write where no class or package chooses one.
    pub style: String,
    /// Words that make an imported name an organisation's, kept whole.
    pub corporate: Vec<String>,
}

impl Default for BibConfig {
    fn default() -> BibConfig {
        let corporate = ["Collaboration", "Consortium", "Group", "Team"].map(String::from).to_vec();
        BibConfig { backend: Backend::default(), early: true, style: "plain".into(), corporate }
    }
}
