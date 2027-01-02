//! `satex cache tlver`: builds and fetches the TeX Live version database, and `satex query tlver` asks it.

use crate::tlver::{self, TlDb, extract};
use std::path::{Path, PathBuf};

/// Where releases of the base database are published: one pack per extractor.
const BASE: &str = "https://github.com/eagleoutice/satex-analyzer/releases/download";

#[derive(Clone, clap::Subcommand)]
pub enum Action {
    /// Extract one installation (the folder holding `texmf-dist` and `tlpkg`) into the
    /// local layer and rebuild the database.
    Extract {
        root: PathBuf,
        #[arg(long)]
        id: Option<String>,
        #[arg(long, default_value_t = 4)]
        jobs: usize,
        /// Seconds one package's run may take.
        #[arg(long, default_value_t = 120)]
        timeout: u64,
        /// Only these packages or classes (`tikz`, `beamer.cls`), repeatable.
        #[arg(long)]
        only: Vec<String>,
        /// Files, packages and dates only: no runs.
        #[arg(long)]
        files_only: bool,
        /// Only files whose bytes have no answer yet, though it be a partial one.
        #[arg(long)]
        unseen: bool,
        /// One part of the packages, as `2/3`: machines that each take one share a release.
        #[arg(long, value_parser = part, default_value = "1/1")]
        part: (usize, usize),
    },
    /// Join the base and local layers into the database.
    Build {
        /// Past the sanity gate (a release with under half the files of the one before).
        #[arg(long)]
        force: bool,
        /// Keep only what a run over these files (base names, one per line) asks, and write that to
        /// `--out` instead of the cache: the site ships it to the playground.
        #[arg(long, value_name = "LIST", requires = "out")]
        files: Option<PathBuf>,
        #[arg(long, value_name = "FILE", requires = "files")]
        out: Option<PathBuf>,
    },
    /// Write base and local layers as one pack, the file `fetch` reads.
    Pack { out: PathBuf },
    /// Download the base pack, check its SHA-256 and rebuild.
    Fetch {
        /// A pack's URL or path. By default the release of this satex's extractor.
        #[arg(long)]
        url: Option<String>,
        /// The pack's SHA-256. By default the `.sha256` beside it.
        #[arg(long)]
        sha256: Option<String>,
    },
    /// Releases, files, and how many runs finished per release. With `--files`, also the files only partly extracted.
    Report {
        #[arg(long)]
        files: bool,
    },
    /// What each release has for control sequences (`\NewDocumentCommand`) and files (`tikz.sty`), as `satex query tlver`
    /// answers. Only this form has `--readers` and `--loads`.
    Query {
        names: Vec<String>,
        /// The files that read each name instead of those defining it.
        #[arg(long, conflicts_with = "loads")]
        readers: bool,
        /// The files each named file (`hyperref.sty`) loads.
        #[arg(long)]
        loads: bool,
    },
    /// One run, as `extract` starts it: what each file defined, as JSON.
    #[command(hide = true)]
    Probe {
        #[arg(long)]
        root: PathBuf,
        #[arg(long)]
        package: Option<String>,
    },
}

/// `2/3` as the second of three parts, counted from 0.
fn part(text: &str) -> Result<(usize, usize), String> {
    let (k, n) = text.split_once('/').ok_or("expected K/N, as 2/3")?;
    match (k.parse::<usize>(), n.parse::<usize>()) {
        (Ok(k), Ok(n)) if (1..=n).contains(&k) => Ok((k - 1, n)),
        _ => Err("expected K/N with K from 1 to N, as 2/3".into()),
    }
}

fn dir(cfg: &crate::Config) -> Result<PathBuf, String> {
    let cache = crate::caches::format::enabled_cache_dir(cfg)
        .or_else(crate::caches::format::default_cache_dir)
        .ok_or("no cache directory")?;
    Ok(extract::dir(&cache))
}

pub fn run(action: &Action, cfg: &crate::Config) -> Result<String, Box<dyn std::error::Error>> {
    let dir = dir(cfg)?;
    Ok(match action {
        Action::Probe { root, package } => serde_json::to_string(&extract::probe(root, package.as_deref()))?,
        Action::Extract { root, id, jobs, timeout, only, files_only, unseen, part } => {
            let id = id.clone().unwrap_or_else(|| extract::tree_id(root));
            let timeout = std::time::Duration::from_secs(*timeout);
            let e = extract::Extract {
                root: root.clone(),
                out: dir.clone(),
                id,
                jobs: *jobs,
                timeout,
                only: only.clone(),
                files_only: *files_only,
                again: true,
                unseen: *unseen,
                part: *part,
            };
            let report = extract::extract(&e)?;
            let (store, path) = extract::build_dir(&dir, false)?;
            format!("{}\n{}\n", serde_json::to_string_pretty(&report)?, summary(&store, &path))
        }
        Action::Build { force, files: None, .. } => {
            let (store, path) = extract::build_dir(&dir, *force)?;
            summary(&store, &path)
        }
        Action::Build { force, files: Some(files), out } => {
            let out = out.as_ref().ok_or("`--files` needs `--out FILE`")?;
            let mut store = extract::build_layers(&dir, *force)?;
            let names = String::from_utf8(crate::util::read_whole(files)?)?;
            store.restrict(&names.lines().map(str::to_string).collect());
            crate::util::write_atomic(out, &store.encode())?;
            summary(&store, out)
        }
        Action::Pack { out } => {
            extract::pack(&dir, out)?;
            format!("{} ({})\n", out.display(), crate::util::digest::sha256(&crate::util::read_whole(out)?))
        }
        Action::Fetch { url, sha256: want } => {
            // a server's own checksum vouches for nothing: another address than satex's release needs one known before
            if want.is_none() && url.as_ref().is_some_and(|u| u.contains("://") && !u.starts_with("file://")) {
                return Err("`--url` needs `--sha256 HEX`, the checksum of that pack".into());
            }
            let url = url.clone().unwrap_or_else(|| format!("{BASE}/{}/tlver-base.tlp", tlver::EXTRACTOR));
            let bytes = get(&url)?;
            let want = match want {
                Some(w) => w.clone(),
                None => String::from_utf8(get(&format!("{url}.sha256"))?)?
                    .split_whitespace()
                    .next()
                    .unwrap_or_default()
                    .into(),
            };
            let got = crate::util::digest::sha256(&bytes);
            if !got.eq_ignore_ascii_case(want.trim()) {
                return Err(format!("{url}: SHA-256 {got}, expected {want}").into());
            }
            extract::check(std::path::Path::new(&url), &bytes)?;
            crate::util::write_atomic(&dir.join("base/base.tlp"), &bytes)?;
            let (store, path) = extract::build_dir(&dir, false)?;
            summary(&store, &path)
        }
        Action::Report { files } => {
            let db = tlver::Db::open(crate::util::read_whole(dir.join("db.tlv"))?)?;
            let mut out = String::new();
            for (i, v) in db.versions().iter().enumerate() {
                let shipped = db.packages().iter().filter(|(_, p)| p.presence.present.has(i)).count();
                out += &format!("{} {} kernel {} files {shipped} id {}\n", v.year, v.release, v.kernel_date, v.id);
                let Some(r) = db.runs().get(i) else { continue };
                out += &format!(
                    "  settled {}, partial {}, failed {}, packages not run {}, other files not read {}\n",
                    r.settled,
                    r.partial.len(),
                    r.failed.len(),
                    r.unrun,
                    r.unread
                );
                if *files {
                    for (f, why) in r.partial.iter().chain(&r.failed) {
                        out +=
                            &format!("    {}: {why}\n", db.files().get(*f as usize).map_or("?", |p| p.file.as_str()));
                    }
                }
            }
            out
        }
        Action::Query { names, readers, loads } => {
            let start = std::time::Instant::now();
            let db = tlver::load(dir.parent().unwrap_or(&dir))?;
            let opened = start.elapsed();
            let years: Vec<String> = db.versions().iter().map(|v| v.year.to_string()).collect();
            const LABEL: usize = 32;
            let mut out = format!("{:<LABEL$} {}\n", "", years.join(" "));
            let cell = |p: &tlver::Presence, i| match p.at(i) {
                tlver::Avail::Yes => "  ok ",
                tlver::Avail::No => "  -- ",
                tlver::Avail::Unknown => "  ?  ",
            };
            for name in names {
                let row = |label: String, p: &tlver::Presence| {
                    let cells: String = (0..years.len()).map(|i| cell(p, i)).collect();
                    format!("{label:<LABEL$}{cells}\n")
                };
                if *readers || *loads {
                    let links = if *loads { db.loads(name) } else { db.readers(name) };
                    if links.is_empty() {
                        out += &format!("{name:<LABEL$} none recorded\n");
                    }
                    for l in links {
                        out += &row(format!("{name} {}", base(&l.provider.file)), &l.presence);
                    }
                    continue;
                }
                let found = providers(db.as_ref(), name);
                if found.is_empty() {
                    out += &format!("{name:<LABEL$} not in the data\n");
                }
                found.into_iter().for_each(|(label, p)| out += &row(label, &p));
            }
            out + &format!("opened in {:.1} ms, asked in {:.1} ms\n", ms(opened), ms(start.elapsed() - opened))
        }
    })
}

pub fn lookup(cfg: &crate::Config, names: &[String]) -> Result<Vec<crate::queries::query::Record>, String> {
    let dir = dir(cfg)?;
    let db = tlver::load(dir.parent().unwrap_or(&dir)).map_err(|e| e.to_string())?;
    let years: Vec<String> = db.versions().iter().map(|v| v.year.to_string()).collect();
    let row = |label: String, p: &tlver::Presence| {
        let mut r = crate::queries::query::Record::new();
        r.insert("use".into(), label.into());
        for (i, year) in years.iter().enumerate() {
            let cell = match p.at(i) {
                tlver::Avail::Yes => "ok",
                tlver::Avail::No => "no",
                tlver::Avail::Unknown => "?",
            };
            r.insert(year.clone(), cell.into());
        }
        r
    };
    let unknown = tlver::Presence::default();
    let mut rows = Vec::new();
    for name in names {
        let found = providers(db.as_ref(), name);
        if found.is_empty() {
            rows.push(row(name.clone(), &unknown)); // the data may only lack it
        }
        rows.extend(found.into_iter().map(|(label, p)| row(label, &p)));
    }
    Ok(rows)
}

/// What the database has under `name`: the package or class, also without its ending, and the files that define the
/// command.
fn providers(db: &dyn tlver::TlDb, name: &str) -> Vec<(String, tlver::Presence)> {
    let files = [name.to_string(), format!("{name}.sty"), format!("{name}.cls")];
    let packages = files.into_iter().filter_map(|f| db.package(&f).map(|p| (f, p.presence)));
    packages.chain(by_file(db.name(name)).into_iter().map(|(file, p)| (format!("{name} {}", base(file)), p))).collect()
}

fn by_file(facts: &[tlver::NameFact]) -> Vec<(&str, tlver::Presence)> {
    let mut by_file: Vec<(&str, tlver::Presence)> = Vec::new();
    for f in facts {
        match by_file.iter_mut().find(|(p, _)| *p == f.provider.file) {
            Some((_, p)) => {
                p.present = p.present.or(f.presence.present);
                p.known = p.known.or(f.presence.known);
            }
            None => by_file.push((&f.provider.file, f.presence)),
        }
    }
    by_file
}

fn base(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or_default()
}

fn ms(d: std::time::Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}

fn summary(store: &tlver::Store, path: &Path) -> String {
    let size = std::fs::metadata(path).map_or(0, |m| m.len());
    let years: Vec<String> = store.versions.iter().map(|v| v.year.to_string()).collect();
    format!(
        "{}: {} releases ({}), {} names, {} read names, {} loading files, {} files, {} KiB\n",
        path.display(),
        years.len(),
        years.join(" "),
        store.names.len(),
        store.reads.len(),
        store.loads.len(),
        store.packages.len(),
        size / 1024
    )
}

const MAX_PACK: u64 = 512 << 20;

pub(crate) fn get(url: &str) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    if !url.contains("://") {
        let mut bytes = Vec::new();
        std::io::Read::read_to_end(&mut crate::util::open_given(url.as_ref())?, &mut bytes)?;
        return Ok(bytes);
    }
    let out = std::process::Command::new("curl")
        .args([
            "-fsSL",
            "--globoff",
            "--proto",
            "=https,file",
            "--max-time",
            "300",
            "--max-filesize",
            &MAX_PACK.to_string(),
            "--",
            url,
        ])
        .output()?;
    if !out.status.success() {
        return Err(format!("{url}: {}", String::from_utf8_lossy(&out.stderr).trim()).into());
    }
    Ok(out.stdout)
}
