/// An auxiliary tool recognized by satex: biber, bibtex, makeindex and the
/// rest that a build runs beside the engine. Collected into
/// [`crate::plugins::Plugins::tools`].
#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub enum Tool {
    Biber,
    Bibtex,
    Makeindex,
    Xindy,
    Makeglossaries,
    Dvips,
    Ps2pdf,
}

impl Tool {
    /// Every tool with its name and the file extensions it consumes and produces.
    const TABLE: [(Tool, &'static str, &'static [&'static str], &'static [&'static str]); 7] = [
        (Tool::Biber, "biber", &["bcf"], &["bbl"]),
        (Tool::Bibtex, "bibtex", &["aux"], &["bbl"]),
        (Tool::Makeindex, "makeindex", &["idx"], &["ind"]),
        (Tool::Xindy, "xindy", &["idx"], &["ind"]),
        (Tool::Makeglossaries, "makeglossaries", &["glo"], &["gls"]),
        (Tool::Dvips, "dvips", &["dvi"], &["ps"]),
        (Tool::Ps2pdf, "ps2pdf", &["ps"], &["pdf"]),
    ];

    fn row(&self) -> &'static (Tool, &'static str, &'static [&'static str], &'static [&'static str]) {
        Self::TABLE.iter().find(|row| row.0 == *self).expect("every tool has a row")
    }

    pub fn as_str(&self) -> &'static str {
        self.row().1
    }

    /// File extensions this tool consumes.
    pub fn consumes(&self) -> &'static [&'static str] {
        self.row().2
    }

    /// File extensions this tool produces.
    pub fn produces(&self) -> &'static [&'static str] {
        self.row().3
    }

    /// All recognized auxiliary tools.
    pub fn all() -> impl Iterator<Item = Tool> {
        Self::TABLE.iter().map(|row| row.0)
    }

    /// The tool a bibliography program's name stands for.
    pub fn bib(name: &str) -> Option<Tool> {
        match name.trim() {
            "biber" => Some(Tool::Biber),
            "bibtex" | "bibtex8" | "bibtexu" => Some(Tool::Bibtex),
            _ => None,
        }
    }

    /// The tool a package pulls into the build: biblatex runs `backend`
    /// unless its `backend=` option says otherwise, `makeidx` runs makeindex,
    /// and `glossaries` runs makeglossaries (each package's manual).
    pub fn implied_by(package: &str, options: &[String], backend: Tool) -> Option<Tool> {
        match package {
            "biblatex" => Some(
                options
                    .iter()
                    .find_map(|o| o.split_once('=').filter(|(k, _)| k.trim() == "backend"))
                    .and_then(|(_, v)| Tool::bib(v))
                    .unwrap_or(backend),
            ),
            "natbib" | "cite" | "bibunits" => Some(Tool::Bibtex),
            "makeidx" | "index" | "imakeidx" => Some(Tool::Makeindex),
            "glossaries" | "glossaries-extra" => Some(Tool::Makeglossaries),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Tool;

    #[test]
    fn biblatex_runs_its_backend_option_else_the_configured_one() {
        assert_eq!(Tool::implied_by("biblatex", &[], Tool::Bibtex), Some(Tool::Bibtex));
        assert_eq!(Tool::implied_by("biblatex", &["backend=biber".into()], Tool::Bibtex), Some(Tool::Biber));
        assert_eq!(Tool::implied_by("natbib", &[], Tool::Biber), Some(Tool::Bibtex));
    }
}
