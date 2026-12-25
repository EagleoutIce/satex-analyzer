//! `satex cache`: status of the kernel and package caches, and the `build`,
//! `clear` and `prune` actions.

use std::io::Write;

use crate::cli::render;
use crate::project::config::Config;

pub mod archive;
pub mod background;
pub mod build;

/// What a cache command says when no folder can be found: the cause and the way out.
pub(crate) const NO_DIRECTORY: &str = "no cache directory: no home folder is known. Set cache.dir or SATEX_CACHE";

use crate::caches::format::cache_dir as directory;

/// Status of the kernel and package caches, printed by `satex cache` without
/// a further action. It reads the cache files only: a missing kernel cache is
/// said, never built.
pub fn status(cfg: &Config, as_json: bool, out: &mut impl Write) -> Result<(), String> {
    let directory = directory(cfg);
    let kernels = directory.as_deref().map(crate::caches::format::kernel_caches).unwrap_or_default();
    let packages = directory.as_deref().map(crate::caches::format::package_caches).unwrap_or_default();
    let background = directory.as_deref().map(background::status);
    // Everything the directory holds, which `limits.cache_size` bounds, and the stored runs in it.
    let (files, bytes) = directory.as_deref().map(held).unwrap_or_default();
    let documents = directory.as_deref().map_or(0, |d| crate::caches::document::stored(d).len());
    let limit = cfg.limits.cache_size.as_u64();
    if as_json {
        let json = serde_json::json!({
            "cache_dir": directory.as_ref().map(|d| d.display().to_string()),
            "key": crate::caches::format::cache_key(),
            "kernels": kernels.iter().map(|(name, bytes)| serde_json::json!({ "name": name, "bytes": bytes })).collect::<Vec<_>>(),
            "packages": { "count": packages.0, "bytes": packages.1 },
            "documents": documents,
            "files": files,
            "bytes": bytes,
            "limit_bytes": limit,
            "background": background.as_ref().map(|(state, last)| {
                serde_json::json!({ "state": state, "last": last, "setting": cfg.cache.background.as_str() })
            }),
        });
        let _ = write!(out, "{}", crate::cli::json_text(&json)?);
        return Ok(());
    }

    let row = |name: &str| render::label(&format!("{name:<11}"));
    let kernel = match kernels.is_empty() {
        true => "none for this satex build: the next run builds it".to_string(),
        false => kernels
            .iter()
            .map(|(name, bytes)| format!("{name} {} ({})", render::good("cached"), bytesize::ByteSize(*bytes)))
            .collect::<Vec<_>>()
            .join(", "),
    };
    let _ = writeln!(
        out,
        "{} {}\n  {}{kernel}",
        render::heading("cache"),
        directory.as_ref().map(|d| d.display().to_string()).unwrap_or_else(|| "disabled".into()),
        row("kernel"),
    );
    if let Some(directory) = &directory {
        let pruned = crate::analysis::machine::prune_caches(directory, cfg.eviction());
        if pruned.files > 0 {
            let _ = writeln!(
                out,
                "  {}{} caches, {}: no build can use them, or past limits.cache_size",
                row("pruned"),
                pruned.files,
                bytesize::ByteSize(pruned.bytes)
            );
        }
        let _ = writeln!(
            out,
            "  {}{} in {files} files, {documents} documents · limits.cache_size: {}",
            row("size"),
            bytesize::ByteSize(bytes),
            if limit == 0 { "none".to_string() } else { bytesize::ByteSize(limit).to_string() },
        );
        let index = &cfg.cache.index;
        let prepares: Vec<String> = if index.packages.is_empty() {
            let found = build::discover_expensive(directory, build::EXPENSIVE_BYTES);
            let found = found.into_iter().map(|(name, _)| name).filter(|name| !index.common.contains(name));
            index.common.iter().cloned().chain(found).collect()
        } else {
            index.packages.clone()
        };
        const SHOWN: usize = 6;
        let more = prepares.len().saturating_sub(SHOWN);
        let _ = writeln!(
            out,
            "  {}{} stored, {}\n  {}{} packages: {}{}",
            row("packages"),
            packages.0,
            bytesize::ByteSize(packages.1),
            row("prepare"),
            prepares.len(),
            prepares[..prepares.len().min(SHOWN)].join(", "),
            if more > 0 { format!(", … +{more}") } else { String::new() },
        );
        if let Some((state, last)) = background {
            let _ = writeln!(
                out,
                "  {}{state} · cache.background: {}{}",
                row("background"),
                cfg.cache.background.as_str(),
                last.map(|l| format!(", {l}")).unwrap_or_default()
            );
        }
    }
    Ok(())
}

/// `satex cache export`: write the valid caches to `target`.
pub fn export(
    cfg: &Config,
    target: &std::path::Path,
    filter: (&[String], &[String]),
    json: bool,
    out: &mut impl Write,
) -> Result<(), String> {
    let directory = dir_of(cfg)?;
    archive::export(&directory, target, filter, json, out)
}

/// `satex cache import`: unpack an archive into the cache directory.
pub fn import(cfg: &Config, source: &std::path::Path, json: bool, out: &mut impl Write) -> Result<(), String> {
    let directory = dir_of(cfg)?;
    archive::import(&directory, source, json, out)
}

/// Where releases are published.
const RELEASES: &str = "https://github.com/eagleoutice/satex-analyzer/releases/download";

/// The kernels a release ships for each TeX Live release and installation scheme (release.yml).
#[derive(Clone, Copy, Debug, clap::ValueEnum)]
pub enum Scheme {
    /// Every package of TeX Live.
    Full,
    /// `scheme-small`, as the GitHub Action installs it.
    Small,
}

/// `satex cache fetch`: the kernels shipped with a release, checked against their SHA-256, then
/// imported. A kernel is still only used where every file and lookup of its build matches
/// this machine, so a wrong or outdated one costs the download alone.
pub fn fetch(
    cfg: &Config,
    (url, sha256): (Option<&str>, Option<&str>),
    scheme: Scheme,
    json: bool,
    out: &mut impl Write,
) -> Result<(), String> {
    let directory = dir_of(cfg)?;
    if url.is_none() && !crate::caches::format::kernel_caches(&directory).is_empty() {
        let _ = writeln!(out, "nothing fetched: this build's kernel is cached");
        return Ok(());
    }
    let get = |url: &str| crate::cli::tlver::get(url).map_err(|e| e.to_string());
    // A server's own checksum vouches for nothing: only satex's release may name it.
    if sha256.is_none() && url.is_some_and(|u| u.contains("://") && !u.starts_with("file://")) {
        return Err("`--url` needs `--sha256 HEX`, the checksum of that archive".into());
    }
    let (url, sums) = match url {
        Some(url) => (url.to_string(), None),
        None => {
            let found = crate::caches::distribution::discover(&cfg.distribution_request());
            let year = found.distribution.year.ok_or("the TeX Live release is unknown: no kernel to fetch")?;
            let name = format!(
                "satex-kernels-tl{year}-{}.bin",
                match scheme {
                    Scheme::Full => "full",
                    Scheme::Small => "small",
                }
            );
            let release = format!("{RELEASES}/v{}", env!("CARGO_PKG_VERSION"));
            (format!("{release}/{name}"), Some((format!("{release}/SHA256SUMS"), name)))
        }
    };
    let want = match (sha256, sums) {
        (Some(hex), _) => hex.to_string(),
        (None, Some((sums, name))) => checksum(&String::from_utf8_lossy(&get(&sums)?), &name)
            .ok_or_else(|| format!("{name} is not in {sums}: this release ships no kernel for it"))?,
        (None, None) => checksum_beside(&get(&format!("{url}.sha256"))?),
    };
    let bytes = get(&url)?;
    let got = crate::util::digest::sha256(&bytes);
    if !got.eq_ignore_ascii_case(want.trim()) {
        return Err(format!("{url}: SHA-256 {got}, expected {}", want.trim()));
    }
    crate::util::private_dir(&directory).map_err(|e| format!("{}: {e}", directory.display()))?;
    let held = directory.join(format!("fetched-{}.tmp", std::process::id()));
    std::fs::write(&held, &bytes).map_err(|e| format!("{}: {e}", held.display()))?;
    let done = archive::import(&directory, &held, json, out);
    let _ = std::fs::remove_file(&held);
    done
}

/// The SHA-256 a `SHA256SUMS` file gives `name`.
fn checksum(sums: &str, name: &str) -> Option<String> {
    let rows = sums.lines().filter_map(|line| line.split_once(char::is_whitespace));
    rows.into_iter().find(|(_, file)| file.trim().trim_start_matches('*') == name).map(|(hex, _)| hex.to_string())
}

/// The checksum a `.sha256` file holds.
fn checksum_beside(file: &[u8]) -> String {
    String::from_utf8_lossy(file).split_whitespace().next().unwrap_or_default().into()
}

/// The cache directory, for the commands that need one.
fn dir_of(cfg: &Config) -> Result<std::path::PathBuf, String> {
    directory(cfg).ok_or_else(|| NO_DIRECTORY.into())
}

/// The files the cache directory holds, counted and summed.
fn held(dir: &std::path::Path) -> (usize, u64) {
    crate::caches::format::tally(crate::caches::format::cache_entries(dir).filter(|(.., m)| m.is_file()))
}

/// `satex cache clear`: delete every cache satex keeps.
pub fn clear(cfg: &Config, json: bool, out: &mut impl Write) -> Result<(), String> {
    let directory = dir_of(cfg)?;
    // What the directory held before, so the report can say what was freed.
    let before = held(&directory).1;
    let removed = crate::caches::format::clear(&directory).map_err(|e| e.to_string())?;
    let freed = before.saturating_sub(held(&directory).1);
    if json {
        let text = crate::cli::json_text(&serde_json::json!({
            "removed": removed,
            "freed_bytes": freed,
            "directory": directory.display().to_string(),
        }))?;
        let _ = write!(out, "{text}");
    } else {
        let _ = writeln!(
            out,
            "removed {}, {} freed, from {}",
            crate::util::plural(removed, "cache file"),
            bytesize::ByteSize(freed),
            directory.display()
        );
    }
    Ok(())
}

/// `satex cache stop`: end the background builder after its current package.
/// The parts of a segment's effect, as [`crate::analysis::machine::TreeSize::sections`] counts them.
const SECTIONS: [&str; 5] = ["rest", "vertices", "edges", "definitions", "expansions"];

/// `satex cache show`: each package's cache files, largest first, with their variants.
pub fn show(cfg: &Config, packages: &[String], json: bool, out: &mut impl Write) -> Result<(), String> {
    let directory = dir_of(cfg)?;
    let entries = match std::fs::read_dir(&directory) {
        Ok(entries) => Some(entries),
        // nothing was cached yet
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(format!("{}: {e}", directory.display())),
    };
    let mut files: Vec<(String, std::path::PathBuf, u64)> = (entries.into_iter().flatten().flatten())
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let package = crate::caches::format::cache_holds(&name)?;
            (packages.is_empty() || packages.iter().any(|p| p == package))
                .then(|| (package.to_string(), e.path(), e.metadata().map_or(0, |m| m.len())))
        })
        .collect();
    files.sort_by_key(|f| std::cmp::Reverse(f.2));
    if files.is_empty() && packages.is_empty() && !json {
        let _ = writeln!(out, "no package cached in {}", directory.display());
    }
    let mut rows = Vec::new();
    for (package, path, bytes) in &files {
        let trees = crate::analysis::machine::tree_sizes(path).unwrap_or_default();
        if json {
            rows.push(serde_json::json!({
                "package": package, "file": path.display().to_string(), "bytes": bytes,
                "variants": trees.iter().map(|t| serde_json::json!({
                    "segments": t.segments, "steps": t.steps, "reads": t.reads, "effect": t.effect,
                    "sections": SECTIONS.iter().zip(t.sections).map(|(k, n)| (k.to_string(), n.into())).collect::<serde_json::Map<_, _>>(),
                    "root": t.root.iter().map(|(k, h)| format!("{k}:{h:016x}")).collect::<Vec<_>>(),
                })).collect::<Vec<_>>(),
            }));
            continue;
        }
        let _ = writeln!(
            out,
            "{} {} · {} variants · {}",
            render::heading(package),
            bytesize::ByteSize(*bytes),
            trees.len(),
            render::label(&path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default())
        );
        for (i, t) in trees.iter().enumerate() {
            // root parts that differ from the first variant
            let differs: Vec<&str> = t
                .root
                .iter()
                .filter(|(k, h)| trees[0].root.iter().find(|(k0, _)| k0 == k).is_none_or(|(_, h0)| h0 != h))
                .map(|(k, _)| k.as_str())
                .collect();
            // parts no segment depended on: any value is served
            let open: Vec<&str> = t.root.iter().filter(|(_, h)| *h == 0).map(|(k, _)| k.as_str()).collect();
            let _ = writeln!(
                out,
                "  {}{} segments · {} steps · reads {} · effect {} ({}){}{}",
                render::label(&format!("{:<4}", i + 1)),
                t.segments,
                crate::analysis::machine::compact_count(t.steps),
                bytesize::ByteSize(t.reads as u64),
                bytesize::ByteSize(t.effect as u64),
                SECTIONS
                    .iter()
                    .zip(t.sections)
                    .map(|(k, n)| format!("{k} {}", bytesize::ByteSize(n as u64)))
                    .collect::<Vec<_>>()
                    .join(", "),
                if i > 0 && !differs.is_empty() {
                    format!(" · differs in {}", differs.join(", "))
                } else {
                    String::new()
                },
                if open.is_empty() { String::new() } else { format!(" · any {}", open.join(", ")) }
            );
        }
    }
    // `document`, or no name at all: the documents an analysis is stored of.
    let documents = match packages.is_empty() || packages.iter().any(|p| p == "document") {
        true => crate::caches::document::stored(&directory),
        false => Vec::new(),
    };
    for (document, file, bytes, at) in &documents {
        let name = document.as_ref().map_or("a text without a file".to_string(), |p| p.display().to_string());
        let age = at.and_then(|at| at.elapsed().ok()).map(|d| d.as_secs());
        if json {
            rows.push(serde_json::json!({
                "document": document, "file": file.display().to_string(), "bytes": bytes, "age_seconds": age,
            }));
            continue;
        }
        let short = document.as_ref().and_then(|p| p.file_name()).map_or(name.clone(), |n| n.to_string_lossy().into());
        let ago = match age {
            Some(s) if s < 120 => format!("{s} s ago"),
            Some(s) if s < 7200 => format!("{} min ago", s / 60),
            Some(s) if s < 172_800 => format!("{} h ago", s / 3600),
            Some(s) => format!("{} days ago", s / 86_400),
            None => String::new(),
        };
        let _ = writeln!(
            out,
            "{} {} · {ago} · {}",
            render::heading(&format!("document {short}")),
            bytesize::ByteSize(*bytes),
            render::label(&name)
        );
    }
    if json {
        let _ = writeln!(out, "{}", serde_json::Value::Array(rows));
    } else if files.is_empty() && documents.is_empty() {
        let _ = match packages.is_empty() {
            true => writeln!(out, "no package caches in {}", directory.display()),
            false => writeln!(out, "no cache file for {} in {}", packages.join(", "), directory.display()),
        };
    }
    Ok(())
}

pub fn stop(cfg: &Config, json: bool, out: &mut impl Write) -> Result<(), String> {
    let directory = dir_of(cfg)?;
    let running = background::stop(&directory)?;
    if json {
        let _ = writeln!(
            out,
            "{}",
            serde_json::json!({ "running": running, "directory": directory.display().to_string() })
        );
    } else {
        let _ = writeln!(
            out,
            "{} {}",
            render::label("background"),
            if running { "stops after the package it is on" } else { "was not running, and will not start" }
        );
    }
    Ok(())
}

/// `satex cache prune`: apply the size and staleness pruning now.
pub fn prune(cfg: &Config, size: Option<bytesize::ByteSize>, json: bool, out: &mut impl Write) -> Result<(), String> {
    let directory = dir_of(cfg)?;
    let mut keep = cfg.eviction();
    keep.bytes = size.map_or(keep.bytes, |size| size.as_u64());
    let pruned = crate::analysis::machine::prune_caches(&directory, keep);
    if json {
        let text = crate::cli::json_text(&serde_json::json!({
            "removed": pruned.files,
            "bytes": pruned.bytes,
            "directory": directory.display().to_string(),
        }))?;
        let _ = write!(out, "{text}");
    } else {
        let _ = writeln!(
            out,
            "{} {}, {}, from {}",
            render::label("pruned"),
            crate::util::plural(pruned.files, "cache file"),
            bytesize::ByteSize(pruned.bytes),
            directory.display()
        );
    }
    Ok(())
}

/// `satex cache verify`: read every cache of this build, and remove the
/// damaged ones. Other builds' caches are counted, not read.
pub fn verify(cfg: &Config, json: bool, out: &mut impl Write) -> Result<(), String> {
    use crate::caches::{document, format};
    let directory = dir_of(cfg)?;
    let (mut sound, mut foreign, mut broken) = (0usize, 0usize, Vec::new());
    for (name, path, _) in format::cache_entries(&directory).filter(|(n, ..)| n.ends_with(".postcard")) {
        let whole = match () {
            _ if name.starts_with("document-") => document::decodes(&path),
            _ if !name.starts_with("format-") && !name.starts_with("package-") => crate::caches::whole(&path),
            _ if !format::is_current_cache(&name) => {
                foreign += 1;
                continue;
            }
            _ if name.starts_with("format-") => std::fs::read(&path).is_ok_and(|b| format::decodes(&path, &b)),
            _ => crate::analysis::machine::tree_sizes(&path).is_some(),
        };
        match whole {
            true => sound += 1,
            false => {
                let _ = std::fs::remove_file(&path);
                broken.push(name);
            }
        }
    }
    broken.sort();
    if json {
        let value = serde_json::json!({
            "directory": directory.display().to_string(), "sound": sound, "other_builds": foreign, "removed": broken,
        });
        let _ = writeln!(out, "{value}");
    } else {
        for name in &broken {
            let _ = writeln!(out, "{} {name}: damaged", render::label("removed"));
        }
        let _ = writeln!(
            out,
            "{} {sound} sound, {} removed, {foreign} of other satex builds, in {}",
            render::label("verified"),
            broken.len(),
            directory.display()
        );
    }
    Ok(())
}
