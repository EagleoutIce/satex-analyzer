use serde::{Deserialize, Serialize};

named_enum! {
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
    pub fn pdfoutput(self) -> i64 {
        match self {
            Output::Pdf => 1,
            _ => 0,
        }
    }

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

    #[test]
    fn a_pdf_made_from_dvi_is_a_dvi_run() {
        let modes = ["0", "1", "2", "3", "4", "5"].map(|m| Output::from_pdf_mode(m).unwrap());
        use Output::{Dvi, Pdf, PostScript};
        assert_eq!(modes, [Dvi, Pdf, PostScript, Dvi, Pdf, Pdf]);
    }
}
