//! Output formats. Each renders the records a command produced. Adding one is a
//! variant and a `render` arm.

use clap::ValueEnum;

use crate::cli::render::{self, Links};
use crate::queries::query::Record;

named_enum! {
    /// How `satex` prints a [`Record`]: an aligned table, JSON, CSV, Markdown,
    /// DOT, GitHub Actions annotations, or SARIF. [`Format::render`] does the
    /// printing.
    #[derive(Clone, Copy, PartialEq, Eq, Debug, ValueEnum)]
    #[value(rename_all = "lowercase")]
    pub enum Format {
        /// Aligned table for a terminal, with color and links.
        Text => "text",
        /// A short text view. For `satex trace`: what each call of the main
        /// file expands to and each conditional's outcome, at most 8 lines.
        Compact => "compact",
        /// One JSON array of objects, one object per record.
        Json => "json",
        /// Comma-separated, one record per line.
        Csv => "csv",
        /// A Markdown table, for a report or a pull request.
        Markdown => "markdown",
        /// Graphviz, for `satex query dependency-graph` and `feature-model`.
        Dot => "dot",
        /// The Universal Variability Language, for `satex query feature-model`.
        Uvl => "uvl",
        /// GitHub Actions annotations.
        Github => "github",
        /// SARIF 2.1.0, for code scanning.
        Sarif => "sarif",
        /// Language Server Protocol diagnostics and quick-fix code actions.
        Lsp => "lsp",
        /// A LaTeX log, for editors that read only that (TeXstudio).
        Texlog => "texlog",
    }
}

impl Format {
    /// Whether this format carries the notes and trees that only read well in
    /// a terminal.
    pub fn is_text(self) -> bool {
        self == Format::Text
    }

    /// Whether the output of several runs, one after the other, is still one output of this format: lines that each stand alone.
    pub fn concatenates(self) -> bool {
        matches!(self, Format::Text | Format::Compact | Format::Github | Format::Texlog)
    }

    pub fn render(self, records: &[Record], links: Links, version: &str) -> String {
        self.render_owned(records.to_vec(), links, version, &[])
    }

    /// [`Format::render`] of records that are not needed after: a large table is not copied to show columns.
    /// `columns` are the ones a table shows ([`crate::queries::query::Query::columns`]), none the usual ones.
    pub fn render_owned(self, records: Vec<Record>, links: Links, version: &str, columns: &[&'static str]) -> String {
        // LSP counts UTF-16 units from the engine's columns, every other format code points.
        let mut records = if self == Format::Lsp { records } else { render::shown(records) };
        // these two have a place for a finding the document switched off, the others would show it as one that stands
        if !matches!(self, Format::Json | Format::Sarif) {
            records.retain(|r| !crate::queries::query::suppressed(r));
        }
        let records = records.as_slice();
        match self {
            Format::Text => render::table(records, links, columns),
            Format::Compact => render::compact(records, links),
            Format::Json => crate::queries::query::render_json(records),
            Format::Csv => render::csv(records, columns),
            Format::Markdown => render::markdown(records, columns),
            Format::Dot | Format::Uvl | Format::Github => render::github(records),
            Format::Sarif => render::sarif(records, version),
            Format::Lsp => crate::queries::published::lsp(records),
            Format::Texlog => render::texlog(records),
        }
    }
}
