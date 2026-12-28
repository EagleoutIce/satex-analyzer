//! `satex query updates`: whether each loaded package is its newest release. Offline, a package without a fresh record is
//! `unknown`, never `current`.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use super::Output;
use crate::analysis::footprint::Footprint;
use crate::analysis::machine::{Analysis, Machine};
use crate::engine::builtins::LoadKind;
use crate::project::config::{Config, TemplatesConfig, UpdatesConfig};
use crate::queries::query::{Record, identification};

pub fn run(analysis: &Analysis, cfg: &Config) -> Result<Output, String> {
    let dir = crate::caches::format::cache_dir(cfg).map(|d| d.join("updates"));
    let mut seen = BTreeSet::new();
    let mut rows = Vec::new();
    for load in &analysis.facts.loads {
        let wanted = matches!(load.kind, LoadKind::Package | LoadKind::Class);
        let (Some(path), true) = (load.path.as_deref(), wanted) else { continue };
        if !seen.insert(load.name.clone()) {
            continue;
        }
        let installed = identification(analysis, load.file).or_else(|| load.provided.clone()).unwrap_or_default();
        rows.push(check(&load.name, load.kind, Path::new(path), &installed, cfg, dir.as_deref()));
    }
    Ok(Output::Records(rows))
}

fn check(name: &str, kind: LoadKind, path: &Path, installed: &str, cfg: &Config, dir: Option<&Path>) -> Record {
    let (date, version) = stamp(installed);
    let mut row = Record::new();
    row.insert("name".into(), json!(name));
    row.insert("installed".into(), json!(format!("{date} v{version}").trim_end_matches(" v").trim()));
    let (record, fresh) = match release(name, &cfg.updates, dir) {
        Ok(found) => found,
        Err(why) => {
            row.insert("status".into(), json!("unknown"));
            row.insert("note".into(), json!(why));
            return row;
        }
    };
    let text = |k: &str| record["version"][k].as_str().unwrap_or_default().to_string();
    let (new_date, new_version) = (text("date"), text("number"));
    row.insert("newest".into(), json!(format!("{new_date} v{new_version}").trim_end_matches(" v").trim()));
    let dated = |d: &str| d.len() == 10 && d.bytes().enumerate().all(|(i, b)| b.is_ascii_digit() || i == 4 || i == 7);
    let same = !version.is_empty() && version == new_version.trim_start_matches('v');
    let status = match (dated(&date) && dated(&new_date), same) {
        (_, true) => "current",
        (true, _) if date >= new_date => "current",
        (true, _) => "outdated",
        _ => "unknown",
    };
    if status == "unknown" {
        row.insert("note".into(), json!("no release date to compare: the installed file or the index names none"));
    }
    // A stale record may miss a newer release: it may show a package outdated but never current.
    let status = if status == "current" && !fresh { "unknown" } else { status };
    row.insert("status".into(), json!(status));
    if !fresh {
        row.insert("note".into(), json!("the cached record is past `updates.refresh_days`"));
    }
    if status == "outdated" && cfg.updates.changes {
        match changes(name, kind, path, &record, cfg, dir) {
            Ok(found) => row.extend(found),
            Err(why) => drop(row.insert("note".into(), json!(why))),
        }
    }
    row
}

pub fn stamp(text: &str) -> (String, String) {
    let mut words = text.split_whitespace();
    let date = words.next().unwrap_or_default().replace('/', "-");
    let version = words.next().filter(|w| w.starts_with(|c: char| c == 'v' || c.is_ascii_digit()));
    (date, version.unwrap_or_default().trim_start_matches('v').to_string())
}

fn release(name: &str, u: &UpdatesConfig, dir: Option<&Path>) -> Result<(Value, bool), String> {
    if !name.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c)) {
        return Err(format!("`{name}` is no package name an index knows"));
    }
    let url = u.index.replace("{name}", name);
    let file = dir.map(|d| d.join(format!("{name}.json")));
    let now = time::OffsetDateTime::now_utc().unix_timestamp();
    let cached = file.as_ref().and_then(|f| serde_json::from_slice::<Value>(&crate::util::read_whole(f).ok()?).ok());
    let cached = cached.filter(|c| c["url"] == url);
    let at = cached.as_ref().and_then(|c| c["fetched"].as_i64()).unwrap_or_default();
    match cached {
        Some(c) if now - at < i64::from(u.refresh_days) * 86_400 => return Ok((c["record"].clone(), true)),
        _ if url.starts_with("file://") => {}
        Some(c) if !u.fetch => return Ok((c["record"].clone(), false)),
        _ => {}
    }
    let fetched = bytes(&url, u).and_then(|b| serde_json::from_slice::<Value>(&b).map_err(|e| format!("{url}: {e}")));
    let record = match fetched {
        Ok(r) if r["version"].is_object() => r,
        Ok(_) => return Err(format!("{url}: no release version")),
        Err(e) => return cached.map(|c| (c["record"].clone(), false)).ok_or(e),
    };
    if let Some(f) = file.filter(|_| !url.starts_with("file://")) {
        let entry = json!({ "url": url, "fetched": now, "record": record });
        let _ = crate::util::write_atomic(&f, entry.to_string().as_bytes());
    }
    Ok((record, true))
}

fn limits(u: &UpdatesConfig) -> TemplatesConfig {
    TemplatesConfig {
        fetch: u.fetch,
        timeout: u.timeout,
        max_bytes: u.max_bytes,
        max_files: u.max_files,
        ..Default::default()
    }
}

fn bytes(url: &str, u: &UpdatesConfig) -> Result<Vec<u8>, String> {
    if let Some(p) = crate::util::url::from_file_url(url) {
        return crate::util::read_whole(p).map_err(|e| format!("{url}: {e}"));
    }
    if !u.fetch {
        return Err(format!("{url}: fetching is off (`updates.fetch`)"));
    }
    crate::lsp::templates::download(url, &limits(u)).map_err(|e| format!("{url}: {e}"))
}

fn files(url: &str, u: &UpdatesConfig) -> Result<Vec<(String, Vec<u8>)>, String> {
    match crate::util::url::from_file_url(url).filter(|p| p.is_dir()) {
        Some(dir) => crate::lsp::templates::folder(&dir, &limits(u)),
        None => crate::lsp::templates::unzip(&bytes(url, u)?, &limits(u)),
    }
}

fn unpacked(name: &str, file: &str, record: &Value, u: &UpdatesConfig, dir: &Path) -> Result<PathBuf, String> {
    let version: String = record["version"]["number"]
        .as_str()
        .unwrap_or("unversioned")
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || ".-_".contains(*c))
        .collect();
    let at = dir.join(name).join(version);
    if !at.is_dir() {
        // the record's paths go into a URL: they may neither name a host nor climb
        let plain = |v: &&str| {
            v.starts_with('/')
                && !v.contains("..")
                && v.chars().all(|c| c.is_ascii_alphanumeric() || "/._-+".contains(c))
        };
        let fill = |t: &String| {
            let (install, path) =
                (record["install"].as_str().filter(plain), record["ctan"]["path"].as_str().filter(plain));
            let t = t.replace("{name}", name);
            let t = if t.contains("{install}") { t.replace("{install}", install?) } else { t };
            Some(if t.contains("{path}") { t.replace("{path}", path?) } else { t })
        };
        let mut failed = Vec::new();
        let got = u.archives.iter().filter_map(fill).find_map(|url| files(&url, u).map_err(|e| failed.push(e)).ok());
        let got = got.ok_or_else(|| format!("no archive of the release: {}", failed.join(", ")))?;
        let made = at.parent().map_or(Ok(()), crate::util::private_dir).and_then(|()| crate::util::fresh_dir(&at));
        let part = made.map_err(|e| format!("{}: {e}", at.display()))?;
        let mut wrote = got.iter().map(|(p, b)| crate::util::write_atomic(&part.join(p), b.as_ref()));
        if let Err(e) = wrote.try_for_each(|w| w).and_then(|()| std::fs::rename(&part, &at)) {
            let _ = std::fs::remove_dir_all(&part);
            return Err(format!("{}: {e}", at.display()));
        }
    }
    walkdir::WalkDir::new(&at)
        .follow_links(false)
        .into_iter()
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_file() && e.file_name() == file)
        .min_by_key(walkdir::DirEntry::depth)
        .and_then(|e| e.path().parent().map(Path::to_path_buf))
        .ok_or_else(|| format!("the release ships no {file}, only its sources"))
}

fn changes(
    name: &str,
    kind: LoadKind,
    path: &Path,
    record: &Value,
    cfg: &Config,
    dir: Option<&Path>,
) -> Result<Record, String> {
    let file = kind.file(name).ok_or_else(|| format!("{name}: not a package or class"))?;
    let dir = dir.ok_or("no cache directory to unpack the release into")?;
    let newer = unpacked(name, &file, record, &cfg.updates, dir)?;
    let old = surface(&probe(name, kind, &crate::project::paths::dir_of(path), cfg), name);
    let new = surface(&probe(name, kind, &newer, cfg), name);
    let mut out = Record::new();
    let mut changes = ["added", "removed", "changed"].map(|field| (field, Vec::new(), 0));
    for key in old.keys().chain(new.keys()).collect::<BTreeSet<_>>() {
        let which = match (old.get(key), new.get(key)) {
            (None, Some(_)) => 0,
            (Some(_), None) => 1,
            (Some(a), Some(b)) if a != b => 2,
            _ => continue,
        };
        match key.1 {
            true => changes[which].2 += 1,
            false => changes[which].1.push(key.0.clone()),
        }
    }
    for (field, list, n) in changes {
        out.insert(field.into(), json!(list.join(" ")));
        out.insert(format!("{field}_internal"), json!(n));
    }
    Ok(out)
}

fn probe(name: &str, kind: LoadKind, dir: &Path, cfg: &Config) -> Analysis {
    let source = match kind {
        LoadKind::Class => format!("\\documentclass{{{name}}}\n\\begin{{document}}\n\\end{{document}}\n"),
        _ => format!("\\documentclass{{article}}\n\\usepackage{{{name}}}\n\\begin{{document}}\n\\end{{document}}\n"),
    };
    let mut cfg = cfg.clone();
    cfg.cache.document = false;
    Machine::analyze(&source, Some(&dir.join("satex-probe.tex")), &cfg)
}

fn surface(a: &Analysis, package: &str) -> BTreeMap<(String, bool), BTreeSet<String>> {
    let footprint = Footprint::file(a, package).map(|file| Footprint::of(a, file)).unwrap_or_default();
    let defined = footprint.writes.iter().filter(|w| w.meaning && w.kind.as_deref() != Some("option"));
    let names: BTreeMap<&str, (bool, String)> =
        defined.map(|w| (w.name.as_str(), (w.public, format!("{:?} {:?}", w.kind, w.digest)))).collect();
    let mut out = BTreeMap::new();
    for (name, (public, meaning)) in &names {
        if name.starts_with("end") && names.contains_key(&name[3..]) {
            continue;
        }
        let end = names.get(format!("end{name}").as_str());
        let shown = if end.is_some() { format!("{{{name}}}") } else { format!("\\{name}") };
        let both = [meaning].into_iter().chain(end.map(|(_, m)| m)).cloned().collect();
        out.insert((shown, !public), both);
    }
    for (option, default) in crate::queries::query::package_options(a, package) {
        out.insert((format!("[{option}]"), false), default.into_iter().collect());
    }
    out
}
