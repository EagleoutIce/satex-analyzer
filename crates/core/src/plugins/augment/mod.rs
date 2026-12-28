//! What satex knows about one package, outside the lint rules: each module of `plugins.augment` may veto or rewrite a
//! rule's finding.

mod siunitx;

use crate::analysis::machine::Analysis;

pub enum Subject<'a> {
    Precision { kind: &'a str, column: usize, low: usize, high: usize },
    Alignment { kind: &'a str, column: usize, header: &'a str, decimals: bool },
    QuantityRange,
}

pub struct Draft<'a> {
    pub subject: Subject<'a>,
    pub message: String,
    pub fix: Option<String>,
    pub keep: bool,
}

pub struct Module {
    pub package: &'static str,
    pub review: fn(&Analysis, &mut Draft),
}

pub const MODULES: &[Module] = &[siunitx::MODULE];

pub fn review(analysis: &Analysis, draft: &mut Draft) -> bool {
    let on = &analysis.settings.plugins.augment;
    for module in MODULES.iter().filter(|m| on.iter().any(|p| p == m.package)) {
        (module.review)(analysis, draft);
    }
    draft.keep
}

#[test]
fn every_module_is_on_by_default() {
    assert_eq!(MODULES.iter().map(|m| m.package).collect::<Vec<_>>(), super::AUGMENTED);
}
