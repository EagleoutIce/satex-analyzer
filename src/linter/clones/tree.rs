//! Copies between packages: the clone search of [`super`] over a whole TeX tree. Every file gives
//! the hashes of its token windows, thinned by winnowing (Schleimer, Wilkerson and Aiken,
//! SIGMOD 2003): of each `window` hashes in a row one is kept, so two files with
//! `seed + window - 1` equal tokens in a row always keep a common one. Files that share one are
//! read again and compared token by token with [`Search`]. The hashes only find candidates.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use regex::Regex;
use serde::{Deserialize, Serialize};

use super::{Bodies, CatcodeTable, EXPL, Kind, Lexer, Matches, NAME, Names, Pair, Search, Text, Unit, VALUE};
use crate::engine::tex::Catcode;
use crate::fixed::{HashMap, HashSet};
use crate::project::config::{Clones, PackageClones};
use crate::util::digest::{Digest, bytes_hash};

/// A file to read: its package, and whether only copies it takes part in are asked for.
#[derive(Clone, Debug)]
pub struct Source {
    pub path: PathBuf,
    pub package: String,
    pub subject: bool,
    /// The folder it was found in: one cache file each.
    pub root: usize,
}

/// What the cache keeps of a file.
#[derive(Clone, Default, Serialize, Deserialize)]
struct Print {
    size: u64,
    time: u64,
    bytes: u64,
    /// The digest of its tokens, and how many they are.
    tokens: u64,
    count: u32,
    /// Most of it is tables of data.
    table: bool,
    /// The sources a file docstrip wrote names in its head.
    sources: Vec<String>,
    /// The kept window hashes with the token each starts at, sorted.
    hashes: Vec<(u64, u32)>,
}

/// One place of a copy: an index into the sources, and its lines.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Place {
    pub source: usize,
    pub lines: (u32, u32),
    pub tokens: u32,
}

/// A file several packages hold.
pub struct Whole {
    pub sources: Vec<usize>,
    pub tokens: u32,
    /// Byte for byte, else equal but for comments and spaces.
    pub identical: bool,
}

/// What a copy changed of the first place.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Changes {
    pub names: u32,
    pub values: u32,
    /// Tokens only one of the two places has.
    pub tokens: u32,
    /// Tokens that are equal, with names renamed throughout.
    pub equal: u32,
}

/// A block and its copies, each compared with the first place.
pub struct Block {
    /// The first name the block defines, else its first command.
    pub name: String,
    pub first: Place,
    pub copies: Vec<(Place, Changes)>,
}

/// What two packages share: tokens, its part of the smaller package, and files and blocks.
pub struct Shared {
    pub packages: [String; 2],
    pub tokens: u32,
    pub share: f64,
    /// The part of the larger package.
    pub mutual: f64,
    pub files: usize,
    pub blocks: usize,
}

#[derive(Default)]
pub struct Found {
    pub files: usize,
    pub packages: usize,
    pub unreadable: Vec<PathBuf>,
    /// Files left out as tables, and docstrip sources left out for the files written from them.
    pub tables: usize,
    pub literate: usize,
    /// Windows that more than `partners` files hold, or one file more than `partners` times, so not
    /// every two places were compared.
    pub capped: usize,
    /// Tokens of each file, to say what part of it was copied.
    pub counts: Vec<u32>,
    pub whole: Vec<Whole>,
    pub blocks: Vec<Block>,
    pub shared: Vec<Shared>,
    pub families: Vec<(u32, Vec<String>)>,
}

/// `f` of each item on `jobs` threads, in order.
fn parallel<T: Sync, R: Send>(jobs: usize, items: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let next = AtomicUsize::new(0);
    let work = |_| {
        let mut done = Vec::new();
        while let Some((i, item)) = Some(next.fetch_add(1, Ordering::Relaxed)).and_then(|i| Some((i, items.get(i)?))) {
            done.push((i, f(item)));
        }
        done
    };
    let mut all: Vec<(usize, R)> =
        crate::util::spread((0..jobs.clamp(1, items.len().max(1))).collect(), work).into_iter().flatten().collect();
    all.sort_unstable_by_key(|(i, _)| *i);
    all.into_iter().map(|(_, r)| r).collect()
}

/// Reads files for the search: their units and names, one token each.
struct Reader<'a> {
    cfg: &'a PackageClones,
    pairs: Clones,
    definers: Regex,
    /// An expl3 function (`\cs_new:Npn`), and what switches its syntax on.
    expl: [Regex; 2],
}

impl<'a> Reader<'a> {
    fn new(cfg: &'a PackageClones) -> Result<Reader<'a>, String> {
        let pairs = Clones {
            seed: cfg.seed.max(2),
            similarity: cfg.similarity,
            min_tokens: cfg.min_tokens,
            partners: cfg.partners,
            ignore: Vec::new(),
            scope: crate::project::config::CloneScope::Both,
            ..Clones::default()
        };
        let definers = Regex::new(&format!("^(?:{})$", cfg.definers)).map_err(|e| format!("clones.definers: {e}"))?;
        let expl = [r"\\[a-z]+_[a-z_]+:[a-zA-Z]*", r"\\(ExplSyntaxOn|ProvidesExpl)"];
        let expl = expl.map(|r| Regex::new(r).expect("a fixed expression"));
        Ok(Reader { cfg, pairs, definers, expl })
    }

    fn units(&self, bytes: &[u8]) -> (Vec<Unit>, Names) {
        // a file that is not UTF-8 is Latin-1: each byte a character
        let body = std::str::from_utf8(bytes)
            .map_or_else(|_| bytes.iter().map(|&b| char::from(b)).collect(), str::to_string)
            .replace("\r\n", "\n")
            .replace('\r', "\n");
        let mut cats = CatcodeTable::latex();
        cats.set('@', Catcode::Letter);
        // a part the package loads with the syntax on does not say so itself
        if self.expl[0].is_match(&body) && !self.expl[1].is_match(&body) {
            EXPL.iter().for_each(|&(c, on, _)| cats.set(c, on));
        }
        let mut lexer = Lexer { packages: true, ..Lexer::new(&self.pairs) };
        lexer.file(0, &Text::new(body), cats, &Bodies::default(), |_| true);
        let (mut units, names) = (lexer.out, lexer.names);
        let mut own: HashSet<u32> = HashSet::default();
        units.iter_mut().for_each(|u| u.toks = u32::from(u.kind != Kind::Cut));
        own.extend(self.defined(&units, &names).map(|u| u.exact));
        for unit in units.iter_mut().filter(|u| u.kind == Kind::Cs && own.contains(&u.exact)) {
            unit.norm = NAME;
        }
        (units, names)
    }

    /// The names that follow a command which defines them.
    fn defined<'u>(&'u self, units: &'u [Unit], names: &'u Names) -> impl Iterator<Item = Unit> + 'u {
        let mut known: HashMap<u32, bool> = HashMap::default();
        let mut defines = move |id: u32| *known.entry(id).or_insert_with(|| self.definers.is_match(names.text(id)));
        (units.iter().enumerate()).filter(move |(_, u)| u.kind == Kind::Cs && defines(u.exact)).filter_map(|(i, _)| {
            let name = units[i + 1..].iter().find(|u| u.kind != Kind::Open && names.text(u.exact) != "*")?;
            (name.kind == Kind::Cs && name.delta == 0).then_some(*name)
        })
    }

    fn print(&self, bytes: &[u8]) -> Print {
        let (units, names) = self.units(bytes);
        let texts: Vec<u64> = names.list.iter().map(|n| bytes_hash(n.as_bytes())).collect();
        let exact = |u: &Unit| if u.kind == Kind::Cut { 0 } else { texts[u.exact as usize - 1] };
        let mut all = Digest::new();
        units.iter().filter(|u| u.kind != Kind::Cut).for_each(|u| all.word(exact(u)));
        let table = self.tables(&units);
        let mut hashes = Vec::new();
        // as written, and with the file's own names blanked
        for blank in [false, true] {
            let word = |u: &Unit| match u.kind {
                Kind::Value => 1,
                _ if blank && u.norm == NAME => 2,
                _ => exact(u),
            };
            self.winnow(&units, word, &mut hashes);
        }
        hashes.retain(|&(_, at)| !table[at as usize / STRETCH]);
        hashes.sort_unstable();
        hashes.dedup();
        let head: String = String::from_utf8_lossy(&bytes[..bytes.len().min(4096)]).into_owned();
        let sources = match head.contains("docstrip") {
            true => (head.lines())
                .filter_map(|l| l.strip_prefix("%%")?.split_whitespace().next())
                .filter(|w| w.ends_with(".dtx"))
                .map(str::to_string)
                .collect(),
            false => Vec::new(),
        };
        Print {
            bytes: bytes_hash(bytes),
            tokens: all.0,
            count: units.iter().map(|u| u.toks).sum(),
            table: 2 * table.iter().filter(|t| **t).count() > table.len(),
            sources,
            hashes,
            ..Print::default()
        }
    }

    /// Per [`STRETCH`] of units, whether it is a table: its windows have few different shapes. One
    /// command with other values each time is a table, and at half the share so is one shape with
    /// other names each time, as a list of characters and their commands.
    fn tables(&self, units: &[Unit]) -> Vec<bool> {
        let (k, least) = (self.pairs.seed, self.cfg.min_variety);
        let shapes = |part: &[Unit], named: bool| {
            let word = |u: &Unit| match u.kind {
                Kind::Mark => u64::from(u.exact),
                Kind::Cs if named => u64::from(u.exact),
                _ => 0,
            };
            let mix = |h: u64, u: &Unit| mixed(h, word(u) << 4 | u.kind as u64);
            part.windows(k).map(|w| w.iter().fold(0, mix)).collect::<HashSet<u64>>().len() as f64
        };
        (0..units.len().div_ceil(STRETCH))
            .map(|i| {
                let part = &units[i * STRETCH..units.len().min((i + 1) * STRETCH + k - 1)];
                let all = least * part.windows(k).len() as f64;
                shapes(part, true) < all || shapes(part, false) < all / 2.0
            })
            .collect()
    }

    /// The smallest hash of every `window` in a row, the last of equal ones.
    fn winnow(&self, units: &[Unit], word: impl Fn(&Unit) -> u64, out: &mut Vec<(u64, u32)>) {
        let (k, w) = (self.pairs.seed, self.cfg.window.max(1));
        let mut from = 0;
        for run in units.split(|u| u.kind == Kind::Cut) {
            let words: Vec<u64> = run.iter().map(&word).collect();
            let hashes: Vec<u64> = words.windows(k).map(|x| x.iter().fold(0, |h, &x| mixed(h, x))).collect();
            let mut kept = None;
            for i in 0..(hashes.len() + 1).saturating_sub(w.min(hashes.len())) {
                let end = (i + w).min(hashes.len());
                let least = match kept {
                    Some(at) if at >= i && hashes[end - 1] > hashes[at] => at,
                    Some(at) if at >= i => end - 1,
                    _ => (i..end).rev().min_by_key(|&j| hashes[j]).unwrap_or(i),
                };
                if kept != Some(least) && least < hashes.len() {
                    out.push((hashes[least], (from + least) as u32));
                    kept = Some(least);
                }
            }
            from += run.len() + 1;
        }
    }
}

fn mixed(hash: u64, word: u64) -> u64 {
    (hash ^ word).wrapping_mul(0x9e37_79b9_7f4a_7c15).rotate_left(29)
}

/// Units whose shapes are counted together.
const STRETCH: usize = 256;

/// The prints of the files, from the cache where path, size and time are as they were.
fn prints(
    sources: &[Source],
    reader: &Reader,
    jobs: usize,
    cache: Option<&Path>,
) -> Result<Vec<Option<Print>>, String> {
    type Kept = (String, BTreeMap<String, Print>);
    let cfg = reader.cfg;
    let key = format!("{} {} {} {} {}", env!("SATEX_SOURCE_ID"), cfg.seed, cfg.window, cfg.min_variety, cfg.definers);
    let roots: BTreeSet<usize> = sources.iter().map(|s| s.root).collect();
    let mut out: Vec<Option<Print>> = vec![None; sources.len()];
    for root in roots {
        let of: Vec<usize> = (0..sources.len()).filter(|&i| sources[i].root == root).collect();
        // the folder all its files are in names the cache file
        let folder = of
            .iter()
            .map(|&i| sources[i].path.clone())
            .reduce(|a, b| a.components().zip(b.components()).take_while(|(x, y)| x == y).map(|(x, _)| x).collect());
        let name = folder.map_or(0, |f| bytes_hash(f.as_os_str().as_encoded_bytes()));
        let file = cache.map(|dir| dir.join(format!("{name:016x}.bin")));
        let kept = file.as_ref().and_then(|f| std::fs::read(f).ok());
        let mut kept = kept.and_then(|b| postcard::from_bytes::<Kept>(&b).ok()).filter(|k| k.0 == key);
        let mut kept = kept.take().map(|k| k.1).unwrap_or_default();
        let before = kept.len();
        let old: Vec<(usize, Option<Print>)> =
            of.iter().map(|&i| (i, kept.remove(&*sources[i].path.to_string_lossy()))).collect();
        let fresh = AtomicUsize::new(0);
        let read = parallel(jobs, &old, |(i, old)| {
            let path = &sources[*i].path;
            let stat = std::fs::metadata(path).ok()?;
            let time = stat.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
            let time = time.map_or(0, |t| t.as_nanos() as u64);
            if let Some(old) = old.as_ref().filter(|o| o.size == stat.len() && o.time == time && time != 0) {
                return Some(old.clone());
            }
            fresh.fetch_add(1, Ordering::Relaxed);
            Some(Print { size: stat.len(), time, ..reader.print(&std::fs::read(path).ok()?) })
        });
        drop(old);
        let changed = fresh.into_inner() > 0 || before != of.len();
        let mut keep = BTreeMap::new();
        for (&i, print) in of.iter().zip(read) {
            if let Some(print) = print.as_ref().filter(|_| changed && file.is_some()) {
                keep.insert(sources[i].path.to_string_lossy().into_owned(), print.clone());
            }
            out[i] = print;
        }
        // a cache that cannot be written only reads the files again next time
        if let Some(file) = file.filter(|_| changed)
            && let Ok(bytes) = postcard::to_allocvec(&(&key, keep))
        {
            let next = file.with_extension(format!("{}.tmp", std::process::id()));
            let _ = std::fs::create_dir_all(file.parent().unwrap_or(Path::new(".")))
                .and_then(|()| std::fs::write(&next, bytes))
                .and_then(|()| std::fs::rename(&next, &file));
        }
    }
    Ok(out)
}

/// A pair of places in two files, in units, and what changed.
struct Copy {
    files: [usize; 2],
    places: [(u32, u32); 2],
    lines: [(u32, u32); 2],
    changes: Changes,
    name: String,
}

/// Two files' units one after the other, the second's from `offset`, and the tokens before each.
struct Both {
    units: Vec<Unit>,
    toks: Vec<u32>,
    offset: u32,
}

impl Both {
    fn new(first: &[Unit]) -> Both {
        let mut both = Both { units: Vec::new(), toks: vec![0], offset: 0 };
        both.second(first);
        both.offset = first.len() as u32;
        both
    }

    /// Puts a file after the first, in place of the one before.
    fn second(&mut self, units: &[Unit]) {
        self.units.truncate(self.offset as usize);
        self.toks.truncate(self.offset as usize + 1);
        self.units.extend_from_slice(units);
        for unit in units {
            self.toks.push(self.toks[self.toks.len() - 1] + unit.toks);
        }
    }
}

/// The copies between two files, and the windows with too many places to compare all.
fn compare(
    files: [usize; 2],
    both: &mut Both,
    hashes: [&[(u64, u32)]; 2],
    names: &Names,
    reader: &Reader,
) -> (Vec<Copy>, Vec<u64>) {
    let offset = both.offset;
    let (mut seeds, mut capped) = (Vec::new(), Vec::new());
    // each window of the file with fewer, looked up in the other
    let swap = hashes[1].len() < hashes[0].len();
    let [few, many] = if swap { [hashes[1], hashes[0]] } else { hashes };
    let mut rest = many;
    for here in few.chunk_by(|a, b| a.0 == b.0) {
        rest = &rest[rest.partition_point(|h| h.0 < here[0].0)..];
        let there = &rest[..rest.iter().take_while(|h| h.0 == here[0].0).count()];
        if there.is_empty() {
            continue;
        }
        let (a, b) = if swap { (there, here) } else { (here, there) };
        let most = reader.pairs.partners;
        seeds.extend(a.iter().flat_map(|&(_, p)| b.iter().take(most).map(move |&(_, q)| (p, offset + q))));
        capped.extend((b.len() > most).then_some(here[0].0));
    }
    let stream = both.units.as_slice();
    let in_option = super::in_options(stream, names);
    let search = Search { u: stream, names, cfg: &reader.pairs, toks: std::mem::take(&mut both.toks), in_option };
    seeds.sort_unstable();
    let mut found = Matches::default();
    seeds.iter().for_each(|&(p, q)| search.extend(&mut found, p, q));
    found.out.sort_unstable();
    let mut blocks: Vec<(Pair, Changes)> = Vec::new();
    let mut open = search.chains(&found.out);
    while let Some(pair) = open.pop() {
        let (from, to) = pair.a();
        if ((to - from) as usize) < reader.cfg.min_tokens {
            continue;
        }
        let Some(block) = search.trim(&pair) else { continue };
        let (a, b) = block.a();
        // what the balanced block leaves on both sides may hold another
        open.extend([part(&pair, from, a), part(&pair, b, to)].into_iter().flatten());
        if let Some(changes) = changes(&search, &block, reader.cfg)
            && !varied_too_little(stream, &block, reader)
        {
            blocks.push((block, changes));
        }
    }
    // the largest first, each place in one copy
    blocks.sort_by_key(|(p, c)| (std::cmp::Reverse(c.equal), p.a(), p.b()));
    let mut taken: Vec<[(u32, u32); 2]> = Vec::new();
    blocks.retain(|(p, _)| {
        let apart = |x: (u32, u32), y: (u32, u32)| x.1 <= y.0 || y.1 <= x.0;
        let free = taken.iter().all(|t| apart(t[0], p.a()) && apart(t[1], p.b()));
        taken.extend(free.then(|| [p.a(), p.b()]));
        free
    });
    let lines = |(from, to): (u32, u32)| (stream[from as usize].start.line, stream[to as usize - 1].end.line);
    let copies = blocks.into_iter().map(|(p, changes)| {
        let (a, b) = (p.a(), p.b());
        let here = &stream[a.0 as usize..a.1 as usize];
        let name = reader.defined(here, names).next().or_else(|| here.iter().find(|u| u.kind == Kind::Cs).copied());
        let name = name.map_or("", |u| names.text(u.exact));
        Copy {
            files,
            places: [a, (b.0 - offset, b.1 - offset)],
            lines: [lines(a), lines(b)],
            changes,
            name: name.to_string(),
        }
    });
    let copies = copies.collect();
    both.toks = search.toks;
    (copies, capped)
}

/// The part of a pair whose first place is in `from..to`.
fn part(pair: &Pair, from: u32, to: u32) -> Option<Pair> {
    let cut = |&(a, b, len): &(u32, u32, u32)| {
        let (lo, hi) = (a.max(from), (a + len).min(to));
        (lo < hi).then(|| (lo, b + lo - a, hi - lo))
    };
    let segs: Vec<_> = pair.segs.iter().filter_map(cut).collect();
    (!segs.is_empty()).then_some(Pair { segs })
}

/// Whether most of a block is a table, judged on the block alone.
fn varied_too_little(stream: &[Unit], block: &Pair, reader: &Reader) -> bool {
    let (from, to) = block.a();
    let tables = reader.tables(&stream[from as usize..to as usize]);
    2 * tables.iter().filter(|t| **t).count() > tables.len()
}

/// What differs between a pair's places, or nothing when too much does. A renamed name is equal
/// from its second time on, where it is renamed as before: one use alone shows no renaming.
fn changes(search: &Search, pair: &Pair, cfg: &PackageClones) -> Option<Changes> {
    let mut out = Changes::default();
    let mut renamed: HashMap<u32, u32> = HashMap::default();
    // braces and marks agree in any two lists, so only commands and values are weighed
    let (mut differ, mut words) = (0, 0);
    for &(a, b, len) in &pair.segs {
        for (x, y) in (a..a + len).zip(b..) {
            let (x, y) = (search.u[x as usize], search.u[y as usize]);
            words += u32::from(matches!(x.kind, Kind::Cs | Kind::Value));
            if x.exact == y.exact {
                out.equal += 1;
            } else if x.norm == VALUE {
                (out.values, differ) = (out.values + 1, differ + 1);
            } else {
                match renamed.insert(x.exact, y.exact) {
                    Some(to) if to == y.exact => out.equal += 1,
                    before => (out.names, differ) = (out.names + u32::from(before.is_none()), differ + 1),
                }
            }
        }
    }
    let ((a0, a1), (b0, b1)) = (pair.a(), pair.b());
    out.tokens = (a1 - a0) + (b1 - b0) - 2 * pair.matched();
    let long = (a1 - a0).max(b1 - b0);
    (out.equal as usize >= cfg.min_tokens
        && f64::from(differ) <= cfg.max_changed * f64::from(words)
        && f64::from(pair.matched()) >= cfg.similarity * f64::from(long))
    .then_some(out)
}

/// The copies among `sources`. With `cache` the files' hashes are kept in that folder.
pub fn search(sources: &[Source], cfg: &PackageClones, cache: Option<&Path>) -> Result<Found, String> {
    let reader = Reader::new(cfg)?;
    let cores = std::thread::available_parallelism().map_or(1, usize::from);
    let jobs = if cfg.jobs == 0 { (cores / 2).max(1) } else { cfg.jobs };
    let prints = prints(sources, &reader, jobs, cache)?;
    let package = |i: usize| sources[i].package.as_str();
    let mut found = Found {
        files: prints.iter().flatten().count(),
        packages: sources.iter().map(|s| &s.package).collect::<BTreeSet<_>>().len(),
        unreadable: sources.iter().zip(&prints).filter(|(_, p)| p.is_none()).map(|(s, _)| s.path.clone()).collect(),
        counts: prints.iter().map(|p| p.as_ref().map_or(0, |p| p.count)).collect(),
        ..Found::default()
    };
    // docstrip wrote files of the same package from these: each copy shows once, in the written file
    let written: HashSet<(&str, &str)> = (prints.iter().enumerate())
        .flat_map(|(i, p)| p.iter().flat_map(move |p| p.sources.iter().map(move |s| (package(i), s.as_str()))))
        .collect();
    let mut totals: BTreeMap<&str, u32> = BTreeMap::new();
    // files with the same tokens are read once: the first stands for the others
    let mut same: BTreeMap<(u64, u32), Vec<usize>> = BTreeMap::new();
    for (i, print) in prints.iter().enumerate() {
        let Some(print) = print else { continue };
        let name = sources[i].path.file_name().and_then(|n| n.to_str()).unwrap_or_default();
        if written.contains(&(package(i), name)) {
            found.literate += 1;
        } else if print.table {
            found.tables += 1;
        } else {
            *totals.entry(package(i)).or_default() += print.count;
            same.entry((print.tokens, print.count)).or_default().push(i);
        }
    }
    let mut groups: Vec<Vec<usize>> = same.into_values().collect();
    groups.retain(|g| prints[g[0]].as_ref().is_some_and(|p| p.count as usize >= cfg.min_tokens));
    groups.sort_unstable();
    let owners: Vec<BTreeSet<&str>> = groups.iter().map(|g| g.iter().map(|&i| package(i)).collect()).collect();
    let print = |g: usize| prints[groups[g][0]].as_ref().expect("grouped by its print");
    let subject: Vec<bool> = groups.iter().map(|g| g.iter().any(|&i| sources[i].subject)).collect();
    for (g, owners) in groups.iter().zip(&owners) {
        if (owners.len() > 1 || (cfg.within && g.len() > 1)) && g.iter().any(|&i| sources[i].subject) {
            let bytes: BTreeSet<u64> = g.iter().flat_map(|&i| &prints[i]).map(|p| p.bytes).collect();
            let tokens = found.counts[g[0]];
            found.whole.push(Whole { sources: g.clone(), tokens, identical: bytes.len() == 1 });
        }
    }

    // the files that hold each window, in turn
    let asked: HashSet<u64> =
        (0..groups.len()).filter(|&g| subject[g]).flat_map(|g| print(g).hashes.iter().map(|h| h.0)).collect();
    let mut index: Vec<(u64, u32)> = (0..groups.len())
        .flat_map(|g| print(g).hashes.iter().map(move |h| (h.0, g as u32)))
        .filter(|h| asked.contains(&h.0))
        .collect();
    drop(asked);
    index.sort_unstable();
    index.dedup();
    let allowed = |a: usize, b: usize| cfg.within || owners[a].len() > 1 || owners[a] != owners[b];
    let mut pairs: Vec<(u32, u32)> = Vec::new();
    let mut capped: HashSet<u64> = HashSet::default();
    let mut tidy = 1 << 24;
    for run in index.chunk_by(|a, b| a.0 == b.0).filter(|r| r.len() > 1) {
        let mut over = false;
        for (i, &(_, a)) in run.iter().enumerate().filter(|(_, r)| subject[r.1 as usize]) {
            // a later file, or an earlier one that does not ask itself
            let others = run[i + 1..].iter().chain(run[..i].iter().filter(|r| !subject[r.1 as usize]));
            let mut others = others.map(|r| r.1).filter(|&b| allowed(a as usize, b as usize));
            pairs.extend(others.by_ref().take(cfg.partners).map(|b| (a.min(b), a.max(b))));
            over |= others.next().is_some();
        }
        capped.extend(over.then_some(run[0].0));
        if pairs.len() > tidy {
            pairs.sort_unstable();
            pairs.dedup();
            tidy = (2 * pairs.len()).max(1 << 24);
        }
    }
    drop(index);
    pairs.sort_unstable();
    pairs.dedup();

    let needed: BTreeSet<u32> = pairs.iter().flat_map(|p| [p.0, p.1]).collect();
    let needed: Vec<u32> = needed.into_iter().collect();
    let read = parallel(jobs, &needed, |&g| {
        std::fs::read(&sources[groups[g as usize][0]].path).ok().map(|b| reader.units(&b))
    });
    let mut names = Names::default();
    let mut units: HashMap<u32, Vec<Unit>> = HashMap::default();
    for (&g, read) in needed.iter().zip(read) {
        let Some((mut file, own)) = read else { continue };
        let ids: Vec<u32> = own.list.iter().map(|n| names.id(n)).collect();
        for unit in file.iter_mut().filter(|u| u.kind != Kind::Cut) {
            unit.exact = ids[unit.exact as usize - 1];
            if !matches!(unit.norm, VALUE | NAME) {
                unit.norm = unit.exact;
            }
        }
        units.insert(g, file);
    }
    let of_first: Vec<&[(u32, u32)]> = pairs.chunk_by(|x, y| x.0 == y.0).collect();
    let compared = parallel(jobs, &of_first, |pairs| {
        let hashes = |g: u32| print(g as usize).hashes.as_slice();
        let first = pairs[0].0;
        let Some(mut both) = units.get(&first).map(|u| Both::new(u)) else { return Vec::new() };
        let second = |&(a, b): &(u32, u32)| {
            both.second(units.get(&b)?);
            Some(compare([a as usize, b as usize], &mut both, [a, b].map(hashes), &names, &reader))
        };
        pairs.iter().filter_map(second).collect()
    });
    drop(units);
    let mut copies = Vec::new();
    for (here, over) in compared.into_iter().flatten() {
        copies.extend(here);
        capped.extend(over);
    }
    found.capped = capped.len();
    (found.shared, found.families) = shared(&groups, &found, &copies, &totals, sources, cfg);
    found.blocks = blocks(copies, &groups, sources, cfg);
    found.whole.sort_by_key(|w| (std::cmp::Reverse(w.tokens as usize * (w.sources.len() - 1)), w.sources.clone()));
    Ok(found)
}

/// How much each two packages share, largest first, and the families.
#[allow(clippy::type_complexity)]
fn shared(
    groups: &[Vec<usize>],
    found: &Found,
    copies: &[Copy],
    totals: &BTreeMap<&str, u32>,
    sources: &[Source],
    cfg: &PackageClones,
) -> (Vec<Shared>, Vec<(u32, Vec<String>)>) {
    /// The copied parts of both packages' files, and the files and blocks they are.
    #[derive(Default)]
    struct Parts([Vec<(usize, u32, u32)>; 2], usize, usize);
    let package = |i: usize| sources[i].package.as_str();
    let mut both: BTreeMap<(&str, &str), Parts> = BTreeMap::new();
    let mut add = |(i, a): (usize, (u32, u32)), (j, b): (usize, (u32, u32)), whole: bool| {
        if package(i) == package(j) || !(sources[i].subject || sources[j].subject) {
            return;
        }
        let ((i, a), (j, b)) = if package(i) < package(j) { ((i, a), (j, b)) } else { ((j, b), (i, a)) };
        let entry = both.entry((package(i), package(j))).or_default();
        entry.0[0].push((i, a.0, a.1));
        entry.0[1].push((j, b.0, b.1));
        *(if whole { &mut entry.1 } else { &mut entry.2 }) += 1;
    };
    for whole in &found.whole {
        for (n, &i) in whole.sources.iter().enumerate() {
            whole.sources[n + 1..].iter().for_each(|&j| add((i, (0, whole.tokens)), (j, (0, whole.tokens)), true));
        }
    }
    for copy in copies {
        for &i in &groups[copy.files[0]] {
            groups[copy.files[1]].iter().for_each(|&j| add((i, copy.places[0]), (j, copy.places[1]), false));
        }
    }
    let covered = |mut parts: Vec<(usize, u32, u32)>| {
        parts.sort_unstable();
        let (mut sum, mut last) = (0, (usize::MAX, 0));
        for (file, from, to) in parts {
            let from = if last.0 == file { from.max(last.1) } else { from };
            sum += to.saturating_sub(from);
            last = (file, if last.0 == file { to.max(last.1) } else { to });
        }
        sum
    };
    let mut out: Vec<Shared> = both
        .into_iter()
        .map(|((a, b), Parts([x, y], files, blocks))| {
            let tokens = covered(x).min(covered(y));
            let total = [a, b].map(|p| f64::from(totals.get(p).copied().unwrap_or(0).max(1)));
            let part = |of: f64| (f64::from(tokens) / of).min(1.0);
            let (share, mutual) = (part(total[0].min(total[1])), part(total[0].max(total[1])));
            Shared { packages: [a.into(), b.into()], tokens, share, mutual, files, blocks }
        })
        .collect();
    out.sort_by(|x, y| y.tokens.cmp(&x.tokens).then_with(|| x.packages.cmp(&y.packages)));
    // the largest pairs first: each that joins two families adds what it copied
    let mut family: BTreeMap<&str, usize> = BTreeMap::new();
    let mut families: Vec<(u32, Vec<String>)> = Vec::new();
    for pair in out.iter().filter(|p| p.mutual >= cfg.family_share) {
        let [a, b] = [&pair.packages[0], &pair.packages[1]].map(|p| {
            *family.entry(p).or_insert_with(|| {
                families.push((0, vec![p.clone()]));
                families.len() - 1
            })
        });
        if a != b {
            let (tokens, members) = std::mem::take(&mut families[b]);
            family.values_mut().filter(|f| **f == b).for_each(|f| *f = a);
            families[a].0 += tokens + pair.tokens;
            families[a].1.extend(members);
        }
    }
    families.retain(|f| f.1.len() > 1);
    families.iter_mut().for_each(|f| f.1.sort_unstable());
    families.sort_by(|x, y| y.0.cmp(&x.0).then_with(|| x.1.cmp(&y.1)));
    (out, families)
}

/// The copies grouped by place: the largest, and every other copy of about the same place.
fn blocks(mut copies: Vec<Copy>, groups: &[Vec<usize>], sources: &[Source], cfg: &PackageClones) -> Vec<Block> {
    copies.sort_by_key(|c| (std::cmp::Reverse(c.changes.equal), c.files, c.places));
    let mut at: HashMap<usize, Vec<(usize, usize)>> = HashMap::default();
    for (i, copy) in copies.iter().enumerate() {
        (0..2).for_each(|side| at.entry(copy.files[side]).or_default().push((i, side)));
    }
    let alike = |x: (u32, u32), y: (u32, u32)| {
        let common = x.1.min(y.1).saturating_sub(x.0.max(y.0));
        10 * common >= 9 * (x.1 - x.0).max(y.1 - y.0)
    };
    let mut used = vec![false; copies.len()];
    let mut out = Vec::new();
    for i in 0..copies.len() {
        if used[i] {
            continue;
        }
        let (file, place) = (copies[i].files[0], copies[i].places[0]);
        let mut members: Vec<(usize, (u32, u32))> = vec![(file, place)];
        // of the equal files the first whose package is not the copy's
        let source = groups[file]
            .iter()
            .copied()
            .find(|s| groups[copies[i].files[1]].iter().any(|&o| sources[o].package != sources[*s].package));
        let mut block = Block {
            name: copies[i].name.clone(),
            first: Place {
                source: source.unwrap_or(groups[file][0]),
                lines: copies[i].lines[0],
                tokens: place.1 - place.0,
            },
            copies: Vec::new(),
        };
        for &(j, side) in &at[&file] {
            let copy = &copies[j];
            if used[j] || !alike(copy.places[side], place) {
                continue;
            }
            used[j] = true;
            let (other, (from, to)) = (copy.files[1 - side], copy.places[1 - side]);
            members.push((other, (from, to)));
            // every file that is the same as the one read
            for &source in &groups[other] {
                if cfg.within || sources[source].package != sources[block.first.source].package {
                    let place = Place { source, lines: copy.lines[1 - side], tokens: to - from };
                    block.copies.push((place, copy.changes));
                }
            }
        }
        // copies between two of the others say nothing new
        for &(file, place) in &members[1..] {
            for &(j, side) in &at[&file] {
                let (other, there) = (copies[j].files[1 - side], copies[j].places[1 - side]);
                if !used[j]
                    && alike(copies[j].places[side], place)
                    && members.iter().any(|m| m.0 == other && alike(m.1, there))
                {
                    used[j] = true;
                }
            }
        }
        if !block.copies.is_empty() {
            out.push(block);
        }
    }
    out
}
