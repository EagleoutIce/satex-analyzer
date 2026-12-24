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

/// The value kept at `file`, if it is there and decodes.
pub(crate) fn kept<T: serde::de::DeserializeOwned>(file: &std::path::Path) -> Option<T> {
    postcard::from_bytes(&std::fs::read(file).ok()?).ok()
}

/// Keeps `value` at `file` ([`crate::util::write_atomic`]: other processes read it meanwhile), and says
/// whether it is there. A cache that cannot be written only means the work is done again.
pub(crate) fn keep<T: serde::Serialize + ?Sized>(file: &std::path::Path, value: &T) -> bool {
    let folder = file.parent().is_none_or(|dir| crate::util::private_dir(dir).is_ok());
    folder && postcard::to_allocvec(value).is_ok_and(|bytes| crate::util::write_atomic(file, &bytes).is_ok())
}
