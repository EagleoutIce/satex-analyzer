//! What kpathsea calls the kinds of files it looks up.

#[derive(Clone, Copy, Debug)]
pub enum Format {
    Bib,
    Bst,
    DevTex,
    Web2c,
}

impl Format {
    pub const fn folder(self) -> &'static str {
        match self {
            Format::Bib => "bibtex/bib",
            Format::Bst => "bibtex/bst",
            Format::DevTex => "tex/latex-dev",
            Format::Web2c => "web2c",
        }
    }

    pub fn asked(self) -> Option<&'static str> {
        match self {
            Format::Bib => Some("bib"),
            Format::Bst => Some("bst"),
            Format::DevTex => None,
            Format::Web2c => Some("web2c files"),
        }
    }
}
