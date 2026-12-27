use serde::{Deserialize, Serialize};

named_enum! {
    /// The document output format: PDF, DVI, PostScript or HTML.
    #[derive(Clone, Copy, PartialEq, Eq, Debug, Deserialize, Serialize)]
    #[serde(rename_all = "lowercase")]
    pub enum Output {
        Pdf => "pdf",
        Dvi => "dvi",
        PostScript => "ps",
        Html => "html",
    }
}

impl Output {
    /// The `\pdfoutput` register value for this output format.
    /// Positive means PDF, zero means DVI (pdfTeX manual, "\pdfoutput").
    /// XeTeX has no such parameter and always writes XDV, which xdvipdfmx converts to PDF.
    pub fn pdfoutput(self) -> i64 {
        match self {
            Output::Pdf => 1,
            _ => 0,
        }
    }

    /// Parse latexmk's `$pdf_mode` setting (latexmk manual, "$pdf_mode").
    /// 0 produces DVI, 1 pdfLaTeX, 2 PostScript via ps2pdf, 3 DVI via dvipdf, 4 LuaLaTeX, 5 XeLaTeX.
    /// What the engine writes: with 3, `latex` runs with `\pdfoutput` 0.
    pub fn from_pdf_mode(mode: &str) -> Option<Output> {
        Some(match mode {
            "0" | "3" => Output::Dvi,
            "2" => Output::PostScript,
            "1" | "4" | "5" => Output::Pdf,
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::Output;

    /// A build that turns a DVI file into the PDF runs TeX in DVI mode, where `\ifpdf` is false. Pins that
    /// `$pdf_mode = 3` was read as a run that writes PDF.
    #[test]
    fn a_pdf_made_from_dvi_is_a_dvi_run() {
        let modes = ["0", "1", "2", "3", "4", "5"].map(|m| Output::from_pdf_mode(m).unwrap());
        use Output::{Dvi, Pdf, PostScript};
        assert_eq!(modes, [Dvi, Pdf, PostScript, Dvi, Pdf, Pdf]);
    }
}
