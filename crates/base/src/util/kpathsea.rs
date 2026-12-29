//! What kpathsea calls the kinds of files it looks up.

#[derive(Clone, Copy, Debug)]
pub enum Format {
    Bib,
    Bst,
    Header,
    DevTex,
    Ist,
    Web2c,
}

/// kpathsea's name of the format, also for `kpse.find_file`.
pub const HEADER: &str = "PostScript header";

impl Format {
    pub const fn folder(self) -> &'static str {
        match self {
            Format::Bib => "bibtex/bib",
            Format::Bst => "bibtex/bst",
            Format::Header => "dvips",
            Format::DevTex => "tex/latex-dev",
            Format::Ist => "makeindex",
            Format::Web2c => "web2c",
        }
    }

    pub fn asked(self) -> Option<&'static str> {
        match self {
            Format::Bib => Some("bib"),
            Format::Bst => Some("bst"),
            Format::Header => Some(HEADER),
            Format::DevTex => None,
            Format::Ist => Some("ist"),
            Format::Web2c => Some("web2c files"),
        }
    }
}
