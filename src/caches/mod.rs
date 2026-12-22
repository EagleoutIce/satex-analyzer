pub mod distribution;
pub mod document;
pub mod exports;
pub mod format;

/// The environment variables the installation's trees and programs are found by, sorted: what every
/// cached answer that depends on them is keyed on. `SATEX_CACHE` only says where answers are kept.
pub(crate) fn ambient() -> Vec<(String, String)> {
    let finds = |k: &str| k.starts_with("TEX") || (k.starts_with("SATEX") && k != "SATEX_CACHE") || k.contains("KPSE");
    let mut vars: Vec<(String, String)> = std::env::vars_os()
        .map(|(k, v)| (k.to_string_lossy().into_owned(), v.to_string_lossy().into_owned()))
        .filter(|(k, _)| finds(k) || matches!(k.as_str(), "PATH" | "HOME" | "USERPROFILE"))
        .collect();
    vars.sort();
    vars
}
