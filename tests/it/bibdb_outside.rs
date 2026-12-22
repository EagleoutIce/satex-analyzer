//! A broken entry in a database outside the project stays in the document's own report.

use satex::analysis::machine::Machine;
use satex::project::config::{Config, Load};

/// Intuition: a finding now stands in the `.bib` file, and a file outside the project counts as a
/// library, whose findings a plain `satex lint` leaves out. But the document is what cites the entry:
/// BibTeX stops at the broken entry whoever owns the database ("I was expecting a `,' or a `}'",
/// 1 error message), and the citation stays undefined. Pinned: with the database one directory up
/// (`\bibliography{../shared/refs}`, a group's shared file) the `malformed-bibliography-entry` error
/// was dropped without a word; before the change it was reported at the `\cite`. The error must stay
/// visible in the document's own report, at the place that cites or loads the entry.
#[test]
fn a_broken_entry_in_a_database_outside_the_project_is_still_reported() {
    if !crate::support::installed() {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("satex-bibdb-outside"));
    let (project, shared) = (dir.join("project"), dir.join("shared"));
    std::fs::create_dir_all(&project).expect("the project");
    std::fs::create_dir_all(&shared).expect("the shared directory");
    let source = "\\documentclass{article}\n\\begin{document}\n\\cite{good,bad}\n\\bibliographystyle{plain}\n\
                  \\bibliography{../shared/refs}\n\\end{document}\n";
    // `bad` never closes its title
    let bib = "@book{good, title={One}, author={A}, year=2000, publisher={P}}\n\n\
               @book{bad, title={Two, author={B}, year=2001, publisher={P}}\n\n\
               @book{later, title={Three}, author={C}, year=2002, publisher={P}}\n";
    let path = project.join("doc.tex");
    std::fs::write(&path, source).expect("the document");
    std::fs::write(shared.join("refs.bib"), bib).expect("the database");
    let cfg = Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() };
    // the document's own report, as `satex lint` prints it without `--all`
    let found = satex::linter::lint_document(&Machine::analyze(source, Some(&path), &cfg));
    let broken: Vec<_> = found.iter().filter(|r| r["code"] == "malformed-bibliography-entry").collect();
    assert_eq!(broken.len(), 1, "the entry BibTeX stops at is reported: {found:#?}");
    assert!(broken[0]["message"].as_str().is_some_and(|m| m.contains("`bad`")), "{broken:#?}");
}
