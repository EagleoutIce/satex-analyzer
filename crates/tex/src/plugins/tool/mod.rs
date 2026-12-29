pub mod makeindex;

#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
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

    pub fn consumes(&self) -> &'static [&'static str] {
        self.row().2
    }

    pub fn produces(&self) -> &'static [&'static str] {
        self.row().3
    }

    pub fn unknown_to_latexmk() -> [(Tool, &'static str, &'static str); 3] {
        let pair = |tool: Tool, at: usize| (tool, tool.consumes()[at], tool.produces()[at]);
        [pair(Tool::Makeglossaries, 0), pair(Tool::Bib2gls, 0), pair(Tool::Makeindex, 1)]
    }

    pub fn rule(&self) -> &'static str {
        match self {
            Tool::Bib2gls => "run_bib2gls",
            tool => tool.as_str(),
        }
    }

    pub fn all() -> impl Iterator<Item = Tool> {
        Self::TABLE.iter().map(|row| row.0)
    }

    pub fn bib(name: &str) -> Option<Tool> {
        match name.trim() {
            "biber" => Some(Tool::Biber),
            "bibtex" | "bibtex8" | "bibtexu" => Some(Tool::Bibtex),
            _ => None,
        }
    }

    pub fn of_files(written: &[&str], asked: &[&str], known: &mut Vec<Tool>) {
        for tool in Tool::all() {
            let made = |e: &&str| asked.contains(e) && !known.iter().any(|k| k.produces().contains(e));
            if tool.consumes().iter().any(|e| written.contains(e)) && tool.produces().iter().any(made) {
                known.push(tool);
            }
        }
    }

    pub fn assumed() -> std::collections::BTreeMap<String, Tool> {
        let of = |tool: Tool, packages: &[&str]| packages.iter().map(|p| (p.to_string(), tool)).collect::<Vec<_>>();
        let rows = [
            of(Tool::Bibtex, &["natbib", "cite", "bibunits"]),
            of(Tool::Makeindex, &["makeidx", "index", "imakeidx"]),
            of(Tool::Makeglossaries, &["glossaries", "glossaries-extra"]),
        ];
        rows.into_iter().flatten().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::Tool;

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
