//! What kpathsea calls the kinds of files it looks up.

/// kpathsea's file formats (manual, "Supported file formats") that are looked up outside the `tex` index.
#[derive(Clone, Copy, Debug)]
pub enum Format {
    Bib,
    Bst,
    /// `TEXINPUTS` of a development format (`pdflatex-dev`): what only it searches.
    DevTex,
    /// The engines' own files, `fmtutil.cnf` among them.
    Web2c,
}

impl Format {
    /// The folder of a tree that the format's default search path lists.
    pub const fn folder(self) -> &'static str {
        match self {
            Format::Bib => "bibtex/bib",
            Format::Bst => "bibtex/bst",
            Format::DevTex => "tex/latex-dev",
            Format::Web2c => "web2c",
        }
    }

    /// The name `kpsewhich --format` knows it by. A development format's search includes the release's files,
    /// so its own are only the folder's.
    pub fn asked(self) -> Option<&'static str> {
        match self {
            Format::Bib => Some("bib"),
            Format::Bst => Some("bst"),
            Format::DevTex => None,
            Format::Web2c => Some("web2c files"),
        }
    }
}
