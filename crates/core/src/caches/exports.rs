//! What installed packages define and load, read off their text: proposals for `load.expect` that a run confirms.

use crate::project::config::Limits;
use crate::util::ends::{CLS, Ends as _, LOADED, STY, class_file, package_file};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::fixed::{HashMap, HashSet};

const VERSION: u32 = 19;

#[derive(Serialize, Deserialize, Default)]
pub struct Exports {
    version: u32,
    stamps: std::sync::Arc<Vec<crate::caches::distribution::TreeStamp>>,
    definers: Vec<String>,
    pub files: Vec<String>,
    defines: HashMap<String, Vec<u32>>,
    /// The files of `defines` that define a name only inside a group or in code run later. Such a file is not where the
    /// name comes from if another defines it outside.
    inner: HashMap<String, Vec<u32>>,
    mentions: HashMap<String, Vec<u32>>,
    /// Names the code files a package reads give to a command, which may make them only later (a `\let` inside a
    /// picture). Never an export: only a run shows whether they are made.
    later: HashMap<String, Vec<u32>>,
    loads: Vec<Vec<u32>>,
    always: Vec<Vec<u32>>,
    takes: HashMap<String, Vec<(u32, String)>>,
    #[serde(skip)]
    under: HashMap<String, Vec<(u32, String)>>,
    wholes: HashMap<u32, String>,
    #[serde(skip)]
    replaced: HashMap<u32, Vec<String>>,
    #[serde(skip)]
    widths: std::sync::OnceLock<Vec<(u32, bool)>>,
    #[serde(skip)]
    alternatives: HashMap<String, Vec<u32>>,
    #[serde(skip)]
    also: HashMap<String, Vec<u32>>,
    #[serde(skip)]
    loaded_by: std::sync::OnceLock<Vec<Vec<u32>>>,
    #[serde(skip)]
    load_counts: std::sync::OnceLock<Vec<usize>>,
    #[serde(skip)]
    position: std::sync::OnceLock<HashMap<String, u32>>,
}

/// A definer that also defines prefixed names (`\newenvironment{x}` defines `\x` and `\endx`) is listed again as
/// `newenvironment end`.
pub fn written(
    defs: &crate::fixed::Chunked<crate::analysis::facts::Definition>,
    interner: &crate::engine::tex::Interner,
    path: impl Fn(crate::engine::tex::FileId) -> Option<String>,
) -> Vec<String> {
    type Lines = HashMap<u32, HashSet<(String, String)>>;
    let mut named: HashMap<crate::engine::tex::FileId, Lines> = HashMap::default();
    let mut seen: HashMap<String, (u32, u32)> = HashMap::default();
    let mut prefixes: HashMap<(String, String), u32> = HashMap::default();
    for def in defs {
        let file = def.span.file;
        let pairs = named.entry(file).or_insert_with(|| {
            let text = path(file).and_then(|p| crate::util::read_to_string(p).ok()).unwrap_or_default();
            let (tokens, names) = tokenize(&text);
            let mut lines = Lines::default();
            for (at, cmd, name) in pairs(&tokens, &names) {
                lines.entry(tokens[at].span.line).or_default().insert((names.name(cmd).into(), name));
            }
            lines
        });
        if pairs.is_empty() {
            continue;
        }
        let (by, name) = (interner.name(def.by).to_string(), interner.name(def.name));
        if name.contains(' ') {
            continue;
        }
        let here = pairs.get(&def.span.line);
        let next = here.is_some_and(|pairs| pairs.contains(&(by.clone(), name.to_string())));
        let given = here.into_iter().flatten().filter(|(cmd, _)| *cmd == by);
        for (_, word) in given.filter(|(_, w)| !next && name.len() > w.len() && name.ends_with(w.as_str())) {
            *prefixes.entry((by.clone(), name[..name.len() - word.len()].to_string())).or_default() += 1;
        }
        let count = seen.entry(by).or_default();
        count.0 += u32::from(next);
        count.1 += 1;
    }
    let mut out: Vec<String> =
        seen.iter().filter(|(_, (next, all))| *next > 0 && 2 * next >= *all).map(|(by, _)| by.clone()).collect();
    let prefixed = prefixes.into_iter().filter(|((by, _), n)| out.contains(by) && 2 * n >= seen[by].0);
    out.extend(prefixed.map(|((by, prefix), _)| format!("{by} {prefix}")).collect::<Vec<_>>());
    out.sort();
    out
}

/// `text` as a package file's categories tokenize it: LaTeX's with `@` a letter, and expl3's
/// between `\ExplSyntaxOn` (or `\ProvidesExpl...`) and `\ExplSyntaxOff` (l3kernel's interface3).
fn tokenize(text: &str) -> (Vec<crate::engine::tex::Token>, crate::engine::tex::Interner) {
    use crate::engine::tex::{Catcode, CatcodeTable, Tok};
    let (mut latex, mut expl) = (CatcodeTable::latex(), CatcodeTable::latex());
    latex.set('@', Catcode::Letter);
    for (c, cat) in [('@', Catcode::Letter), ('_', Catcode::Letter), (':', Catcode::Letter), ('~', Catcode::Space)]
        .into_iter()
        .chain([' ', '\t', '\r'].map(|c| (c, Catcode::Ignored)))
    {
        expl.set(c, cat);
    }
    let (mut names, mut mouth) = (crate::engine::tex::Interner::default(), crate::engine::tex::Mouth::new(text, 0));
    let (mut tokens, mut on) = (Vec::new(), false);
    while let Some(t) = mouth.next(if on { &expl } else { &latex }, &mut names) {
        if let Tok::Cs(cs) = t.tok {
            let name = names.name(cs);
            on = (on || name == "ExplSyntaxOn" || name.starts_with("ProvidesExpl")) && name != "ExplSyntaxOff";
        }
        tokens.push(t);
    }
    (tokens, names)
}

fn pairs<'a>(
    tokens: &'a [crate::engine::tex::Token],
    names: &'a crate::engine::tex::Interner,
) -> impl Iterator<Item = (usize, crate::engine::tex::Sym, String)> + 'a {
    use crate::engine::tex::{Catcode, Tok};
    tokens.iter().enumerate().filter_map(|(i, t)| {
        let Tok::Cs(cmd) = t.tok else { return None };
        let blank = |t: &crate::engine::tex::Token| matches!(t.tok, Tok::Chr('*', _) | Tok::Chr(_, Catcode::Space));
        let mut k = i + 1;
        let skip = |k: &mut usize| {
            while tokens.get(*k).is_some_and(blank) {
                *k += 1
            }
        };
        skip(&mut k);
        let braced = tokens.get(k).is_some_and(|t| matches!(t.tok, Tok::Chr(_, Catcode::Begin)));
        if braced {
            k += 1;
            skip(&mut k);
        }
        match tokens.get(k)?.tok {
            Tok::Cs(name) => {
                let name = names.name(name);
                (!name.contains(|c: char| c.is_control() || c == '\u{fffd}')).then(|| (i, cmd, name.to_string()))
            }
            Tok::Chr(_, Catcode::Letter | Catcode::Other) if braced => {
                let word = letters(tokens[k..].iter());
                let end = k + word.chars().count();
                matches!(tokens.get(end)?.tok, Tok::Chr(_, Catcode::End)).then_some((i, cmd, word))
            }
            _ => None,
        }
    })
}

pub fn definers(analysis: &crate::analysis::machine::Analysis, extra: &[String]) -> Vec<String> {
    let path = |file: crate::engine::tex::FileId| {
        (!analysis.project_file(file)).then(|| analysis.files.get(usize::from(file)).map(|f| f.path.clone())).flatten()
    };
    let mut out = written(&analysis.facts.defs, &analysis.interner, path);
    out.extend(analysis.format.iter().flat_map(|f| f.definers.iter().cloned()));
    out.extend(extra.iter().map(|d| d.trim_start_matches('\\').to_string()));
    out.sort();
    out.dedup();
    out
}

impl Exports {
    fn stored(roots: &[PathBuf], dir: &Path, definers: &[String]) -> PathBuf {
        // What a build reads out of a package is its own: an older one's answer is not taken.
        let mut joined = crate::caches::format::cache_key().to_string();
        roots.iter().for_each(|r| _ = write!(joined, "\0{}", r.display()));
        definers.iter().for_each(|d| _ = write!(joined, "\0{d}"));
        dir.join(format!("exports-v{VERSION}-{:08x}.postcard", crate::caches::format::digest(joined.as_bytes())))
    }

    /// Whether no index is stored and no file it would read holds `name`, which then is in no index. A search of the
    /// bytes costs a small part of what the index does.
    pub fn nowhere(roots: &[PathBuf], cache: Option<&Path>, definers: &[String], limits: &Limits, name: &str) -> bool {
        if name.is_empty() || cache.is_some_and(|dir| Self::stored(roots, dir, definers).is_file()) {
            return false;
        }
        // `\newenvironment{x}` defines `\endx`, which no file need hold.
        let prefixes = definers.iter().filter_map(|d| d.split_once(' ')).filter_map(|(_, p)| name.strip_prefix(p));
        let words: Vec<String> = prefixes.chain([name]).map(regex::escape).collect();
        let Ok(words) = regex::bytes::Regex::new(&words.join("|")) else { return false };
        let ends = [package_file(""), class_file(""), ".code.tex".into()];
        let files: Vec<(String, PathBuf)> =
            ends.iter().flat_map(|end| crate::caches::distribution::files_with(roots, end)).collect();
        let found = std::sync::atomic::AtomicBool::new(false);
        crate::util::parallel(limits.workers(READERS), &files, |(_, path)| {
            use std::sync::atomic::Ordering::Relaxed;
            if !found.load(Relaxed) && crate::util::read(path).is_ok_and(|bytes| words.is_match(&bytes)) {
                found.store(true, Relaxed);
            }
        });
        !found.into_inner()
    }

    pub fn of(roots: &[PathBuf], cache: Option<&Path>, definers: &[String], limits: &Limits) -> Exports {
        let stamps = crate::caches::distribution::stamps_for(roots, cache);
        let file = cache.map(|dir| Self::stored(roots, dir, definers));
        if let Some(cached) = file
            .as_ref()
            .and_then(|f| super::kept::<Exports>(f))
            .filter(|e| e.version == VERSION && e.stamps == stamps && e.definers == definers)
        {
            file.iter().for_each(|f| crate::caches::format::touch(f));
            return cached;
        }
        let mut exports = Exports { version: VERSION, stamps, definers: definers.to_vec(), ..Exports::default() };
        let mut found: Vec<(String, PathBuf)> = crate::caches::distribution::files_with(roots, &package_file(""));
        found.extend(crate::caches::distribution::files_with(roots, &class_file("")));
        let code = crate::caches::distribution::files_with(roots, ".code.tex");
        let library =
            |(name, _): &&(String, PathBuf)| name.starts_with("tikzlibrary") || name.starts_with("pgflibrary");
        found.extend(code.iter().filter(library).cloned());
        let position: HashMap<String, u32> =
            found.iter().enumerate().map(|(i, (name, _))| (name.clone(), i as u32)).collect();
        let code: HashMap<String, PathBuf> = code.into_iter().collect();
        let definers: HashSet<&str> = definers.iter().map(String::as_str).collect();
        let encoding = crate::engine::source::encoding();
        let read = crate::util::parallel(limits.workers(READERS), &found, |(name, path)| {
            crate::engine::source::with(encoding, || FileNames::read(name, path, &code, &definers))
        });
        for (i, ((name, _), names)) in found.iter().zip(read).enumerate() {
            exports.files.push(name.clone());
            let FileNames { defined, inner, mentioned, later, loaded } = names.unwrap_or_default();
            for (into, names) in [
                (&mut exports.defines, defined),
                (&mut exports.inner, inner),
                (&mut exports.mentions, mentioned),
                (&mut exports.later, later),
            ] {
                for name in names {
                    let files = into.entry(name).or_default();
                    if files.last() != Some(&(i as u32)) {
                        files.push(i as u32);
                    }
                }
            }
            let at = |always: bool| {
                loaded.iter().filter(move |(_, firm)| *firm || !always).filter_map(|(l, _)| position.get(l).copied())
            };
            exports.loads.push(at(false).collect());
            exports.always.push(at(true).collect());
        }
        let mut families: HashMap<String, (u32, bool)> = HashMap::default();
        for (name, path) in crate::caches::distribution::fonts_with(roots, ".otf") {
            if !name.to_ascii_lowercase().contains("math") {
                continue;
            }
            let Some((family, regular)) = crate::util::read(&path).ok().as_deref().and_then(otf_math_family) else {
                continue;
            };
            if families.get(&family).is_some_and(|&(_, r)| r || !regular) {
                continue;
            }
            families.insert(family, (exports.files.len() as u32, regular));
            exports.files.push(name);
            exports.loads.push(Vec::new());
            exports.always.push(Vec::new());
        }
        for (family, (i, _)) in families {
            exports.defines.insert(format!("mathfont:{family}"), vec![i]);
        }
        exports.wholes = exports.parts(&exports.always);
        if let Some(file) = file {
            super::keep(&file, &exports);
        }
        exports
    }

    pub fn declared(&self, kind: &str) -> Vec<(String, Vec<String>)> {
        let prefix = format!("{kind}:");
        self.defines
            .iter()
            .filter_map(|(n, fs)| {
                Some((
                    n.strip_prefix(&prefix)?.to_string(),
                    fs.iter().map(|&f| self.files[f as usize].clone()).collect(),
                ))
            })
            .collect()
    }

    pub fn providers(&self, names: &[String]) -> Vec<(String, usize)> {
        let wanted: Vec<HashSet<u32>> = names
            .iter()
            .map(|n| self.defines.get(n).map(|f| f.iter().copied().collect()).unwrap_or_default())
            .collect();
        const MOST_CANDIDATES: usize = 4096;
        let candidates = closure(self.loaded_by(), wanted.iter().flatten().copied().collect(), MOST_CANDIDATES);
        let mut out: Vec<(String, usize, bool, usize)> = candidates
            .into_iter()
            .filter_map(|c| {
                let reach = self.reach(c);
                let covered = wanted.iter().filter(|w| w.iter().any(|f| reach.contains(f))).count();
                let name = &self.files[c as usize];
                (covered > 0).then(|| (name.clone(), covered, name.is_class_file(), reach.len()))
            })
            .collect();
        out.sort_by(|a, b| b.1.cmp(&a.1).then(b.2.cmp(&a.2)).then(a.3.cmp(&b.3)).then(a.0.cmp(&b.0)));
        out.into_iter().map(|(name, covered, ..)| (name, covered)).collect()
    }

    pub fn most_loaded(&self, n: usize) -> Vec<String> {
        let count = self.load_counts();
        let mut order: Vec<usize> = (0..self.files.len()).filter(|&i| self.files[i].is_package_file()).collect();
        order.sort_by(|&a, &b| count[b].cmp(&count[a]).then(self.files[a].cmp(&self.files[b])));
        order.into_iter().take(n).map(|i| self.files[i].without_sty().to_string()).collect()
    }

    fn load_counts(&self) -> &[usize] {
        self.load_counts.get_or_init(|| {
            let mut count = vec![0usize; self.files.len()];
            for to in &self.loads {
                for &t in to {
                    count[t as usize] += 1;
                }
            }
            count
        })
    }

    pub fn load_count(&self, file: &str) -> usize {
        self.position().get(file).map_or(0, |&i| self.load_counts()[i as usize])
    }

    pub fn fame(&self, name: &str) -> usize {
        let count = self.load_counts();
        self.definers_of(name).map(|f| count[f as usize]).max().unwrap_or(0)
    }

    fn definers_of(&self, name: &str) -> impl Iterator<Item = u32> + '_ {
        let all = self.defines.get(name).map_or(&[][..], Vec::as_slice);
        let inner = self.inner.get(name).map_or(&[][..], Vec::as_slice);
        let inner = if inner.len() < all.len() { inner } else { &[] };
        all.iter().copied().filter(move |f| !inner.contains(f))
    }

    pub fn provider(&self, name: &str) -> Option<String> {
        self.packages_defining(name).first().map(package_file)
    }

    /// The packages that define `name`, the most used first.
    pub fn packages_defining(&self, name: &str) -> Vec<String> {
        let packages = self.definers_of(name).filter(|&f| self.package(f));
        let mut ranked: Vec<_> =
            packages.map(|f| (std::cmp::Reverse(self.users(f)), &self.files[f as usize])).collect();
        ranked.sort();
        ranked.dedup();
        ranked.into_iter().map(|(_, f)| f.without_sty().to_string()).collect()
    }

    /// The names a document can write that a package or class defines.
    pub fn written_names(&self) -> impl Iterator<Item = &str> {
        let loads = |f: &u32| self.files[*f as usize].is_class_file() || self.package(*f);
        self.defines.iter().filter(move |(n, files)| writable(n) && files.iter().any(loads)).map(|(n, _)| n.as_str())
    }

    pub fn candidates(&self, name: &str) -> Vec<String> {
        let Some(files) = self.defines.get(name) else { return Vec::new() };
        let sty = |f: &u32| self.package(*f);
        let definers: Vec<u32> = files.iter().copied().filter(sty).collect();
        let mut all = definers.clone();
        all.extend(definers.iter().flat_map(|&f| self.loaded_by()[f as usize].iter().copied()).filter(sty));
        all.extend(self.alternatives.get(name).into_iter().flatten().copied());
        all.sort_unstable();
        all.dedup();
        let mut ranked: Vec<_> =
            all.into_iter().map(|f| (std::cmp::Reverse(self.users(f)), &self.files[f as usize])).collect();
        ranked.sort();
        ranked.into_iter().map(|(_, f)| f.clone()).collect()
    }

    pub fn proposed(&self, name: &str, pick: Option<&str>) -> Vec<String> {
        let Some(files) = self.mentions.get(name) else { return Vec::new() };
        let floor = pick.and_then(|p| self.position().get(&package_file(p))).map_or(0, |&f| self.users(f));
        let mut ranked: Vec<_> = (files.iter().copied())
            .filter(|&f| self.package(f))
            .map(|f| (std::cmp::Reverse(self.users(f)), &self.files[f as usize]))
            .filter(|(users, _)| users.0 > floor)
            .collect();
        ranked.sort();
        ranked.into_iter().map(|(_, f)| f.without_sty().to_string()).collect()
    }

    /// Packages whose code files name `name` without defining it, the most used first.
    pub fn later(&self, name: &str) -> Vec<String> {
        let files = self.later.get(name).map_or(&[][..], Vec::as_slice);
        let mut ranked: Vec<_> = (files.iter().copied())
            .filter(|&f| self.package(f))
            .map(|f| (std::cmp::Reverse(self.users(f)), &self.files[f as usize]))
            .collect();
        ranked.sort();
        ranked.into_iter().map(|(_, f)| f.without_sty().to_string()).collect()
    }

    pub fn whole(&self, package: &str) -> Option<&str> {
        let own = self.position().get(&package_file(package))?;
        self.wholes.get(own).map(|f| f.without_sty())
    }

    fn parts(&self, firm: &[Vec<u32>]) -> HashMap<u32, String> {
        const FAR: usize = 4;
        let count = self.load_counts();
        let mut pairs: HashMap<u32, (Vec<u32>, HashSet<u32>)> = HashMap::default();
        for (whole, parts) in firm.iter().enumerate() {
            let far = |&&part: &&u32| part as usize != whole && count[whole] >= FAR * count[part as usize];
            for &part in parts.iter().filter(far).filter(|&&p| self.package(p) && self.package(whole as u32)) {
                let users = || (Vec::new(), closure(self.loaded_by(), vec![part], usize::MAX));
                pairs.entry(part).or_insert_with(users).0.push(whole as u32);
            }
        }
        let mut inside: HashSet<(u32, u32)> = HashSet::default();
        for files in self.defines.values().filter(|files| files.len() > 1) {
            for part in files {
                let Some((wholes, users)) = pairs.get(part) else { continue };
                let old = |f: u32| self.files[f as usize].is_package_file() && !self.package(f);
                let mut again = wholes.iter().filter(|w| files.contains(w)).peekable();
                if again.peek().is_some() && files.iter().all(|&f| users.contains(&f) || old(f)) {
                    inside.extend(again.map(|w| (*part, *w)));
                }
            }
        }
        let mut out: HashMap<u32, (usize, std::cmp::Reverse<&String>)> = HashMap::default();
        for (part, whole) in inside {
            let this = (count[whole as usize], std::cmp::Reverse(&self.files[whole as usize]));
            let best = out.entry(part).or_insert(this);
            *best = (*best).max(this);
        }
        out.into_iter().map(|(part, (_, whole))| (part, whole.0.clone())).collect()
    }

    pub fn wider(&self, package: &str, name: &str) -> Vec<String> {
        let Some(&own) = self.position().get(&package_file(package)) else { return Vec::new() };
        if let Some(shipped) = self.replaced.get(&own) {
            return shipped.iter().map(|f| f.without_sty().to_string()).collect();
        }
        let widths = self.widths();
        if widths[own as usize].1 {
            return Vec::new();
        }
        let definers = self.defines.get(name).into_iter().flatten().copied();
        let mut fits: Vec<u32> = definers
            .filter(|&f| f != own && self.package(f))
            .filter(|&f| !self.loads[f as usize].contains(&own))
            .filter(|&f| widths[f as usize].0 > widths[own as usize].0)
            .collect();
        for (_, files) in self.defines.iter().filter(|(n, files)| files.contains(&own) && writable(n)) {
            if fits.is_empty() {
                break;
            }
            fits.retain(|f| files.contains(f));
        }
        if fits.is_empty() {
            return Vec::new();
        }
        let reached: HashSet<u32> =
            fits.iter().chain([&own]).flat_map(|&g| self.reach(g).into_iter().filter(move |&f| f != g)).collect();
        let mut out: Vec<(std::cmp::Reverse<usize>, &String)> = (fits.into_iter())
            .filter(|f| !reached.contains(f))
            .map(|f| (std::cmp::Reverse(self.users(f)), &self.files[f as usize]))
            .collect();
        out.sort();
        out.into_iter().map(|(_, f)| f.without_sty().to_string()).collect()
    }

    fn widths(&self) -> &[(u32, bool)] {
        self.widths.get_or_init(|| {
            let mut widths = vec![(0, false); self.files.len()];
            for (_, files) in self.defines.iter().filter(|(n, _)| writable(n)) {
                for &f in files {
                    let (names, alone) = &mut widths[f as usize];
                    *names += 1;
                    *alone |= files.len() == 1;
                }
            }
            widths
        })
    }

    /// ltpkgrollback keeps old releases as `⟨package⟩-⟨date⟩.sty`, which are not to be loaded by name.
    fn package(&self, file: u32) -> bool {
        let Some(name) = self.files[file as usize].package_stem() else { return false };
        let dated = name.len().checked_sub("-2017-06-25".len()).and_then(|at| name.split_at_checked(at));
        !dated.is_some_and(|(of, date)| {
            let parts: Vec<&str> = date.split('-').collect();
            matches!(parts[..], ["", y, m, d] if [(y, 4), (m, 2), (d, 2)]
                .iter()
                .all(|(t, n)| t.len() == *n && t.bytes().all(|b| b.is_ascii_digit())))
                && self.position().contains_key(&package_file(of))
        })
    }

    pub fn users_of(&self, file: &str) -> usize {
        self.position().get(file).map_or(0, |&f| self.users(f))
    }

    fn users(&self, file: u32) -> usize {
        closure(self.loaded_by(), vec![file], usize::MAX).len()
    }

    fn position(&self) -> &HashMap<String, u32> {
        self.position.get_or_init(|| self.files.iter().enumerate().map(|(i, f)| (f.clone(), i as u32)).collect())
    }

    fn loaded_by(&self) -> &[Vec<u32>] {
        self.loaded_by.get_or_init(|| {
            let mut by = vec![Vec::new(); self.files.len()];
            for (from, to) in self.loads.iter().enumerate() {
                to.iter().for_each(|&t| by[t as usize].push(from as u32));
            }
            by
        })
    }

    pub fn names(&self, alternatives: usize) -> Vec<(String, String)> {
        let mut out: Vec<(String, String)> = (self.defines.iter())
            .filter(|(name, _)| !name.contains(['@', '_']))
            .flat_map(|(name, files)| {
                let library = || {
                    let own = |f: &&String| f.ends_with(".code.tex") || f.ends_with(".otf");
                    files.iter().map(|&f| &self.files[f as usize]).find(own).cloned()
                };
                let class = files.iter().any(|f| self.package(*f)).then(|| self.class_for(name)).flatten();
                let class = class.map(class_file);
                let package = || self.package_for(name).map(package_file);
                let first = class.clone().or_else(package).or_else(library);
                let others: Vec<String> = self
                    .candidates(name)
                    .into_iter()
                    .filter(|c| Some(c) != first.as_ref() && class.is_none())
                    .take(alternatives)
                    .collect();
                let inner = self.inner.get(name).map_or(&[][..], Vec::as_slice);
                let loads = |f: &u32| self.files[*f as usize].is_class_file() || self.package(*f);
                let also = files.iter().filter(|f| writable(name) && !inner.contains(*f) && loads(f));
                let also: Vec<String> =
                    also.map(|&f| self.files[f as usize].clone()).filter(|f| Some(f) != first.as_ref()).collect();
                let first = first.into_iter().map(|f| (name.clone(), f));
                let others = others.into_iter().map(|f| (format!("+{name}"), f));
                first.chain(others).chain(also.into_iter().map(|f| (format!("={name}"), f))).collect::<Vec<_>>()
            })
            .collect();
        out.sort();
        out
    }

    /// The index of [`Exports::names`], one file a line: `file#n#whole#replacements#always<TAB>name<TAB>name…`, `n` how
    /// many load it. After a name, `#om` gives its arguments (`#` none, no `#` unknown), `+name` another provider,
    /// `=name` another defining file.
    pub fn of_names(text: &str) -> Exports {
        let mut exports = Exports { version: VERSION, ..Exports::default() };
        let (mut counts, mut always) = (Vec::new(), Vec::new());
        for line in text.lines() {
            let mut fields = line.split('\t');
            let Some(file) = fields.next() else { continue };
            let i = exports.files.len() as u32;
            let mut fields_of = file.split('#');
            let file = fields_of.next().unwrap_or_default();
            counts.push(fields_of.next().and_then(|n| n.parse().ok()).unwrap_or(0));
            if let Some(whole) = fields_of.next().filter(|w| !w.is_empty()) {
                exports.wholes.insert(i, whole.to_string());
            }
            if let Some(wider) = fields_of.next().filter(|w| !w.is_empty()) {
                exports.replaced.insert(i, wider.split(',').map(str::to_string).collect());
            }
            always.push(fields_of.next().unwrap_or_default());
            exports.files.push(file.to_string());
            exports.loads.push(Vec::new());
            for name in fields.filter(|n| !n.is_empty()) {
                if let Some(name) = name.strip_prefix('+') {
                    exports.alternatives.entry(name.to_string()).or_default().push(i);
                    continue;
                }
                if let Some((name, args)) = name.strip_prefix('~').and_then(|n| n.split_once('#')) {
                    exports.under.entry(name.to_string()).or_default().push((i, args.to_string()));
                    continue;
                }
                let also = name.strip_prefix('=').filter(|n| n.starts_with(|c: char| c.is_ascii_alphabetic()));
                let name = also.unwrap_or(name);
                let (name, args) = name.split_once('#').map_or((name, None), |(n, a)| (n, Some(a)));
                match also {
                    Some(_) => exports.also.entry(name.to_string()).or_default().push(i),
                    None => drop(exports.defines.insert(name.to_string(), vec![i])),
                }
                if let Some(args) = args {
                    exports.takes.entry(name.to_string()).or_default().push((i, args.to_string()));
                }
            }
        }
        let at = |f: &str| exports.position().get(f).copied();
        exports.always = always.iter().map(|files| files.split(',').filter_map(at).collect()).collect();
        exports.load_counts = counts.into();
        exports
    }

    pub fn named(&self, keep: impl Fn(&str) -> bool, pair: bool) -> Vec<String> {
        (self.defines.keys())
            .filter(|n| keep(n) && (!pair || self.defines.contains_key(&format!("end{n}"))))
            .cloned()
            .collect()
    }

    pub fn of_part(text: &str, files: &[String], names: &[String]) -> Exports {
        let mut starts = vec![0];
        starts.extend(text.match_indices('\n').map(|(i, _)| i + 1));
        let line = |i: usize| text[starts[i]..].lines().next().unwrap_or_default();
        let head = |i: usize| line(i).split('\t').next().unwrap_or_default();
        let at: HashMap<&str, usize> =
            (0..starts.len()).map(|i| (head(i).split('#').next().unwrap_or_default(), i)).collect();
        let lists = |i: usize, part: usize| head(i).split('#').nth(part).unwrap_or_default().split(',');
        let mut taken: std::collections::BTreeSet<usize> = Default::default();
        for name in names.iter().filter(|n| !n.is_empty()) {
            let ends = |i: usize| text[i..].starts_with(['\t', '#', '\n', '\r']) || i == text.len();
            let found = text.match_indices(name.as_str()).map(|(i, _)| i);
            for i in found.filter(|&i| text[..i].ends_with(['\t', '=', '+']) && ends(i + name.len())) {
                let of = starts.partition_point(|&s| s <= i) - 1;
                taken.insert(of);
                taken.extend(lists(of, 2).chain(lists(of, 3)).filter_map(|f| at.get(f)));
            }
        }
        let mut queue: Vec<usize> = files.iter().filter_map(|f| at.get(f.as_str()).copied()).collect();
        let mut brought: HashSet<usize> = HashSet::default();
        while let Some(i) = queue.pop() {
            if brought.insert(i) {
                queue.extend(lists(i, 4).filter_map(|f| at.get(f).copied()));
            }
        }
        taken.extend(brought);
        let lines: Vec<&str> = taken.into_iter().map(line).collect();
        Exports::of_names(&lines.join("\n"))
    }

    /// `None` means not known, which is not "takes none".
    pub fn arguments(&self, name: &str, package: &str) -> Option<&str> {
        let own = LOADED.iter().find_map(|ext| self.position().get(&format!("{package}.{ext}")).copied());
        let under = self.under.get(name).and_then(|u| u.iter().find(|(f, _)| Some(*f) == own));
        if let Some((_, args)) = under {
            return Some(args);
        }
        let known = self.takes.get(name)?;
        let reach = own.map(|f| self.brings(f)).unwrap_or_default();
        let of = known.iter().find(|(f, _)| Some(*f) == own).or_else(|| known.iter().find(|(f, _)| reach.contains(f)));
        let first = self.defines.get(name).filter(|_| self.definers.is_empty()).and_then(|f| f.first());
        let itself = self.also.get(name).zip(own).is_some_and(|(also, f)| also.contains(&f));
        let only = || known.iter().find(|(f, _)| Some(f) == first && !itself);
        of.or_else(only).map(|(_, args)| args.as_str())
    }

    pub fn brought(&self, files: &[String], keep: impl Fn(&str) -> bool, pair: bool) -> Vec<Brought> {
        let reach: Vec<(&str, HashSet<u32>)> = (files.iter())
            .filter_map(|f| Some((f.rsplit_once('.')?.0, self.brings(*self.position().get(f)?))))
            .collect();
        if reach.is_empty() {
            return Vec::new();
        }
        let none: &[u32] = &[];
        let of = |name: &str| -> Option<Brought> {
            let at = |map: &HashMap<String, Vec<u32>>| map.get(name).map_or(none, Vec::as_slice).to_vec();
            let inner = at(&self.inner);
            let mut by = at(&self.defines);
            by.extend(at(&self.also));
            by.retain(|f| !inner.contains(f));
            by.retain(|f| reach.iter().any(|(_, r)| r.contains(f)));
            let from = by.iter().find_map(|f| reach.iter().find(|(_, r)| r.contains(f)))?.0.to_string();
            let takes = |f: &u32| self.takes.get(name)?.iter().find(|(d, _)| d == f).map(|(_, args)| args);
            let args = takes(&by[0]).filter(|args| by.iter().all(|f| takes(f) == Some(*args)));
            Some(Brought { name: name.to_string(), package: from, args: args.cloned() })
        };
        let names = self.defines.keys().chain(self.also.keys().filter(|n| !self.defines.contains_key(*n)));
        let mut out: Vec<Brought> =
            names.filter(|n| keep(n) && (!pair || self.defined(&format!("end{n}")))).filter_map(|n| of(n)).collect();
        out.sort_by(|a, b| a.name.cmp(&b.name));
        out
    }

    pub fn called(&self, files: &[String], keep: impl Fn(&str) -> bool) -> Vec<Brought> {
        let at: Vec<(&str, u32)> =
            files.iter().filter_map(|f| Some((f.rsplit_once('.')?.0, *self.position().get(f)?))).collect();
        let reach: Vec<(&str, HashSet<u32>)> = at.iter().map(|(stem, f)| (*stem, self.brings(*f))).collect();
        let mut out = self.brought(files, &keep, false);
        let mut had: HashSet<String> = out.iter().map(|b| b.name.clone()).collect();
        for (name, by) in [&self.inner, &self.alternatives].into_iter().flatten() {
            let by = reach.iter().find(|(_, r)| by.iter().any(|f| r.contains(f)));
            if let Some((stem, _)) = by.filter(|_| keep(name) && !had.contains(name)) {
                had.insert(name.clone());
                out.push(Brought { name: name.clone(), package: stem.to_string(), args: None });
            }
        }
        for (name, says) in self.under.iter().filter(|(n, _)| keep(n) && !had.contains(*n)) {
            let said = at.iter().find_map(|(stem, f)| Some((stem, &says.iter().find(|(g, _)| g == f)?.1)));
            out.extend(said.map(|(stem, args)| Brought {
                name: name.clone(),
                package: stem.to_string(),
                args: Some(args.clone()),
            }));
        }
        out.sort_by(|a, b| a.name.cmp(&b.name));
        out
    }

    pub fn arguments_in(&self, name: &str, file: &str) -> Option<&str> {
        let file = self.position().get(file)?;
        self.takes.get(name)?.iter().find(|(f, _)| f == file).map(|(_, args)| args.as_str())
    }

    pub fn defined(&self, name: &str) -> bool {
        self.defines.contains_key(name) || self.also.contains_key(name)
    }

    pub fn loading(&self) -> impl Iterator<Item = (&str, Vec<&str>)> {
        let name = |f: &u32| self.files[*f as usize].as_str();
        (self.files.iter().zip(&self.always))
            .filter(|(_, loads)| !loads.is_empty())
            .map(move |(f, loads)| (f.as_str(), loads.iter().map(name).collect()))
    }

    pub fn class_for(&self, name: &str) -> Option<String> {
        self.classes_for(name).into_iter().next()
    }

    pub fn classes_for(&self, name: &str) -> Vec<String> {
        let count = self.load_counts();
        let class = |f: &u32| self.files[*f as usize].is_class_file();
        let also = self.also.get(name).into_iter().flatten().copied();
        let (classes, others): (Vec<u32>, Vec<u32>) = self.definers_of(name).chain(also).partition(class);
        let named = self.definers.is_empty().then(|| self.defines.get(name).and_then(|f| f.first())).flatten();
        let part = |f: &u32| {
            let by = &self.loaded_by()[*f as usize];
            by.iter().all(|c| class(c) && *c == by[0])
        };
        let own = match named {
            Some(first) => class(first),
            None => others.is_empty() || others.len() < classes.len() && others.iter().all(part),
        };
        let mut classes = if own { classes } else { Vec::new() };
        classes.sort_by_key(|&f| (named != Some(&f), std::cmp::Reverse(count[f as usize]), &self.files[f as usize]));
        classes.dedup();
        classes.iter().filter_map(|&f| self.files[f as usize].class_stem().map(str::to_string)).collect()
    }

    pub fn classes_around(&self, packages: &[String], own: &str) -> Vec<String> {
        let class = |f: &u32| self.files[*f as usize].is_class_file();
        let at = |file: &str| self.position().get(file).copied();
        let Some(wanted) = packages.iter().map(|p| at(&package_file(p))).collect::<Option<Vec<u32>>>() else {
            return Vec::new();
        };
        let Some(&first) = wanted.first() else { return Vec::new() };
        let with = |file: u32| closure(self.loaded_by(), vec![file], usize::MAX).into_iter().filter(class);
        let around: Vec<(u32, HashSet<u32>)> =
            with(first).map(|c| (c, self.reach(c))).filter(|(_, r)| wanted.iter().all(|w| r.contains(w))).collect();
        let users: Vec<HashSet<u32>> = at(own).into_iter().flat_map(with).map(|c| self.reach(c)).collect();
        let count = self.load_counts();
        let mut least: Vec<u32> = (around.iter())
            .filter(|(c, r)| !around.iter().any(|(o, _)| o != c && r.contains(o)))
            .filter(|(c, r)| !at(own).is_some_and(|own| r.contains(&own)) || users.iter().all(|u| u.contains(c)))
            .map(|(c, _)| *c)
            .collect();
        least.sort_by_key(|&f| (std::cmp::Reverse(count[f as usize]), &self.files[f as usize]));
        least.into_iter().map(|f| self.files[f as usize].without_cls().to_string()).collect()
    }

    pub fn classed(&self, keep: impl Fn(&str) -> bool, pair: bool) -> Vec<(String, String)> {
        let names = self.defines.keys().chain(self.also.keys().filter(|n| !self.defines.contains_key(*n)));
        let names = names.filter(|n| keep(n) && (!pair || self.defined(&format!("end{n}"))));
        names.filter_map(|n| Some((n.clone(), self.class_for(n)?))).collect()
    }

    pub fn every(&self) -> impl Iterator<Item = (&str, Vec<&str>)> {
        (self.defines.iter()).map(|(n, fs)| (n.as_str(), fs.iter().map(|&f| self.files[f as usize].as_str()).collect()))
    }

    pub fn package_for(&self, name: &str) -> Option<String> {
        if self.class_for(name).is_some() {
            return None;
        }
        let code = self.defines.get(name)?.iter().map(|&f| self.files[f as usize].as_str());
        let code = code.filter(|f| !f.is_package_file() && !f.is_class_file());
        let own = code.filter_map(|f| f.split('.').next().map(package_file));
        if let Some(own) = own.into_iter().find(|s| self.position().contains_key(s)) {
            return Some(own.without_sty().to_string());
        }
        if let Some(own) = self.provider(name) {
            return Some(own.without_sty().to_string());
        }
        let at = |f: &str| self.load_count(f);
        let stys = self.providers(&[name.to_string()]).into_iter().filter(|(f, _)| f.is_package_file());
        let best = stys.enumerate().max_by_key(|(i, (f, _))| (at(f), std::cmp::Reverse(*i)))?;
        Some(best.1.0.without_sty().to_string())
    }

    pub fn reaches(&self, file: &str, other: &str) -> bool {
        let at = |n: &str| self.position().get(n).copied();
        at(file).zip(at(other)).is_some_and(|(a, b)| a != b && self.reach(a).contains(&b))
    }

    fn brings(&self, file: u32) -> HashSet<u32> {
        closure(&self.always, vec![file], usize::MAX)
    }

    fn reach(&self, file: u32) -> HashSet<u32> {
        closure(&self.loads, vec![file], usize::MAX)
    }
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Brought {
    pub name: String,
    pub package: String,
    pub args: Option<String>,
}

fn closure(next: &[Vec<u32>], mut queue: Vec<u32>, cap: usize) -> HashSet<u32> {
    let mut seen: HashSet<u32> = HashSet::default();
    while let Some(f) = queue.pop() {
        if seen.len() < cap && seen.insert(f) {
            queue.extend(next[f as usize].iter().copied());
        }
    }
    seen
}

/// Memoised per set of definers, so one run's findings never answer another's.
pub fn defined_in(file: &Path, definers: &HashSet<&str>, name: &str) -> bool {
    type Names = std::sync::Arc<HashSet<String>>;
    type Memo = HashMap<(u64, Vec<String>), Names>;
    static READ: std::sync::Mutex<Option<Memo>> = std::sync::Mutex::new(None);
    let mut by: Vec<String> = definers.iter().map(|d| d.to_string()).collect();
    by.sort_unstable();
    crate::project::overlay::noted(file);
    let mut read = crate::util::lock(&READ);
    let names = read
        .get_or_insert_with(HashMap::default)
        .entry((crate::project::overlay::fingerprint(file), by))
        .or_insert_with(|| {
            let text = crate::util::read(file).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
            std::sync::Arc::new(defines(&text, definers).into_iter().collect())
        });
    names.contains(name)
}

pub fn defines(text: &str, definers: &HashSet<&str>) -> Vec<String> {
    scan(text, definers).0
}

fn letters<'a>(tokens: impl Iterator<Item = &'a crate::engine::tex::Token>) -> String {
    use crate::engine::tex::{Catcode, Tok};
    tokens
        .map_while(|t| match t.tok {
            Tok::Chr(c, Catcode::Letter | Catcode::Other) => Some(c),
            _ => None,
        })
        .collect()
}

fn writable(name: &str) -> bool {
    !name.contains(['@', '_', ':'])
}

type Scanned = (Vec<String>, Vec<(String, bool)>, Vec<String>, HashSet<String>);

/// A brace may be swallowed by category changes, so depth is the smaller of the groups open before and closed after.
fn levels(tokens: &[crate::engine::tex::Token], names: &crate::engine::tex::Interner) -> Vec<(bool, bool)> {
    use crate::engine::tex::{Catcode, Tok};
    let is = |at: usize, of: &[&str]| tokens[at].cs().is_some_and(|cs| of.contains(&names.name(cs)));
    let switches: HashSet<crate::engine::tex::Sym> =
        (1..tokens.len()).filter(|&i| is(i - 1, &["newif"])).filter_map(|i| tokens[i].cs()).collect();
    let mut after = 0usize;
    let mut closed: Vec<usize> = (tokens.iter().rev())
        .map(|t| {
            let here = after;
            match t.tok {
                Tok::Chr(_, Catcode::End) => after += 1,
                Tok::Chr(_, Catcode::Begin) => after = after.saturating_sub(1),
                _ => {}
            }
            here
        })
        .collect();
    closed.reverse();
    let (mut open, mut depth): (Vec<bool>, usize) = (Vec::new(), 0);
    let mut out = Vec::with_capacity(tokens.len());
    for (i, t) in tokens.iter().enumerate() {
        let outer = depth.min(closed[i]) == 0;
        out.push((outer, outer && !open.contains(&true)));
        match t.tok {
            Tok::Chr(_, Catcode::Begin) => depth += 1,
            Tok::Chr(_, Catcode::End) => depth = depth.saturating_sub(1),
            Tok::Cs(cs) if outer => {
                let name = names.name(cs);
                let given = i > 0 && is(i - 1, &["newif", "let"]);
                let call = tokens.get(i + 1).is_some_and(|t| matches!(t.tok, Tok::Chr(_, Catcode::Begin)));
                if name == "fi" {
                    open.pop();
                } else if name.starts_with("if") && !given && !call {
                    open.push(switches.contains(&cs));
                }
            }
            _ => {}
        }
    }
    out
}

const READERS: usize = 8;

#[derive(Default)]
struct FileNames {
    defined: Vec<String>,
    inner: Vec<String>,
    mentioned: Vec<String>,
    later: Vec<String>,
    loaded: Vec<(String, bool)>,
}

impl FileNames {
    fn read(name: &str, path: &Path, code: &HashMap<String, PathBuf>, definers: &HashSet<&str>) -> Option<FileNames> {
        let bytes = crate::util::read(path).ok()?;
        let text = String::from_utf8_lossy(&bytes);
        let (mut defined, loaded, mentioned, mut outer) = scan(&text, definers);
        if name.ends_with(".code.tex") {
            defined.extend(declared(&text));
        }
        if let Some(stem) = name.package_stem().filter(|_| math_font(&text)) {
            defined.push(format!("mathfont:{stem}"));
        }
        let mut inputs: Vec<String> =
            loaded.iter().map(|(l, _)| l).filter(|l| l.ends_with(".code.tex")).cloned().collect();
        let mut seen: HashSet<String> = HashSet::default();
        let mut later = Vec::new();
        while let Some(input) = inputs.pop() {
            let Some(path) = code.get(&input).filter(|_| seen.insert(input.clone())) else { continue };
            let Ok(bytes) = crate::util::read(path) else { continue };
            let (more, also, named, out) = scan(&String::from_utf8_lossy(&bytes), definers);
            defined.extend(more);
            later.extend(named);
            outer.extend(out);
            inputs.extend(also.into_iter().map(|(l, _)| l).filter(|l| l.ends_with(".code.tex")));
        }
        let inner = defined.iter().filter(|n| !outer.contains(*n) && !n.contains(':')).cloned().collect();
        later.sort_unstable();
        later.dedup();
        later.retain(|n| !defined.contains(n));
        Some(FileNames { defined, inner, mentioned, later, loaded })
    }
}

fn scan(text: &str, definers: &HashSet<&str>) -> Scanned {
    use crate::engine::tex::Tok;
    let (tokens, names) = tokenize(text);
    let mut made: HashMap<&str, Vec<&str>> = HashMap::default();
    for d in definers {
        let (by, prefix) = d.split_once(' ').unwrap_or((d, ""));
        made.entry(by).or_default().push(prefix);
    }
    made.values_mut().for_each(|p| p.sort_unstable());
    let mut first: HashMap<u32, Option<crate::engine::tex::Sym>> = HashMap::default();
    for t in &tokens {
        first.entry(t.span.line).or_insert(if let Tok::Cs(cs) = t.tok { Some(cs) } else { None });
    }
    let primitives = crate::engine::builtins::primitive_names(crate::project::config::Engine::PdfTeX);
    let (mut defined, mut mentioned, mut outer) = (Vec::new(), Vec::new(), HashSet::default());
    let levels = levels(&tokens, &names);
    for (at, cmd, name) in pairs(&tokens, &names) {
        let line = tokens[at].span.line;
        match made.get(names.name(cmd)) {
            Some(prefixes) => {
                if levels[at].0 {
                    outer.extend(prefixes.iter().map(|p| format!("{p}{name}")));
                }
                defined.extend(prefixes.iter().map(|p| format!("{p}{name}")));
            }
            None if first.get(&line) == Some(&Some(cmd))
                && !name.is_empty()
                && !name.contains(['@', '_', ':'])
                && !primitives.contains_key(names.name(cmd)) =>
            {
                mentioned.push(name)
            }
            None => {}
        }
    }
    let mut loaded = Vec::new();
    for (i, t) in tokens.iter().enumerate() {
        let ext = match t.tok {
            Tok::Cs(cs) => match names.name(cs) {
                "LoadClass" => CLS,
                "RequirePackage" | "usepackage" | "RequirePackageWithOptions" => STY,
                "input" => {
                    let braced = group(&tokens[i + 1..]);
                    let bare = || {
                        let space = |t: &&crate::engine::tex::Token| {
                            matches!(t.tok, Tok::Chr(_, crate::engine::tex::Catcode::Space))
                        };
                        letters(tokens[i + 1..].iter().skip_while(space))
                    };
                    let name = if braced.is_empty() { bare() } else { braced };
                    if name.ends_with(".code.tex") {
                        loaded.push((name.trim().to_string(), levels[i].1));
                    }
                    continue;
                }
                _ => continue,
            },
            _ => continue,
        };
        loaded.extend(group(&tokens[i + 1..]).split(',').map(|n| (format!("{}.{ext}", n.trim()), levels[i].1)));
    }
    (defined, loaded, mentioned, outer)
}

pub const DECLARED: [&str; 3] = ["arrow", "shape", "key"];

/// Declared names keep their kind (`arrow:Kite`, `key:as node`): bare they would share the names of macros (the key `as
/// node` provided tikz's `\node`).
fn declared(text: &str) -> Vec<String> {
    static FORMS: std::sync::LazyLock<[regex::Regex; 3]> = std::sync::LazyLock::new(|| {
        [
            regex::Regex::new(r"\\pgfdeclarearrow\s*\{\s*name\s*=\s*([^,}]+?)\s*[,}]").expect("arrow regex"),
            regex::Regex::new(r"\\pgfdeclareshape\s*\{([^}]+)\}").expect("shape regex"),
            regex::Regex::new(r"(?m)(?:^|[{,])\s*(/?[A-Za-z][\w /-]*?)/\.(?:style|code|tip|pic|append style)\b")
                .expect("key regex"),
        ]
    });
    FORMS
        .iter()
        .zip(DECLARED)
        .flat_map(|(re, kind)| {
            re.captures_iter(text).filter_map(move |c| {
                let word = c[1].rsplit('/').next().unwrap_or_default().trim();
                (!word.is_empty()).then(|| format!("{kind}:{word}"))
            })
        })
        .collect()
}

/// fntguide § 4.4
fn math_font(text: &str) -> bool {
    static FORM: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"\\DeclareSymbolFont\s*\{\s*(?:letters|operators|largesymbols)\s*\}")
            .expect("math font regex")
    });
    FORM.is_match(text)
}

fn otf_math_family(data: &[u8]) -> Option<(String, bool)> {
    use ttf_parser::name_id;
    let face = ttf_parser::Face::parse(data, 0).ok()?;
    face.tables().math?;
    let name = |ids: [u16; 2]| {
        ids.iter().find_map(|&id| face.names().into_iter().find(|n| n.name_id == id && n.is_unicode())?.to_string())
    };
    let family = name([name_id::TYPOGRAPHIC_FAMILY, name_id::FAMILY])?;
    let regular = name([name_id::TYPOGRAPHIC_SUBFAMILY, name_id::SUBFAMILY]).is_some_and(|s| s == "Regular");
    Some((family, regular))
}

fn group(tokens: &[crate::engine::tex::Token]) -> String {
    use crate::engine::tex::{Catcode, Tok};
    let space = |t: &&crate::engine::tex::Token| matches!(t.tok, Tok::Chr(_, Catcode::Space));
    let mut rest = tokens.iter().skip_while(space).peekable();
    if rest.peek().is_some_and(|t| t.tok == Tok::Chr('[', Catcode::Other)) {
        rest.find(|t| t.tok == Tok::Chr(']', Catcode::Other));
    }
    let mut rest = rest.skip_while(space);
    if !rest.next().is_some_and(|t| matches!(t.tok, Tok::Chr(_, Catcode::Begin))) {
        return String::new();
    }
    rest.take_while(|t| !matches!(t.tok, Tok::Chr(_, Catcode::End)))
        .map(|t| if let Tok::Chr(c, _) = t.tok { c } else { '\\' })
        .collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_brace_the_reading_loses_leaves_later_definitions_at_the_top() {
        let text = "\\gdef\\lost{^^M}\n\\def\\top{a}\n{\\def\\grouped{b}}\n";
        let (.., outer) = super::scan(text, &["def", "gdef"].into_iter().collect());
        assert!(outer.contains("top") && !outer.contains("grouped"), "{outer:?}");
    }

    fn names((defined, loaded, mentioned, _): super::Scanned) -> (Vec<String>, Vec<String>, Vec<String>) {
        (defined, loaded.into_iter().map(|(name, _)| name).collect(), mentioned)
    }

    #[test]
    fn arguments_come_from_trials_alone() {
        let definers = ["newcommand"].into_iter().collect();
        let scanned = super::scan("\\newcommand{\\a}[2][x]{}", &definers).0;
        assert_eq!(scanned, ["a"], "a name, and nothing of its call");
        let under = super::Exports::of_names("article.cls\tsection#som\t~caption#om\nx.sty\tone\n");
        let of = |n: &str, p: &str| under.arguments(n, p);
        assert_eq!(
            [of("caption", "article"), of("caption", "x"), of("section", "article")],
            [Some("om"), None, Some("som")]
        );
        assert!(!under.defined("caption"), "no definer of it");
        let index =
            "article.cls\t=section#som\t~caption#om\ncaption.sty\t=caption#som\nodd.sty\t=caption\nmay.sty\t+caption\n";
        let index = super::Exports::of_names(index);
        for (beside, args) in [("x", Some("om")), ("caption", Some("som")), ("odd", None), ("may", None)] {
            let files = ["article.cls".to_string(), format!("{beside}.sty")];
            let called = index.called(&files, |n| n == "caption");
            let said: Vec<_> = called.iter().map(|b| b.args.as_deref()).collect();
            assert_eq!(said, [args], "beside {beside}");
        }
        assert_eq!(index.called(&["book.cls".into()], |_| true), [], "another class says nothing of it");
        let e = super::Exports::of_names("x.sty\tone#om\ttwo\ny.sty\tthree#m\n");
        let got = [e.arguments("one", "x"), e.arguments("two", "x"), e.arguments("three", "y")];
        assert_eq!(got, [Some("om"), None, Some("m")]);
        let ships = super::Exports::of_names("x.sty#1\tone#om\ttwo#\tthree\n");
        let of = |n: &str| ships.arguments(n, "x");
        assert_eq!([of("one"), of("two"), of("three")], [Some("om"), Some(""), None]);
        let e2 = super::Exports::of_names("rare.sty\tgeografi\ngeometry.sty#90\tgeometry\n");
        assert_eq!([e2.fame("geometry"), e2.fame("geografi")], [90, 0], "the shipped counts");
        let x = super::Brought { name: "one".into(), package: "x".into(), args: Some("om".into()) };
        assert_eq!(e.brought(&["x.sty".into()], |n| n.contains('o') && n.ends_with('e'), false), [x]);
    }

    #[test]
    fn a_file_is_read_again_for_other_definers() {
        let dir =
            std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../..")).join("target/scratch/defined-in-test");
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join(format!("p{}.sty", std::process::id()));
        std::fs::write(&file, "\\newcommand\\a{}\\def\\b{}").unwrap();
        let def = ["def"].into_iter().collect();
        let both = ["def", "newcommand"].into_iter().collect();
        assert!(super::defined_in(&file, &def, "b") && !super::defined_in(&file, &def, "a"));
        assert!(super::defined_in(&file, &both, "a"), "the second set's answer, not the first's");
        let _ = std::fs::remove_file(&file);
    }

    #[test]
    fn a_name_comes_from_where_it_is_defined_for_good() {
        let definers = ["def", "let", "DeclareRobustCommand"].into_iter().collect();
        let hyper = "\\def\\marks#1{\\begingroup\\let\\xspace\\none}\\def\\href{}";
        let (defined, _, _, outer) = super::scan(hyper, &definers);
        let is = |n: &str| (defined.iter().any(|d| d == n), outer.contains(n));
        assert_eq!([is("marks"), is("xspace"), is("href")], [(true, true), (true, false), (true, true)]);
        let mut e = super::Exports::of_names("hyperref.sty#443\thref\nxspace.sty#30\tother\n");
        e.defines.insert("xspace".into(), vec![0, 1]);
        e.defines.insert("only".into(), vec![0]);
        e.inner.extend([("xspace".into(), vec![0]), ("only".into(), vec![0])]);
        assert_eq!([e.package_for("xspace"), e.package_for("only")], [Some("xspace".into()), Some("hyperref".into())]);
        assert_eq!(e.fame("xspace"), 30);
    }

    #[test]
    fn unprintable_names_are_not_defined() {
        let definers = ["def"].into_iter().collect();
        let (defined, _, _) = names(super::scan("\\def\\\t{}\\def\\\u{fffd}{}\\def\\ok{}", &definers));
        assert_eq!(defined, ["ok"]);
    }

    #[test]
    fn a_name_no_file_holds_needs_no_index() {
        let dir = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
            .join(format!("target/scratch/exports-nowhere-{}", std::process::id()));
        let (roots, cache) = ([dir.join("texmf")], dir.join("cache"));
        std::fs::create_dir_all(roots[0].join("tex")).unwrap();
        let text = "\\newcommand\\greet{}\\newenvironment{hall}{}{}\\odd{said}";
        std::fs::write(roots[0].join("tex/p.sty"), text).unwrap();
        let definers = ["newcommand", "newenvironment", "newenvironment end"].map(String::from);
        let limits = Default::default();
        let nowhere = |name: &str| super::Exports::nowhere(&roots, Some(&cache), &definers, &limits, name);
        let names = ["grete", "greet", "endhall", "endhal_", "said", "a.c"];
        assert_eq!(names.map(nowhere), [true, false, false, true, false, true]);
        assert!(!cache.exists(), "a search stores nothing");
        let index = super::Exports::of(&roots, Some(&cache), &definers, &limits);
        assert!(names.iter().all(|n| !index.defined(n) || ["greet", "endhall"].contains(n)));
        assert!(!nowhere("grete"), "a stored index answers");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn two_sets_of_definers_keep_their_own_index() {
        let dir = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
            .join(format!("target/scratch/exports-test-{}", std::process::id()));
        let (root, cache) = (dir.join("texmf"), dir.join("cache"));
        std::fs::create_dir_all(root.join("tex")).unwrap();
        std::fs::write(root.join("tex/p.sty"), "\\newcommand\\a{}\\def\\b{}").unwrap();
        let of = |d: &[&str]| {
            let d: Vec<String> = d.iter().map(|d| d.to_string()).collect();
            super::Exports::of(std::slice::from_ref(&root), Some(&cache), &d, &Default::default())
        };
        #[cfg(unix)]
        let written = |m: &std::fs::Metadata| std::os::unix::fs::MetadataExt::ino(m);
        #[cfg(not(unix))]
        let written = |m: &std::fs::Metadata| m.len();
        let files = || {
            let all = std::fs::read_dir(&cache).unwrap().flatten();
            let index = |e: &std::fs::DirEntry| {
                e.file_name().to_string_lossy().starts_with("exports-")
                    && e.path().extension().is_some_and(|x| x == "postcard")
            };
            let mut all: Vec<_> = (all.filter(index)).map(|e| (e.path(), written(&e.metadata().unwrap()))).collect();
            all.sort();
            all
        };
        of(&["def"]);
        of(&["def", "newcommand"]);
        let written = files();
        let again = of(&["def"]);
        assert_eq!((files(), written.len()), (written, 2), "both stay, none is written again");
        assert!(again.defines.contains_key("b") && !again.defines.contains_key("a"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn declared_names_keep_their_kind_and_whole_key() {
        let text = "\\pgfkeys{\n  /pgf/text mark/as node/.style={x},%\n  every mark/.append style={y}}\n\\tikzset{kite/.style={}}\n\\pgfdeclareshape{cloud}\\pgfdeclarearrow{name = Kite, x}";
        let mut found = super::declared(text);
        found.sort();
        assert_eq!(found, ["arrow:Kite", "key:as node", "key:every mark", "key:kite", "shape:cloud"]);
    }

    #[test]
    fn definitions_and_loads_are_read_off_the_text() {
        let definers = ["def", "newcommand", "newrobustcmd"].into_iter().collect();
        let text = "\\RequirePackage[x]{a, b}\\def\\one{}\\newcommand*{\\two}{}\\newrobustcmd*\\three{}\n% \\def\\no{}\n\\let\\four";
        let (defined, loaded, _) = names(super::scan(text, &definers));
        assert_eq!(defined, ["one", "two", "three"]);
        assert_eq!(loaded, ["a.sty", "b.sty"]);
    }

    #[test]
    fn names_after_unknown_definers_are_candidates() {
        let definers = ["def"].into_iter().collect();
        let (defined, _, mentioned) = names(super::scan(
            "\\DeclareUrlCommand\\url{}\n\\ifx\\undefined\\x\\fi\n\\let\\a@b\\relax\n\\def\\path{}\\x\\y",
            &definers,
        ));
        assert_eq!(defined, ["path"]);
        assert_eq!(mentioned, ["url"]);
    }

    #[test]
    fn a_wider_package_never_requires_the_narrow_one() {
        let files = ["tikz.sty", "tcolorbox.sty", "color.sty", "xcolor.sty", "colortbl.sty"];
        let mut e = super::Exports { files: files.map(String::from).to_vec(), ..Default::default() };
        e.loads = vec![vec![], vec![0], vec![], vec![4], vec![2]];
        for (name, at) in [("tikzpicture", vec![0, 1]), ("tikz", vec![0, 1]), ("tcbset", vec![1])] {
            e.defines.insert(name.to_string(), at);
        }
        for (name, at) in [("textcolor", vec![2, 3]), ("color", vec![2, 3]), ("colorlet", vec![3])] {
            e.defines.insert(name.to_string(), at);
        }
        assert!(e.wider("tikz", "tikzpicture").is_empty(), "{:?}", e.wider("tikz", "tikzpicture"));
        assert_eq!(e.wider("color", "textcolor"), ["xcolor"]);
    }

    #[test]
    fn a_part_is_loaded_through_its_whole() {
        let files = ["part.sty", "part-2017-06-25.sty", "whole.sty", "user.sty", "option.sty", "a.sty"];
        let mut e = super::Exports { files: files.map(String::from).to_vec(), ..Default::default() };
        let more = 8;
        e.files.extend((0..more).map(|i| format!("doc{i}.sty")));
        e.loads = vec![vec![], vec![], vec![0], vec![0], vec![], vec![0]];
        e.loads.extend((0..more).map(|_| vec![2, 3, 4]));
        e.loads[4] = vec![5];
        for (name, at) in
            [("draw", vec![0, 1]), ("in@side", vec![0, 1, 2]), ("tmp@", vec![0, 3, 4]), ("a@b", vec![4, 5])]
        {
            e.defines.insert(name.to_string(), at);
        }
        let mut firm = e.loads.clone();
        firm[4].clear();
        assert_eq!(e.load_counts()[..5], [3, 0, 8, 8, 8]);
        assert!(e.parts(&firm).is_empty(), "not far more");
        e.loads[5].clear();
        firm[5].clear();
        e.load_counts = Default::default();
        e.loaded_by = Default::default();
        e.wholes = e.parts(&firm);
        assert_eq!([e.whole("part"), e.whole("a"), e.whole("whole")], [Some("whole"), None, None]);

        let shipped = super::Exports::of_names(
            "graphics.sty#46#graphicx.sty\tincludegraphics#\ncolor.sty#178##xcolor.sty\tcolor\n",
        );
        assert_eq!([shipped.whole("graphics"), shipped.whole("color")], [Some("graphicx"), None]);
        assert_eq!(shipped.wider("color", "color"), ["xcolor"]);
        assert!(shipped.wider("graphics", "includegraphics").is_empty());
        assert_eq!(shipped.load_count("graphics.sty"), 46);
    }

    #[test]
    fn a_load_is_recorded_by_the_file_it_reads() {
        let (_, loaded, ..) = super::scan("\\LoadClass{base}\\RequirePackage{one, two}", &Default::default());
        let files: Vec<&str> = loaded.iter().map(|(file, _)| file.as_str()).collect();
        assert_eq!(files, ["base.cls", "one.sty", "two.sty"]);
    }

    #[test]
    fn a_load_an_option_makes_is_told_apart() {
        let text = "\\newif\\ifH@b\\DeclareOption{a}{\\RequirePackage{a}}\\RequirePackage{b,c}\n\\ifH@b\\RequirePackage{d}\\fi\n\
                    \\ifx\\documentclass\\@undefined\\else\\RequirePackage{e}\\fi\\ifthenelse{x}{}{}\\RequirePackage{f}";
        let (_, loaded, ..) = super::scan(text, &["def"].into_iter().collect());
        let of = |firm: bool| -> Vec<&str> { loaded.iter().filter(|l| l.1 == firm).map(|l| &l.0[..1]).collect() };
        assert_eq!((of(true), of(false)), (vec!["b", "c", "e", "f"], vec!["a", "d"]));
    }

    #[test]
    fn the_shipped_index_keeps_alternatives_apart() {
        let e = super::Exports::of_names(
            "graphics.sty\tincludegraphics\ngraphicx.sty\t+includegraphics\ntikz.sty\ttikzpicture\nforest.sty\t+tikzpicture\n",
        );
        assert_eq!(e.provider("includegraphics").as_deref(), Some("graphics.sty"));
        assert_eq!(e.candidates("includegraphics"), ["graphics.sty", "graphicx.sty"]);
        assert_eq!(e.provider("tikzpicture").as_deref(), Some("tikz.sty"));
        assert!(e.names(0).iter().all(|(n, _)| !n.starts_with('+')));
    }

    #[test]
    fn a_load_brings_the_names_of_a_class_and_of_what_it_loads() {
        let e = super::Exports::of_names(
            "achemso.sty#0\tsection\tabbrev\narticle.cls#198\t=section#som\t=maketitle#\n\
             graphics.sty#46#graphicx.sty\tincludegraphics#soom\ngraphicx.sty#580###graphics.sty\t+includegraphics\n\
             opt.sty#1\tcellcolor\nxcolor.sty#539##\t+cellcolor\tcolorlet#omm\n=x.sty#0\t=\n",
        );
        let brought = |file: &str| -> Vec<(String, String, Option<String>)> {
            e.brought(&[file.into()], |_| true, false).into_iter().map(|b| (b.name, b.package, b.args)).collect()
        };
        let row = |n: &str, p: &str, a: &str| (n.to_string(), p.to_string(), Some(a.to_string()));
        assert_eq!(brought("article.cls"), [row("maketitle", "article", ""), row("section", "article", "som")]);
        assert_eq!(brought("xcolor.sty"), [row("colorlet", "xcolor", "omm")]);
        assert_eq!(brought("graphicx.sty"), [row("includegraphics", "graphicx", "soom")]);
        assert_eq!(e.arguments("includegraphics", "graphicx"), Some("soom"));
        assert!(e.defines.contains_key("=") && !e.defines.contains_key("maketitle"));
    }

    #[test]
    fn a_name_of_classes_is_no_packages() {
        let dir = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
            .join(format!("target/scratch/exports-classes-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("tex")).unwrap();
        let write = |name: &str, text: &str| std::fs::write(dir.join("tex").join(name), text).unwrap();
        for class in ["book", "report", "memoir"] {
            write(&format!("{class}.cls"), "\\newcommand\\chapter[1]{x}\\newcommand\\framed{x}\\newcommand\\only{x}");
        }
        write("mine.cls", "\\LoadClass{book}\\RequirePackage{inside}");
        write("inside.sty", "\\newcommand\\chapter{x}");
        write("book.sty", "\\newcommand\\chapter{x}\\newcommand\\lone{x}");
        write("framed.sty", "\\newcommand\\framed{x}\\newcommand\\lone[1]{x}");
        write("user.sty", "\\RequirePackage{framed}");
        let native =
            super::Exports::of(std::slice::from_ref(&dir), None, &["newcommand".to_string()], &Default::default());
        let text = |e: &super::Exports| {
            let mut by: std::collections::BTreeMap<String, Vec<String>> = Default::default();
            e.names(0).into_iter().for_each(|(n, f)| by.entry(f).or_default().push(n));
            let line = |(f, n): (String, Vec<String>)| format!("{f}#{}\t{}\n", e.load_count(&f), n.join("\t"));
            by.into_iter().map(line).collect::<String>()
        };
        let shipped = super::Exports::of_names(&text(&native).replace("\tlone", "\tlone#m"));
        let lone = |e: &super::Exports, p: &str| e.arguments("lone", p).map(str::to_string);
        assert_eq!(
            [lone(&native, "framed"), lone(&shipped, "book"), lone(&shipped, "framed")],
            [None, None, Some("m".into())]
        );
        for (index, e) in [("native", &native), ("shipped", &shipped)] {
            let class = |n: &str| e.class_for(n);
            assert_eq!(class("chapter").as_deref(), Some("book"), "{index}");
            assert_eq!((class("framed"), class("only").as_deref()), (None, Some("book")), "{index}");
            assert_eq!(
                (e.package_for("chapter"), e.package_for("framed").as_deref()),
                (None, Some("framed")),
                "{index}"
            );
            assert_eq!(
                e.classed(|n| n.starts_with("on"), false),
                [("only".to_string(), "book".to_string())],
                "{index}"
            );
        }
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn a_part_of_the_index_says_what_the_whole_does() {
        let text = "achemso.sty#0\tabbrev\nbook.cls#58###fix.sty\tchapter#som\t=section#som\nreport.cls#40\t=chapter#som\n\
             color.sty#178##xcolor.sty\ttextcolor#omm\nfix.sty#1\tfixed#\ngraphics.sty#46#graphicx.sty\tincludegraphics#soom\n\
             graphicx.sty#580###graphics.sty\t+includegraphics\nother.sty#3\tother\ttextcolors\nxcolor.sty#539##\t=textcolor#omm\n";
        let files = ["book.cls".to_string(), "graphicx.sty".to_string()];
        let (whole, bare) = (super::Exports::of_names(text), super::Exports::of_part(text, &[], &["textcolor".into()]));
        let part = super::Exports::of_part(text, &files, &["textcolor".into(), "chapter".into()]);
        assert_eq!(part.brought(&files, |_| true, false), whole.brought(&files, |_| true, false));
        assert!(!part.defined("other") && !part.defined("abbrev"), "only the lines asked for");
        for e in [&whole, &part, &bare] {
            assert_eq!(e.package_for("textcolor").as_deref(), Some("color"));
            assert_eq!(e.wider("color", "textcolor"), ["xcolor"]);
            assert_eq!([e.load_count("color.sty"), e.load_count("xcolor.sty")], [178, 539]);
            assert_eq!(e.arguments("textcolor", "xcolor"), Some("omm"));
        }
        assert_eq!((part.class_for("chapter"), part.package_for("chapter")), (Some("book".into()), None));
    }

    #[test]
    fn braced_names_and_their_prefixed_partners_are_read_off_the_text() {
        let definers = ["newenvironment", "newenvironment end"].into_iter().collect();
        let text = "\\newenvironment{align*}{}{}\\newenvironment{a\\x}{}{}\\newenvironment {gather}";
        let (defined, ..) = names(super::scan(text, &definers));
        assert_eq!(defined, ["align*", "endalign*", "gather", "endgather"]);
    }
}

#[cfg(test)]
mod broken_input {
    use super::*;

    #[test]
    fn no_scanned_file_is_too_broken() {
        const OWN: [&str; 18] = [
            "def",
            "newcommand",
            "#",
            "\\def\\",
            "\\DeclareMathAlphabet",
            "\\setmathfont",
            "\\ProvidesPackage",
            "\\csname ",
            "\\endcsname",
            "@",
            "_",
            ":",
            "\\ExplSyntaxOn",
            "*",
            "\\let",
            "=",
            ".otf",
            ",",
        ];
        let definers: HashSet<&str> = ["def", "newcommand"].into_iter().collect();
        for text in crate::util::broken(&OWN, 14, 5000) {
            defines(&text, &definers);
            scan(&text, &definers);
            declared(&text);
            math_font(&text);
        }
        for bytes in crate::util::damaged(b"OTTO\0\x01\0\0\0\0\0\0MATH\0\0\0\0\0\0\0\x1c\0\0\0\x20name\0\0\0\x01") {
            otf_math_family(&bytes);
        }
    }
}
