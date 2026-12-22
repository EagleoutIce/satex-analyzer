//! Words the document ties to its references must not mismatch the sites they were learned from.

use satex::analysis::machine::Machine;
use satex::project::config::{Config, Load};

fn messages(name: &str, source: &str, code: &str) -> Vec<String> {
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join(format!("satex-audit-sr2-{name}")));
    let path = dir.join("doc.tex");
    std::fs::write(&path, source).expect("the source");
    let cfg = Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() };
    let found = satex::linter::lint(&Machine::analyze(source, Some(&path), &cfg));
    found.iter().filter(|r| r["code"] == code).filter_map(|r| r["message"].as_str().map(str::to_string)).collect()
}

/// Intuition: a word that stands twice before references of one kind, once tied, is learned as that
/// kind's name. Any word does: a verb (`as shown~\ref{a}`), `see`, `in`. Learned from the very sites it
/// is then checked at, the word can only ever "name" the kind its labels have, so
/// `reference-name-mismatch` has nothing to compare; it still takes the learned kind as what the word
/// says and reports the site. Pinned: "`shown` names a section, but `a` labels a section", a warning
/// that contradicts itself and offers to write `Section` over `shown`.
#[test]
fn a_verb_tied_to_two_references_is_no_name_of_their_kind() {
    if !crate::support::installed() {
        return;
    }
    let source = "\\documentclass{article}\n\\begin{document}\n\\section{A}\\label{a}\n\\section{B}\\label{b}\n\
                  As shown~\\ref{a} and as shown~\\ref{b}, the result holds.\n\\end{document}\n";
    let mismatch = messages("verb", source, "reference-name-mismatch");
    assert_eq!(mismatch, Vec::<String>::new(), "a word learned from its own sites cannot mismatch them");
}
