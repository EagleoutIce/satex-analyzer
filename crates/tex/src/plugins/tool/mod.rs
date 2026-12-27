/// An auxiliary tool recognized by satex: biber, bibtex, makeindex and the
/// rest that a build runs beside the engine. Collected into
/// [`crate::plugins::Plugins::tools`].
#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub enum Tool {
    Biber,
    Bibtex,
    Makeindex,
    Bib2gls,
    Xindy,
    Makeglossaries,
    Dvips,
    Ps2pdf,
}

impl Tool {
    /// Every tool with its name and the file extensions it consumes and produces.
    const TABLE: [(Tool, &'static str, &'static [&'static str], &'static [&'static str]); 8] = [
        (Tool::Biber, "biber", &["bcf"], &["bbl"]),
        (Tool::Bibtex, "bibtex", &["aux"], &["bbl"]),
        (Tool::Makeindex, "makeindex", &["idx", "nlo"], &["ind", "nls"]),
        (Tool::Bib2gls, "bib2gls", &["aux"], &["glstex"]),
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

    /// The files latexmk has no rule of its own for, as (tool, from, to): the glossaries' and bib2gls's (their
    /// manuals) and nomencl's list, which makeindex makes.
    pub fn unknown_to_latexmk() -> [(Tool, &'static str, &'static str); 3] {
        let pair = |tool: Tool, at: usize| (tool, tool.consumes()[at], tool.produces()[at]);
        [pair(Tool::Makeglossaries, 0), pair(Tool::Bib2gls, 0), pair(Tool::Makeindex, 1)]
    }

    /// What a `latexmkrc` calls the command of a custom dependency that runs the tool.
    pub fn rule(&self) -> &'static str {
        match self {
            Tool::Bib2gls => "run_bib2gls",
            tool => tool.as_str(),
        }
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

    /// The tools a run shows the build needs: it writes a file the tool reads and asks for one the tool
    /// makes, both given by extension. Of two that make the same file the one already in `known` or first
    /// in the table stands.
    pub fn of_files(written: &[&str], asked: &[&str], known: &mut Vec<Tool>) {
        for tool in Tool::all() {
            let made = |e: &&str| asked.contains(e) && !known.iter().any(|k| k.produces().contains(e));
            if tool.consumes().iter().any(|e| written.contains(e)) && tool.produces().iter().any(made) {
                known.push(tool);
            }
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
            // `record` hands the sorting to bib2gls (glossaries-extra manual).
            "glossaries-extra" if options.iter().any(|o| o.split('=').next().is_some_and(|k| k.trim() == "record")) => {
                Some(Tool::Bib2gls)
            }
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

    /// No package is named here: what the run wrote and asked for says it.
    #[test]
    fn files_written_and_asked_for_name_their_tool() {
        let of = |written: &[&str], asked: &[&str]| {
            let mut tools = Vec::new();
            Tool::of_files(written, asked, &mut tools);
            tools
        };
        assert_eq!(of(&["aux", "nlo"], &["nls"]), [Tool::Makeindex]);
        assert_eq!(of(&["aux"], &["glstex"]), [Tool::Bib2gls]);
        assert_eq!(of(&["aux", "bcf"], &["bbl"]), [Tool::Biber]);
        assert_eq!(of(&["aux"], &["toc"]), []);
    }
}
