//! `satex cache export` and `import`: the valid caches of a directory in one file, so a machine
//! without the time or the TeX installation to build them can use them.

use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::caches::format::{HASHES_FILE, cache_holds, cache_key, is_current_cache};

const MAGIC: &str = "satex-cache-archive";

/// The file a bundle directory keeps its caches in.
pub const BUNDLE_ARCHIVE: &str = "satex-cache.bin";

#[derive(Serialize, Deserialize)]
struct Archive {
    magic: String,
    key: String,
    entries: Vec<(String, Vec<u8>)>,
}

/// A directory names its [`BUNDLE_ARCHIVE`].
fn archive_path(path: &Path) -> PathBuf {
    if path.is_dir() { path.join(BUNDLE_ARCHIVE) } else { path.to_path_buf() }
}

/// Whether a cache directory file belongs in an archive.
fn exportable(name: &str) -> bool {
    name == HASHES_FILE || (name.ends_with(".postcard") && is_current_cache(name))
}

/// Writes the caches of `directory` to `target`: those holding a package of `only` (all, when it is
/// empty) and none of `without`. The JSON line names what each cache holds.
pub fn export(
    directory: &Path,
    target: &Path,
    (only, without): (&[String], &[String]),
    json: bool,
    out: &mut impl Write,
) -> Result<(), String> {
    let target = archive_path(target);
    let mut entries = Vec::new();
    for entry in std::fs::read_dir(directory).map_err(|e| format!("{}: {e}", directory.display()))?.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let held = cache_holds(&name);
        let wanted = only.is_empty() || held.is_some_and(|h| only.iter().any(|o| o == h));
        if exportable(&name)
            && wanted
            && held.is_none_or(|h| !without.iter().any(|o| o == h))
            && let Ok(bytes) = std::fs::read(entry.path())
        {
            entries.push((name, bytes));
        }
    }
    entries.sort();
    let count = entries.len();
    let holds: std::collections::BTreeMap<_, _> =
        entries.iter().filter_map(|(n, _)| Some((n.clone(), cache_holds(n)?.to_string()))).collect();
    let archive = Archive { magic: MAGIC.into(), key: cache_key().into(), entries };
    let bytes = postcard::to_allocvec(&archive).map_err(|e| e.to_string())?;
    crate::util::write_atomic(&target, &bytes).map_err(|e| format!("{}: {e}", target.display()))?;
    if json {
        let value = serde_json::json!({ "archive": target.display().to_string(), "entries": count, "bytes": bytes.len(), "holds": holds });
        let _ = writeln!(out, "{value}");
    } else {
        let _ = writeln!(
            out,
            "exported {}, {}, to {}",
            crate::util::plural(count, "cache file"),
            bytesize::ByteSize(bytes.len() as u64),
            target.display()
        );
    }
    Ok(())
}

pub fn import(directory: &Path, source: &Path, json: bool, out: &mut impl Write) -> Result<(), String> {
    let source = archive_path(source);
    let bytes = std::fs::read(&source).map_err(|e| format!("{}: {e}", source.display()))?;
    unpack(directory, &bytes, &source.display().to_string(), json, out)
}

/// [`import`] of an archive's bytes, `source` naming where they came from.
pub fn unpack(directory: &Path, bytes: &[u8], source: &str, json: bool, out: &mut impl Write) -> Result<(), String> {
    let mut skipped: Vec<String> = Vec::new();
    let mut imported = 0usize;
    match postcard::from_bytes::<Archive>(bytes) {
        Err(e) => skipped.push(format!("{source}: not a cache archive ({e})")),
        Ok(a) if a.magic != MAGIC => skipped.push(format!("{source}: not a cache archive")),
        Ok(a) if a.key != cache_key() => skipped.push(format!(
            "{source}: built by another satex build (key {}), this build is key {}",
            a.key,
            cache_key()
        )),
        Ok(a) => {
            crate::util::private_dir(directory).map_err(|e| format!("{}: {e}", directory.display()))?;
            for (name, data) in a.entries {
                let target = directory.join(&name);
                let reason = if Path::new(&name).file_name().is_none_or(|n| n.to_string_lossy() != name) {
                    Some("not a plain file name".to_string())
                } else if !exportable(&name) {
                    Some("not a cache this build can use".to_string())
                } else if name == HASHES_FILE && target.exists() {
                    Some("this directory has its own".to_string())
                } else {
                    crate::util::write_atomic(&target, &data).err().map(|e| e.to_string())
                };
                match reason {
                    Some(reason) => skipped.push(format!("skipped {name}: {reason}")),
                    None => imported += 1,
                }
            }
        }
    }
    if json {
        let value = serde_json::json!({ "imported": imported, "skipped": skipped });
        let _ = writeln!(out, "{value}");
    } else {
        for line in &skipped {
            let _ =
                writeln!(out, "{}", if line.starts_with("skipped") { line.clone() } else { format!("skipped {line}") });
        }
        let imported = crate::util::plural(imported, "cache file");
        let _ = writeln!(out, "imported {imported} into {}", directory.display());
    }
    Ok(())
}
