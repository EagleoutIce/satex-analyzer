//! Packages as a folder, `.zip` or `.tar`, unpacked once into the cache folder under the archive's hash. Every entry is
//! checked, so no archive writes outside its folder or fills the disk.

use crate::util::ends::{BATCH, Ends as _};
use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::path::{Path, PathBuf};

use crate::project::config::{Archive, Config};

#[derive(Debug, Clone)]
pub struct Package {
    pub root: PathBuf,
    pub roots: Vec<PathBuf>,
    pub batches: Vec<PathBuf>,
    pub dirs: Vec<PathBuf>,
}

impl Package {
    pub fn loadable(&self) -> Vec<String> {
        let style = |p: &&PathBuf| p.extension().is_some_and(|e| e == "dtx") || p.is_package_file();
        let names: BTreeSet<String> =
            self.roots.iter().filter(style).filter_map(|p| Some(p.file_stem()?.to_str()?.to_string())).collect();
        names.into_iter().collect()
    }
}

pub fn open(path: &Path, cfg: &Config) -> Result<Option<Package>, String> {
    let fail = |e: String| format!("{}: {e}", path.display());
    let root = if path.is_dir() {
        path.to_path_buf()
    } else {
        if crate::util::head(path, 512).ok().and_then(|head| Format::sniff(&head)).is_none() {
            return Ok(None);
        }
        let bytes = crate::util::read(path).map_err(|e| fail(e.to_string()))?;
        unpack(&bytes, cfg).map_err(fail)?
    };
    discover(&root, cfg).map(Some).map_err(fail)
}

pub fn settings(package: &Package) -> Vec<String> {
    let list = |paths: &[PathBuf]| {
        serde_json::to_string(&paths.iter().map(|p| p.to_string_lossy()).collect::<Vec<_>>()).unwrap_or_default()
    };
    let mut out = vec![format!("search_paths+={}", list(&package.dirs))];
    if !package.batches.is_empty() {
        out.push(format!("load.unpack+={}", list(&package.batches)));
    }
    out
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Compression {
    None,
    Gzip,
    Xz,
    Bzip2,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Format {
    Zip,
    Tar(Compression),
}

impl Format {
    fn sniff(bytes: &[u8]) -> Option<Format> {
        match bytes {
            [b'P', b'K', 3 | 5, 4 | 6, ..] => Some(Format::Zip),
            [0x1f, 0x8b, ..] => Some(Format::Tar(Compression::Gzip)),
            [0xfd, b'7', b'z', b'X', b'Z', 0, ..] => Some(Format::Tar(Compression::Xz)),
            [b'B', b'Z', b'h', ..] => Some(Format::Tar(Compression::Bzip2)),
            _ if bytes.get(257..262) == Some(b"ustar") => Some(Format::Tar(Compression::None)),
            _ => None,
        }
    }
}

struct Files<'a> {
    limits: &'a Archive,
    files: BTreeMap<PathBuf, Vec<u8>>,
    folders: BTreeSet<PathBuf>,
    size: u64,
}

const LONGEST_NAME: usize = 4096;

impl Files<'_> {
    fn path(name: &str) -> Result<Option<PathBuf>, String> {
        if name.len() > LONGEST_NAME {
            return Err(format!("an entry's name has {} bytes, past the {LONGEST_NAME} of a path", name.len()));
        }
        let name = name.replace('\\', "/");
        // On Windows a drive in any part starts a path of its own. It is refused everywhere, so an archive reads the
        // same on every system.
        let drive = |part: &str| matches!(part.as_bytes(), [letter, b':', ..] if letter.is_ascii_alphabetic());
        if name.starts_with('/') || name.contains('\0') || name.split('/').any(drive) {
            return Err(format!("entry `{name}` is an absolute path"));
        }
        let mut out = PathBuf::new();
        for part in name.split('/').filter(|p| !p.is_empty() && *p != ".") {
            if part == ".." {
                return Err(format!("entry `{name}` leaves the archive's folder"));
            }
            out.push(part);
        }
        Ok((!out.as_os_str().is_empty()).then_some(out))
    }

    fn fits(&self, name: &str, size: u64) -> Result<(), String> {
        let (max_file, max_size) = (self.limits.max_file.as_u64(), self.limits.max_size.as_u64());
        if size > max_file {
            return Err(format!("`{name}` has {size} bytes, past archive.max_file ({max_file})"));
        }
        if self.size + size > max_size {
            return Err(format!("it unpacks to more than archive.max_size ({max_size} bytes)"));
        }
        self.counted(1)
    }

    fn counted(&self, more: usize) -> Result<(), String> {
        match self.files.len() + self.folders.len() + more > self.limits.max_files {
            true => Err(format!("it holds more than archive.max_files ({}) files and folders", self.limits.max_files)),
            false => Ok(()),
        }
    }

    fn add(&mut self, name: &str, data: Vec<u8>) -> Result<(), String> {
        let Some(path) = Self::path(name)? else { return Ok(()) };
        self.fits(name, data.len() as u64)?;
        self.size += data.len() as u64;
        for folder in path.ancestors().skip(1).filter(|f| !f.as_os_str().is_empty()) {
            if !self.folders.insert(folder.to_path_buf()) {
                break;
            }
            self.counted(1)?;
        }
        self.files.insert(path, data);
        Ok(())
    }

    fn skip(name: &str) -> Result<(), String> {
        Self::path(name).map(|_| ())
    }
}

fn read<'a>(bytes: &[u8], limits: &'a Archive) -> Result<Files<'a>, String> {
    let mut found = Files { limits, files: BTreeMap::new(), folders: BTreeSet::new(), size: 0 };
    match Format::sniff(bytes).ok_or("not an archive")? {
        Format::Zip => unzip(bytes, &mut found)?,
        Format::Tar(compression) => untar(&decompress(compression, bytes, limits)?, &mut found)?,
    }
    Ok(found)
}

pub fn files(bytes: &[u8], limits: &Archive) -> Result<BTreeMap<PathBuf, Vec<u8>>, String> {
    Ok(read(bytes, limits)?.files)
}

/// Whether `bytes` are an archive or a packed file, by how they begin.
pub fn is_packed(bytes: &[u8]) -> bool {
    Format::sniff(bytes).is_some()
}

pub fn unpacked(bytes: &[u8], limits: &Archive) -> Result<Vec<u8>, String> {
    match Format::sniff(bytes) {
        Some(Format::Tar(compression)) => decompress(compression, bytes, limits),
        _ => Err("not compressed".into()),
    }
}

const MARKER: &str = ".satex-unpacked";

#[allow(clippy::disallowed_methods)] // only into a folder made anew
fn unpack(bytes: &[u8], cfg: &Config) -> Result<PathBuf, String> {
    Format::sniff(bytes).ok_or("not an archive")?;
    let base = cfg.cache.dir.clone().or_else(crate::caches::format::default_cache_dir);
    let store = base.ok_or("no cache folder to unpack into")?.join("archives");
    crate::util::private_dir(&store).map_err(|e| format!("{}: {e}", store.display()))?;
    let dir = store.join(&crate::util::digest::sha256(bytes)[..32]);
    let marker = dir.join(MARKER);
    if let Ok(done) = crate::util::read_to_string(&marker) {
        let mut counts = done.split_whitespace().filter_map(|n| n.parse::<u64>().ok());
        let (files, size) = (counts.next().unwrap_or(u64::MAX), counts.next().unwrap_or(u64::MAX));
        if files > cfg.archive.max_files as u64 || size > cfg.archive.max_size.as_u64() {
            return Err("it is larger than archive.max_files or archive.max_size allow".into());
        }
        return Ok(single(&dir));
    }
    let found = read(bytes, &cfg.archive)?;
    if found.files.is_empty() {
        return Err("it holds no files".into());
    }
    let part = crate::util::fresh_dir(&dir).map_err(|e| format!("{}: {e}", store.display()))?;
    let written = (|| -> std::io::Result<()> {
        for (path, data) in &found.files {
            let at = part.join(path);
            if let Some(parent) = at.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(&at, data)?;
            let mut mode = std::fs::metadata(&at)?.permissions();
            mode.set_readonly(true);
            std::fs::set_permissions(&at, mode)?;
        }
        std::fs::write(part.join(MARKER), format!("{} {}\n", found.files.len() + found.folders.len(), found.size))
    })();
    if let Err(e) = written {
        _ = std::fs::remove_dir_all(&part);
        return Err(format!("unpacking: {e}"));
    }
    if std::fs::rename(&part, &dir).is_err() {
        let filled = fill(&part, &dir, &found);
        _ = std::fs::remove_dir_all(&part);
        filled.map_err(|e| format!("{}: cannot be created: {e}", dir.display()))?;
    }
    Ok(single(&dir))
}

/// Adds to `dir` what it lacks, the marker last. Its own files stay, since another run may read them.
fn fill(part: &Path, dir: &Path, found: &Files) -> std::io::Result<()> {
    let marker = dir.join(MARKER);
    if marker.exists() {
        return Ok(());
    }
    for (path, data) in &found.files {
        let at = dir.join(path);
        let there = || crate::util::read_whole(&at).is_ok_and(|held| held == *data);
        if there() {
            continue;
        }
        if let Some(parent) = at.parent() {
            std::fs::create_dir_all(parent)?;
        }
        // another run may have moved it in meanwhile
        std::fs::rename(part.join(path), &at).or_else(|e| if there() { Ok(()) } else { Err(e) })?;
    }
    std::fs::rename(part.join(MARKER), &marker).or_else(|e| if marker.exists() { Ok(()) } else { Err(e) })
}

fn single(dir: &Path) -> PathBuf {
    let top: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.file_name().is_some_and(|n| n != MARKER))
        .collect();
    match top.as_slice() {
        [one] if one.is_dir() => one.clone(),
        _ => dir.to_path_buf(),
    }
}

/// `Err(None)`: it unpacks to more than `limit`.
fn inflated(data: &[u8], limit: usize) -> Result<(Vec<u8>, usize), Option<String>> {
    use miniz_oxide::{DataFormat, MZError, MZFlush, MZStatus, inflate::stream::InflateState};
    let mut state = InflateState::new_boxed(DataFormat::Raw);
    let (mut out, mut part, mut taken) = (Vec::new(), vec![0; 64 << 10], 0);
    loop {
        let step = miniz_oxide::inflate::stream::inflate(&mut state, &data[taken..], &mut part, MZFlush::None);
        taken += step.bytes_consumed;
        if out.len() + step.bytes_written > limit {
            return Err(None);
        }
        out.extend_from_slice(&part[..step.bytes_written]);
        match step.status {
            Ok(MZStatus::StreamEnd) => return Ok((out, taken)),
            Ok(_) if step.bytes_consumed + step.bytes_written > 0 => {}
            Ok(_) | Err(MZError::Buf) => return Err(Some("truncated gzip".into())),
            Err(e) => return Err(Some(format!("gzip: {e:?}"))),
        }
    }
}

fn decompress(compression: Compression, bytes: &[u8], limits: &Archive) -> Result<Vec<u8>, String> {
    let limit = limits.max_size.as_u64() as usize;
    let too_large = || format!("it unpacks to more than archive.max_size ({limit} bytes)");
    match compression {
        Compression::None => Ok(bytes.to_vec()),
        Compression::Gzip => {
            // tex.web § 2.2
            let (mut out, mut rest) = (Vec::new(), bytes);
            while !rest.is_empty() {
                let (mut at, flags) = (10, *rest.get(3).ok_or("truncated gzip")?);
                if !rest.starts_with(&[0x1f, 0x8b]) {
                    return Err("gzip: what follows its data is no gzip".into());
                }
                if flags & 4 != 0 {
                    at += 2 + le16(rest, 10)?;
                }
                for bit in [8, 16] {
                    if flags & bit != 0 {
                        at += rest.get(at..).and_then(|b| b.iter().position(|&c| c == 0)).ok_or("truncated gzip")? + 1;
                    }
                }
                if flags & 2 != 0 {
                    at += 2;
                }
                let body = rest.get(at..).ok_or("truncated gzip")?;
                let (part, taken) = inflated(body, limit - out.len()).map_err(|e| e.unwrap_or_else(too_large))?;
                out.extend(part);
                rest = body.get(taken + 8..).ok_or("truncated gzip")?;
                if rest.iter().all(|&b| b == 0) {
                    break;
                }
            }
            Ok(out)
        }
        Compression::Xz => crate::project::xz::unpack(bytes, limit).map_err(|e| e.unwrap_or_else(too_large)),
        Compression::Bzip2 => {
            let mut out = Vec::new();
            bzip2_rs::DecoderReader::new(bytes)
                .take(limit as u64 + 1)
                .read_to_end(&mut out)
                .map_err(|e| format!("bzip2: {e}"))?;
            match out.len() > limit {
                true => Err(too_large()),
                false => Ok(out),
            }
        }
    }
}

fn le16(b: &[u8], at: usize) -> Result<usize, String> {
    b.get(at..at + 2).map(|s| u16::from_le_bytes([s[0], s[1]]) as usize).ok_or_else(|| "truncated archive".into())
}

fn le32(b: &[u8], at: usize) -> Result<usize, String> {
    b.get(at..at + 4)
        .map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]) as usize)
        .ok_or_else(|| "truncated archive".into())
}

fn unzip(bytes: &[u8], out: &mut Files) -> Result<(), String> {
    let from = bytes.len().saturating_sub(22 + 65535);
    let end = bytes[from..]
        .windows(4)
        .rposition(|w| w == b"PK\x05\x06")
        .map(|at| from + at)
        .ok_or("no end of central directory: not a zip file")?;
    let (count, mut at) = (le16(bytes, end + 10)?, le32(bytes, end + 16)?);
    if count == 0xFFFF || at == 0xFFFF_FFFF {
        return Err("zip64 archives are not supported".into());
    }
    for _ in 0..count {
        if bytes.get(at..at + 4) != Some(b"PK\x01\x02") {
            return Err("damaged central directory".into());
        }
        let (flags, method) = (le16(bytes, at + 8)?, le16(bytes, at + 10)?);
        let (packed, size) = (le32(bytes, at + 20)?, le32(bytes, at + 24)?);
        let (name_len, extra, comment) = (le16(bytes, at + 28)?, le16(bytes, at + 30)?, le16(bytes, at + 32)?);
        let (mode, local) = (le32(bytes, at + 38)? >> 16, le32(bytes, at + 42)?);
        let unix = bytes.get(at + 5) == Some(&3);
        let name = String::from_utf8_lossy(bytes.get(at + 46..at + 46 + name_len).ok_or("truncated zip")?).into_owned();
        at += 46 + name_len + extra + comment;
        if name.ends_with('/') || (unix && matches!(mode & 0o170000, 0o120000 | 0o040000)) {
            Files::skip(&name)?;
            continue;
        }
        if flags & 1 != 0 {
            return Err(format!("`{name}` is encrypted"));
        }
        out.fits(&name, size as u64)?;
        if bytes.get(local..local + 4) != Some(b"PK\x03\x04") {
            return Err(format!("`{name}` has no local header"));
        }
        let start = local + 30 + le16(bytes, local + 26)? + le16(bytes, local + 28)?;
        let packed = bytes.get(start..start + packed).ok_or("truncated zip")?;
        let data = match method {
            0 => packed.to_vec(),
            8 => miniz_oxide::inflate::decompress_to_vec_with_limit(packed, size.max(1))
                .map_err(|e| format!("`{name}`: {:?}", e.status))?,
            other => return Err(format!("`{name}` is compressed by method {other}, which is not supported")),
        };
        if data.len() != size {
            return Err(format!("`{name}` is not as long as its header says"));
        }
        out.add(&name, data)?;
    }
    Ok(())
}

fn text(field: &[u8]) -> String {
    String::from_utf8_lossy(field.split(|&b| b == 0).next().unwrap_or_default()).into_owned()
}

fn pax(body: &[u8], key: &str) -> Option<String> {
    let text = String::from_utf8_lossy(body);
    text.lines().find_map(|line| line.split_once(' ')?.1.strip_prefix(key)?.strip_prefix('=').map(String::from))
}

fn untar(data: &[u8], out: &mut Files) -> Result<(), String> {
    let (mut at, mut long, mut spelled) = (0, None::<String>, None::<String>);
    while at + 512 <= data.len() {
        let head = &data[at..at + 512];
        if head.iter().all(|&b| b == 0) {
            break;
        }
        if head[124] & 0x80 != 0 {
            return Err("a tar entry with a size in binary is not supported".into());
        }
        let size = u64::from_str_radix(text(&head[124..136]).trim(), 8).map_err(|_| "damaged tar header")?;
        let flag = head[156];
        let prefix = text(&head[345..500]);
        let named = match head.get(257..262) == Some(b"ustar") && !prefix.is_empty() {
            true => format!("{prefix}/{}", text(&head[0..100])),
            false => text(&head[0..100]),
        };
        out.fits(&named, size)?;
        let body = data.get(at + 512..at + 512 + size as usize).ok_or("truncated tar")?;
        at += 512 + (size as usize).div_ceil(512) * 512;
        match flag {
            b'x' => spelled = pax(body, "path"),
            b'L' => long = Some(text(body)),
            b'g' | b'K' => {}
            _ => {
                let name = long.take().or(spelled.take()).unwrap_or(named);
                match flag {
                    b'0' | 0 | b'7' => out.add(&name, body.to_vec())?,
                    _ => Files::skip(&name)?,
                }
            }
        }
    }
    Ok(())
}

fn discover(root: &Path, cfg: &Config) -> Result<Package, String> {
    let walk = walkdir::WalkDir::new(root).max_depth(8).into_iter().filter_entry(|e| {
        let name = e.file_name().to_string_lossy();
        e.depth() == 0 || !(name.starts_with('.') || name == "__MACOSX")
    });
    let mut files: Vec<PathBuf> =
        walk.filter_map(|e| e.ok()).filter(|e| e.file_type().is_file()).map(|e| e.into_path()).collect();
    files.sort();
    let ext = |p: &Path| p.extension().and_then(|e| e.to_str()).unwrap_or_default().to_string();
    let batches: Vec<PathBuf> = files.iter().filter(|p| ext(p) == BATCH).cloned().collect();
    let written = crate::project::literate::unpacked(&batches, cfg);
    let stem = |p: &Path| p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let mut roots: Vec<PathBuf> = files
        .iter()
        .filter(|p| match ext(p).as_str() {
            "dtx" => true,
            _ if p.is_load_file() => !written.contains_key(&*p.file_name().unwrap_or_default().to_string_lossy()),
            _ => {
                cfg.load.may_be_source(p)
                    && crate::util::read_to_string(p).is_ok_and(|t| crate::plugins::discovery::is_document(&t))
            }
        })
        .cloned()
        .collect();
    let rank = |p: &PathBuf| {
        let kind = match ext(p).as_str() {
            "dtx" if batches.iter().any(|b| stem(b) == stem(p)) => 0,
            "dtx" => 1,
            _ if p.is_load_file() => 2,
            _ => 3,
        };
        (kind, p.strip_prefix(root).map_or(0, |r| r.components().count()))
    };
    roots.sort_by_key(rank);
    if roots.is_empty() && batches.is_empty() {
        return Err(
            "no package files (.dtx, .ins, .sty, .cls or a document) in it: -f takes a document or a package".into()
        );
    }
    roots.extend(batches.first().filter(|_| roots.is_empty()).cloned());
    let mut dirs: Vec<PathBuf> = files.iter().filter_map(|p| p.parent().map(Path::to_path_buf)).collect();
    dirs.insert(0, root.to_path_buf());
    dirs.sort_by_key(|d| d.components().count());
    dirs.dedup();
    Ok(Package { root: root.to_path_buf(), roots, batches, dirs })
}

#[cfg(test)]
mod broken_input {
    use super::*;

    #[test]
    fn no_archive_is_too_broken() {
        let limits = crate::project::config::Config::default().archive;
        let mut tar = vec![0u8; 1536];
        tar[..5].copy_from_slice(b"a.tex");
        tar[124..135].copy_from_slice(b"00000000002");
        tar[156] = b'x';
        tar[512..514].copy_from_slice(b"hi");
        let zip: Vec<u8> = [
            &b"PK\x03\x04\x14\0\0\0\0\0\0\0\0\0\0\0\0\0\x02\0\0\0\x02\0\0\0\x01\0\0\0ahi"[..],
            b"PK\x01\x02\x14\x03\x14\0\0\0\0\0\0\0\0\0\0\0\0\0\x02\0\0\0\x02\0\0\0\x01\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0a",
            b"PK\x05\x06\0\0\0\0\x01\0\x01\0\x2f\0\0\0\x21\0\0\0\0\0",
        ]
        .concat();
        let fresh = || Files { limits: &limits, files: BTreeMap::new(), folders: BTreeSet::new(), size: 0 };
        for bytes in crate::util::damaged(&zip) {
            let _ = unzip(&bytes, &mut fresh());
        }
        for bytes in crate::util::damaged(&tar[..600]) {
            let mut padded = bytes;
            padded.resize(1536, 0);
            let _ = untar(&padded, &mut fresh());
        }
    }
}
