//! What installed packages define and load, read off their text: proposals
//! for `load.expect`, which a run then confirms.

use crate::project::config::Limits;
use crate::util::ends::{CLS, Ends as _, LOADED, STY, class_file, package_file};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::fixed::{HashMap, HashSet};

const VERSION: u32 = 18;

#[derive(Serialize, Deserialize, Default)]
pub struct Exports {
    version: u32,
    stamps: std::sync::Arc<Vec<crate::caches::distribution::TreeStamp>>,
    definers: Vec<String>,
    pub files: Vec<String>,
    /// Name (no backslash) to defining files.
    defines: HashMap<String, Vec<u32>>,
    /// Name to those of its `defines` that define it only inside a group: in the body of another command, or in code
    /// run later (hyperref's `\\let\\xspace` for bookmarks). None is the package a name comes from where another file
    /// defines it outside one.
    inner: HashMap<String, Vec<u32>>,
    /// Name a document can write (no `@`, `_`, `:`) to files where it stands right after a
    /// command starting its line that the index knows as no definer (url's `\\DeclareUrlCommand\\url`).
    /// Candidates a run confirms.
    mentions: HashMap<String, Vec<u32>>,
    loads: Vec<Vec<u32>>,
    /// Those of `loads` a file makes whatever its options ([`levels`]). The shipped index brings them for the files the
    /// browser holds.
    always: Vec<Vec<u32>>,
    /// Name to the arguments its definition reads where that is known (empty: none), per defining file, as
    /// [`crate::queries::query::arg_letters`] writes them (`om`).
    takes: HashMap<String, Vec<(u32, String)>>,
    /// Name to the arguments a call reads once a file is read that does not define it, per such file (`~name#om` in
    /// `exports.tsv`): the kernel's `\\caption` is an error until a class makes a float.
    #[serde(skip)]
    under: HashMap<String, Vec<(u32, String)>>,
    /// Package to the one it is a part of ([`Exports::whole`]).
    wholes: HashMap<u32, String>,
    /// Package to the packages that replace it, in the shipped index ([`Exports::wider`]).
    #[serde(skip)]
    replaced: HashMap<u32, Vec<String>>,
    /// Per file, how many names a document can write it defines, and whether one of them is its own alone. Made once.
    #[serde(skip)]
    widths: std::sync::OnceLock<Vec<(u32, bool)>>,
    /// Per name, the shipped index's other packages that may provide it (`+name` in `exports.tsv`).
    #[serde(skip)]
    alternatives: HashMap<String, Vec<u32>>,
    /// Per name, the shipped index's other files that define it, classes too (`=name`): what a load of them brings.
    /// No package to load for the name, so the rest of the index does not know them.
    #[serde(skip)]
    also: HashMap<String, Vec<u32>>,
    /// Per file, the files that load it: `loads` reversed, made once.
    #[serde(skip)]
    loaded_by: std::sync::OnceLock<Vec<Vec<u32>>>,
    /// [`Exports::load_counts`], made once.
    #[serde(skip)]
    load_counts: std::sync::OnceLock<Vec<usize>>,
    /// Each file's place in `files`, made once.
    #[serde(skip)]
    position: std::sync::OnceLock<HashMap<String, u32>>,
}

/// The commands whose next name is the one they define: the defined name stands right after
/// the command (`\\newcommand{\\x}`, `\\cs_new:Npn \\x`) on its line in at least half of its
/// definitions. A command defining a name it was not given (`\\DeclareOption`) is none.
/// `path` gives a file's path, or none to skip it. A definer that also defines prefixed names
/// (`\\newenvironment{x}` defines `\\x` and `\\endx`, ltdefns.dtx) is listed again as `newenvironment end`.
pub fn written(
    defs: &crate::fixed::Chunked<crate::analysis::facts::Definition>,
    interner: &crate::engine::tex::Interner,
    path: impl Fn(crate::engine::tex::FileId) -> Option<String>,
) -> Vec<String> {
    // Each file's commands with the name after them, by line: the kernel writes 20000 of them.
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
        // a name no file can write as one control word (ltcmd's `\x code`) is the definer's own
        // helper, made from the given name: it says nothing of where the definer puts that name
        if name.contains(' ') {
            continue;
        }
        let here = pairs.get(&def.span.line);
        let next = here.is_some_and(|pairs| pairs.contains(&(by.clone(), name.to_string())));
        // a name the call made from its given one: the prefix it put before it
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
    // a prefix the definer puts in at least half of its calls that name one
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

/// Each control sequence with the name after it, past `{`, `*` and spaces (`\\newcommand*{\\x}`),
/// or the word braced right after it (`\\newenvironment{align*}`), and the place of its token.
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
            // a control character or a bad byte makes no name anyone types
            Tok::Cs(name) => {
                let name = names.name(name);
                (!name.contains(|c: char| c.is_control() || c == '\u{fffd}')).then(|| (i, cmd, name.to_string()))
            }
            // a word of letters and others closed right after it: no argument made of code
            Tok::Chr(_, Catcode::Letter | Catcode::Other) if braced => {
                let word = letters(tokens[k..].iter());
                let end = k + word.chars().count();
                matches!(tokens.get(end)?.tok, Tok::Chr(_, Catcode::End)).then_some((i, cmd, word))
            }
            _ => None,
        }
    })
}

/// The definers of a run: the kernel's, those its packages use, and `extra` from `conventions.definers`.
pub fn definers(analysis: &crate::analysis::machine::Analysis, extra: &[String]) -> Vec<String> {
    let path = |file: crate::engine::tex::FileId| {
        (!analysis.project_file(file)).then(|| analysis.files.get(usize::from(file)).map(|f| f.path.clone())).flatten()
    };
    let mut out = written(&analysis.facts.defs, &analysis.interner, path);
    out.extend(analysis.format.iter().flat_map(|f| f.definers.iter().cloned()));
    // written as in a document (`\\defmacro`) or as the index keeps them
    out.extend(extra.iter().map(|d| d.trim_start_matches('\\').to_string()));
    out.sort();
    out.dedup();
    out
}

impl Exports {
    /// The index for `roots`, cached while the trees are unchanged.
    pub fn of(roots: &[PathBuf], cache: Option<&Path>, definers: &[String], limits: &Limits) -> Exports {
        let stamps = crate::caches::distribution::stamps_for(roots, cache);
        let file = cache.map(|dir| {
            // one file per set of definers: documents with other packages would replace each other's index
            let mut joined: String = roots.iter().map(|r| r.display().to_string()).collect();
            definers.iter().for_each(|d| _ = write!(joined, "\0{d}"));
            dir.join(format!("exports-v{VERSION}-{:08x}.postcard", crate::caches::format::digest(joined.as_bytes())))
        });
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
        // pgf's and TikZ's libraries, which declare arrow tips, shapes and keys
        let code = crate::caches::distribution::files_with(roots, ".code.tex");
        let library =
            |(name, _): &&(String, PathBuf)| name.starts_with("tikzlibrary") || name.starts_with("pgflibrary");
        found.extend(code.iter().filter(library).cloned());
        let position: HashMap<String, u32> =
            found.iter().enumerate().map(|(i, (name, _))| (name.clone(), i as u32)).collect();
        let code: HashMap<String, PathBuf> = code.into_iter().collect();
        let definers: HashSet<&str> = definers.iter().map(String::as_str).collect();
        // Reading them all is what a first lint waits for: each file alone, then merged in the files' order.
        let encoding = crate::engine::source::encoding();
        let read = crate::util::parallel(limits.workers(READERS), &found, |(name, path)| {
            crate::engine::source::with(encoding, || FileNames::read(name, path, &code, &definers))
        });
        for (i, ((name, _), names)) in found.iter().zip(read).enumerate() {
            exports.files.push(name.clone());
            let FileNames { defined, inner, mentioned, loaded } = names.unwrap_or_default();
            for (into, names) in
                [(&mut exports.defines, defined), (&mut exports.inner, inner), (&mut exports.mentions, mentioned)]
            {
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
        // the OpenType math fonts (`\setmathfont`): one file a family, its regular face where it has one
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

    /// The names declared as `kind` (`arrow`), each with the files that declare it.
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

    /// Files that, with what they load, define most of `names`: most first,
    /// then classes, then fewer files loaded.
    pub fn providers(&self, names: &[String]) -> Vec<(String, usize)> {
        let wanted: Vec<HashSet<u32>> = names
            .iter()
            .map(|n| self.defines.get(n).map(|f| f.iter().copied().collect()).unwrap_or_default())
            .collect();
        // bounds the walk up the loaders: past it a provider may be missed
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

    /// The `n` packages loaded most often by others.
    pub fn most_loaded(&self, n: usize) -> Vec<String> {
        let count = self.load_counts();
        let mut order: Vec<usize> = (0..self.files.len()).filter(|&i| self.files[i].is_package_file()).collect();
        order.sort_by(|&a, &b| count[b].cmp(&count[a]).then(self.files[a].cmp(&self.files[b])));
        order.into_iter().take(n).map(|i| self.files[i].without_sty().to_string()).collect()
    }

    /// How many files load each file, counted once; the shipped index brings the counts (`file#n`).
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

    /// How many files load `file` themselves.
    pub fn load_count(&self, file: &str) -> usize {
        self.position().get(file).map_or(0, |&i| self.load_counts()[i as usize])
    }

    /// How widely `name` is used, as far as the installation says: the loads of the most loaded file defining it.
    pub fn fame(&self, name: &str) -> usize {
        let count = self.load_counts();
        self.definers_of(name).map(|f| count[f as usize]).max().unwrap_or(0)
    }

    /// The files defining `name`, those that do so outside a group where some do ([`Exports::inner`]).
    fn definers_of(&self, name: &str) -> impl Iterator<Item = u32> + '_ {
        let all = self.defines.get(name).map_or(&[][..], Vec::as_slice);
        let inner = self.inner.get(name).map_or(&[][..], Vec::as_slice);
        let inner = if inner.len() < all.len() { inner } else { &[] };
        all.iter().copied().filter(move |f| !inner.contains(f))
    }

    /// The package defining `name` itself, the one most files load (directly or through others)
    /// when several do: the likely provider (`graphics` for `\includegraphics`, not adjustbox).
    pub fn provider(&self, name: &str) -> Option<String> {
        let best = (self.definers_of(name))
            .filter(|&f| self.package(f))
            .map(|f| (self.users(f), std::cmp::Reverse(&self.files[f as usize]), f))
            .max()?;
        Some(self.files[best.2 as usize].clone())
    }

    /// The packages that may provide `name`, most loaded first: those defining it, and those loading
    /// one of them directly, which may change how its call reads its arguments (graphicx).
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

    /// The packages naming `name` after a command the index knows as no definer, and loaded by more
    /// files than `pick` ([`Exports::package_for`]'s), most loaded first. A run of each says whether it defines it.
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

    /// The package `package` is a part of, the one documents load to get it: it always loads `package`, changes its
    /// inside, and is loaded far more (graphicx for graphics, soul for soul-ori, caption for caption3).
    pub fn whole(&self, package: &str) -> Option<&str> {
        let own = self.position().get(&package_file(package))?;
        self.wholes.get(own).map(|f| f.without_sty())
    }

    /// [`Exports::whole`] of every package that has one, from the loads each file makes whatever its options (`firm`).
    /// It defines a name again that only files building on the part define: a package that merely uses another
    /// (geometry and keyval) does not.
    fn parts(&self, firm: &[Vec<u32>]) -> HashMap<u32, String> {
        /// How many times as many files load the whole as load the part themselves.
        const FAR: usize = 4;
        let count = self.load_counts();
        // each part's candidates, and the files building on it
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
                // an old release beside it (`graphics-2017-06-25.sty`) is no other definer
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

    /// The other packages defining `name` themselves, and every name `package` defines plus more,
    /// so each fits where `package` does (xcolor for color's `\\textcolor`). Most loaded first.
    pub fn wider(&self, package: &str, name: &str) -> Vec<String> {
        let Some(&own) = self.position().get(&package_file(package)) else { return Vec::new() };
        if let Some(shipped) = self.replaced.get(&own) {
            return shipped.iter().map(|f| f.without_sty().to_string()).collect();
        }
        // a name of its own alone: no other package defines all it does
        let widths = self.widths();
        if widths[own as usize].1 {
            return Vec::new();
        }
        let definers = self.defines.get(name).into_iter().flatten().copied();
        let mut fits: Vec<u32> = definers
            .filter(|&f| f != own && self.package(f))
            // one that requires `package` itself builds on it, it does not replace it (tcolorbox loads
            // tikz); a load further down may hang on an option (xcolor's `table` loads colortbl, color)
            .filter(|&f| !self.loads[f as usize].contains(&own))
            // more than `package`: a copy of it (`color-ltx`) is no other choice
            .filter(|&f| widths[f as usize].0 > widths[own as usize].0)
            .collect();
        // one that lacks any of its names is out; most have none, and the index is read only for the few that do
        for (_, files) in self.defines.iter().filter(|(n, files)| files.contains(&own) && writable(n)) {
            if fits.is_empty() {
                break;
            }
            fits.retain(|f| files.contains(f));
        }
        if fits.is_empty() {
            return Vec::new();
        }
        // a file another one loads is that one's part (xcolor's rollback copy `xcolor-2022-06-12`)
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

    /// Whether `file` is a package to load by its name: no old release kept beside it for LaTeX's
    /// rollback (ltpkgrollback names those `⟨package⟩-⟨date⟩.sty`: `graphics-2017-06-25.sty`).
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

    /// How many files load the file named `file` (`x.sty`), directly or through others; 0 for one not indexed.
    pub fn users_of(&self, file: &str) -> usize {
        self.position().get(file).map_or(0, |&f| self.users(f))
    }

    /// How many files load `file`, directly or through others.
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

    /// The names a document can write (no `@` or `_`), each with the file to load: [`Exports::package_for`]'s
    /// package, else the library declaring it. The playground ships this ([`Exports::of_names`]), since
    /// the browser has no installation. Up to `alternatives` other providers ([`Exports::candidates`])
    /// are tried for a call the usual one rejects (graphics' `\includegraphics[width=…]`). `=name` stands for every
    /// other package and class that defines it.
    pub fn names(&self, alternatives: usize) -> Vec<(String, String)> {
        let mut out: Vec<(String, String)> = (self.defines.iter())
            .filter(|(name, _)| !name.contains(['@', '_']))
            .flat_map(|(name, files)| {
                // a library, or a font that declares itself (an OpenType math font)
                let library = || {
                    let own = |f: &&String| f.ends_with(".code.tex") || f.ends_with(".otf");
                    files.iter().map(|&f| &self.files[f as usize]).find(own).cloned()
                };
                // a class's own name is its, though packages define it too; one of classes alone stays with each (`=`)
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
                // an alternative is marked `+`: tried for a call the usual one rejects, never offered first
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

    /// The index of [`Exports::names`], one file a line: `file<TAB>name<TAB>name…`, `#n` after the file how many load it.
    /// After the count its whole and the packages that replace it: `graphics.sty#46#graphicx.sty`,
    /// `color.sty#178##xcolor.sty,…`. Each name has one defining file, and `#om` after it the arguments it reads (`#`:
    /// none; no `#`: not known); `+name` names another package that may provide it, `=name#om` another file that defines
    /// it. A fourth part of the head is what the file always loads: `article.sty#0###fix-cm.sty`.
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
                // another package that may provide it ([`Exports::names`]' alternatives)
                if let Some(name) = name.strip_prefix('+') {
                    exports.alternatives.entry(name.to_string()).or_default().push(i);
                    continue;
                }
                if let Some((name, args)) = name.strip_prefix('~').and_then(|n| n.split_once('#')) {
                    exports.under.entry(name.to_string()).or_default().push((i, args.to_string()));
                    continue;
                }
                // (`=` alone is the accent `\=`)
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

    /// The names `keep` takes; `pair` asks for `end⟨name⟩` too, so the name is an environment's.
    pub fn named(&self, keep: impl Fn(&str) -> bool, pair: bool) -> Vec<String> {
        (self.defines.keys())
            .filter(|n| keep(n) && (!pair || self.defines.contains_key(&format!("end{n}"))))
            .cloned()
            .collect()
    }

    /// [`Exports::of_names`] of the lines of `text` that say what a load of `files` brings and which file `names` are of:
    /// of 3 MB a few dozen lines, so what a document is offered before its first run waits for no whole index.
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
                // the packages that may stand for it ([`Exports::whole`], [`Exports::wider`])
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

    /// The arguments a call of `name` reads once `package` (or a file it loads) is read, as the shipped index's trials
    /// showed them: letters, `None` where it has none, which is no "takes none".
    pub fn arguments(&self, name: &str, package: &str) -> Option<&str> {
        let own = LOADED.iter().find_map(|ext| self.position().get(&format!("{package}.{ext}")).copied());
        let under = self.under.get(name).and_then(|u| u.iter().find(|(f, _)| Some(*f) == own));
        if let Some((_, args)) = under {
            return Some(args);
        }
        let known = self.takes.get(name)?;
        let reach = own.map(|f| self.brings(f)).unwrap_or_default();
        let of = known.iter().find(|(f, _)| Some(*f) == own).or_else(|| known.iter().find(|(f, _)| reach.contains(f)));
        // the shipped index names one file a name, its package's own; another definer's say nothing of it
        let first = self.defines.get(name).filter(|_| self.definers.is_empty()).and_then(|f| f.first());
        let itself = self.also.get(name).zip(own).is_some_and(|(also, f)| also.contains(&f));
        let only = || known.iter().find(|(f, _)| Some(f) == first && !itself);
        of.or_else(only).map(|(_, args)| args.as_str())
    }

    /// The names `keep` takes that one of `files` (packages, a class), or what it always loads, defines for good, each
    /// with that package or class and the arguments it reads, `None` where a definer there shows none or another number
    /// (`pair`: environments only). By name.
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
            // no `+name`: that file may only load a definer, on an option (xcolor's `table`, etoolbox's etex)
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

    /// The names `keep` takes that a load of `files` lets a call read otherwise than before it, each with the arguments
    /// it reads then: `None` where they, or what they load, define it and no trial says what it takes. A name they
    /// only may define (inside a group, on an option) is such a one. A class says the kernel's too (`~name`).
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

    /// The arguments `file` itself says `name` reads.
    pub fn arguments_in(&self, name: &str, file: &str) -> Option<&str> {
        let file = self.position().get(file)?;
        self.takes.get(name)?.iter().find(|(f, _)| f == file).map(|(_, args)| args.as_str())
    }

    /// Whether a file defines `name`.
    pub fn defined(&self, name: &str) -> bool {
        self.defines.contains_key(name) || self.also.contains_key(name)
    }

    /// The files that always load others, each with those: what a load of them brings ([`Exports::brought`]).
    pub fn loading(&self) -> impl Iterator<Item = (&str, Vec<&str>)> {
        let name = |f: &u32| self.files[*f as usize].as_str();
        (self.files.iter().zip(&self.always))
            .filter(|(_, loads)| !loads.is_empty())
            .map(move |(f, loads)| (f.as_str(), loads.iter().map(name).collect()))
    }

    /// The class `name` is of where no package is worth loading for it (`\\chapter`, book's): no package defines it, or
    /// fewer packages than classes do and each is read by no other file or by one class alone, whose part it is
    /// (gridslides.sty and its `\\let\\chapter\\undefined`). Of several the one most files build on.
    pub fn class_for(&self, name: &str) -> Option<String> {
        self.classes_for(name).into_iter().next()
    }

    /// Every class `name` is of ([`Exports::class_for`]), the one most files build on first.
    pub fn classes_for(&self, name: &str) -> Vec<String> {
        let count = self.load_counts();
        let class = |f: &u32| self.files[*f as usize].is_class_file();
        let also = self.also.get(name).into_iter().flatten().copied();
        let (classes, others): (Vec<u32>, Vec<u32>) = self.definers_of(name).chain(also).partition(class);
        // the shipped index names the file a name is of first ([`Exports::names`])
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

    /// The classes that load every one of `packages`, without those that build on another of them, the most used first.
    /// One that loads the file `own` is no answer to what `own` needs, unless every class with `own` builds on it.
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

    /// The names `keep` takes that are a class's ([`Exports::class_for`]), each with it (`pair`: environments only).
    pub fn classed(&self, keep: impl Fn(&str) -> bool, pair: bool) -> Vec<(String, String)> {
        let names = self.defines.keys().chain(self.also.keys().filter(|n| !self.defines.contains_key(*n)));
        let names = names.filter(|n| keep(n) && (!pair || self.defined(&format!("end{n}"))));
        names.filter_map(|n| Some((n.clone(), self.class_for(n)?))).collect()
    }

    /// Every name the installation defines, with the files that define it: packages, classes and code files.
    pub fn every(&self) -> impl Iterator<Item = (&str, Vec<&str>)> {
        (self.defines.iter()).map(|(n, fs)| (n.as_str(), fs.iter().map(|&f| self.files[f as usize].as_str()).collect()))
    }

    /// The package (`.sty`) to load for `name`: of those defining it with what they load
    /// ([`Exports::providers`]), the one other files load most, the one loading least on a tie.
    /// A code file's own package comes first, then the most loaded package defining it itself
    /// ([`Exports::provider`]): `tikzpicture` is tikz's, not forest's (which patches it).
    pub fn package_for(&self, name: &str) -> Option<String> {
        if self.class_for(name).is_some() {
            return None;
        }
        // a code file a package of its name inputs (pgf's `tikz.code.tex`, read by `tikz.sty`) is that package's
        let code = self.defines.get(name)?.iter().map(|&f| self.files[f as usize].as_str());
        let code = code.filter(|f| !f.is_package_file() && !f.is_class_file());
        let own = code.filter_map(|f| f.split('.').next().map(package_file));
        if let Some(own) = own.into_iter().find(|s| self.position().contains_key(s)) {
            return Some(own.without_sty().to_string());
        }
        // a package that defines it itself before one that only loads it: `\includegraphics` is
        // graphics', not tikz's, which loads it through graphicx and is loaded more
        if let Some(own) = self.provider(name) {
            return Some(own.without_sty().to_string());
        }
        let at = |f: &str| self.load_count(f);
        let stys = self.providers(&[name.to_string()]).into_iter().filter(|(f, _)| f.is_package_file());
        // `providers` puts files that load fewer first: the first of the most loaded wins a tie
        let best = stys.enumerate().max_by_key(|(i, (f, _))| (at(f), std::cmp::Reverse(*i)))?;
        Some(best.1.0.without_sty().to_string())
    }

    /// Whether `file` loads `other`, directly or through what it loads.
    pub fn reaches(&self, file: &str, other: &str) -> bool {
        let at = |n: &str| self.position().get(n).copied();
        at(file).zip(at(other)).is_some_and(|(a, b)| a != b && self.reach(a).contains(&b))
    }

    /// `file` and what it always loads, transitively.
    fn brings(&self, file: u32) -> HashSet<u32> {
        closure(&self.always, vec![file], usize::MAX)
    }

    /// `file` and what it loads, transitively.
    fn reach(&self, file: u32) -> HashSet<u32> {
        closure(&self.loads, vec![file], usize::MAX)
    }
}

/// A name a load brings, with the package or class that does and the arguments it reads ([`Exports::brought`]).
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Brought {
    pub name: String,
    pub package: String,
    pub args: Option<String>,
}

/// The files `queue` leads to over `next`, themselves included, at most `cap`.
fn closure(next: &[Vec<u32>], mut queue: Vec<u32>, cap: usize) -> HashSet<u32> {
    let mut seen: HashSet<u32> = HashSet::default();
    while let Some(f) = queue.pop() {
        if seen.len() < cap && seen.insert(f) {
            queue.extend(next[f as usize].iter().copied());
        }
    }
    seen
}

/// Whether the text of `file` defines `name` with one of `definers`. Names are read once per
/// process for each set of definers, so one run's findings never answer another's.
pub fn defined_in(file: &Path, definers: &HashSet<&str>, name: &str) -> bool {
    type Names = std::sync::Arc<HashSet<String>>;
    // By the text's print: a file edited while a server runs is read again.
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

/// The names `text` defines with one of `definers` (the run's, [`definers`]), as the index reads a package.
pub fn defines(text: &str, definers: &HashSet<&str>) -> Vec<String> {
    scan(text, definers).0
}

/// The run of letters and other characters `tokens` starts with.
fn letters<'a>(tokens: impl Iterator<Item = &'a crate::engine::tex::Token>) -> String {
    use crate::engine::tex::{Catcode, Tok};
    tokens
        .map_while(|t| match t.tok {
            Tok::Chr(c, Catcode::Letter | Catcode::Other) => Some(c),
            _ => None,
        })
        .collect()
}

/// Whether a document writes `name`: no letter of a package's inside.
fn writable(name: &str) -> bool {
    !name.contains(['@', '_', ':'])
}

/// What [`scan`] reads: names defined, files loaded, each with whether it always is ([`levels`]), names mentioned, and
/// those of the defined names a definition outside every group makes. What a name's call reads no text says: only a
/// call on trial does ([`crate::analysis::probe::takes`]).
type Scanned = (Vec<String>, Vec<(String, bool)>, Vec<String>, HashSet<String>);

/// Of each token: outside every group, and outside every switch's branches. A brace may be swallowed by category
/// changes, so depth is the smaller of the groups open before and closed after.
fn levels(tokens: &[crate::engine::tex::Token], names: &crate::engine::tex::Interner) -> Vec<(bool, bool)> {
    use crate::engine::tex::{Catcode, Tok};
    let is = |at: usize, of: &[&str]| tokens[at].cs().is_some_and(|cs| of.contains(&names.name(cs)));
    let switches: HashSet<crate::engine::tex::Sym> =
        (1..tokens.len()).filter(|&i| is(i - 1, &["newif"])).filter_map(|i| tokens[i].cs()).collect();
    // per token, the ends after it that no begin after it matches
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
    // the conditionals open outside groups, true for a switch
    let (mut open, mut depth): (Vec<bool>, usize) = (Vec::new(), 0);
    let mut out = Vec::with_capacity(tokens.len());
    for (i, t) in tokens.iter().enumerate() {
        let outer = depth.min(closed[i]) == 0;
        out.push((outer, outer && !open.contains(&true)));
        match t.tok {
            Tok::Chr(_, Catcode::Begin) => depth += 1,
            // one group closed too often leaves the file's own level, not a level below it
            Tok::Chr(_, Catcode::End) => depth = depth.saturating_sub(1),
            Tok::Cs(cs) if outer => {
                let name = names.name(cs);
                // `\\newif\\ifx`, `\\let\\ifx`, and `\\ifthenelse{` open none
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

/// The most threads reading the index's files: beyond, the merge and the disk bound it.
const READERS: usize = 8;

/// What one file of the index says.
#[derive(Default)]
struct FileNames {
    defined: Vec<String>,
    /// Those of `defined` made only inside another definition.
    inner: Vec<String>,
    mentioned: Vec<String>,
    /// Each file it loads, and whether it always does.
    loaded: Vec<(String, bool)>,
}

impl FileNames {
    /// The names of the file `name` at `path`, none where it cannot be read. `code`: the code files by name.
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
        // what the code files it inputs define is the package's own, as far as they input more
        let mut inputs: Vec<String> =
            loaded.iter().map(|(l, _)| l).filter(|l| l.ends_with(".code.tex")).cloned().collect();
        let mut seen: HashSet<String> = HashSet::default();
        while let Some(input) = inputs.pop() {
            let Some(path) = code.get(&input).filter(|_| seen.insert(input.clone())) else { continue };
            let Ok(bytes) = crate::util::read(path) else { continue };
            let (more, also, _, out) = scan(&String::from_utf8_lossy(&bytes), definers);
            defined.extend(more);
            outer.extend(out);
            inputs.extend(also.into_iter().map(|(l, _)| l).filter(|l| l.ends_with(".code.tex")));
        }
        // a declared `arrow:Kite` is no definition, wherever it stands
        let inner = defined.iter().filter(|n| !outer.contains(*n) && !n.contains(':')).cloned().collect();
        Some(FileNames { defined, inner, mentioned, loaded })
    }
}

/// Names defined after one of `definers`, files loaded, and the names a document can write that
/// stand after another command that starts its line.
fn scan(text: &str, definers: &HashSet<&str>) -> Scanned {
    use crate::engine::tex::Tok;
    let (tokens, names) = tokenize(text);
    // `newenvironment end`: the definer also makes `end` + the name ([`written`])
    let mut made: HashMap<&str, Vec<&str>> = HashMap::default();
    for d in definers {
        let (by, prefix) = d.split_once(' ').unwrap_or((d, ""));
        made.entry(by).or_default().push(prefix);
    }
    made.values_mut().for_each(|p| p.sort_unstable());
    // the command each line starts with: where a package's definitions stand
    let mut first: HashMap<u32, Option<crate::engine::tex::Sym>> = HashMap::default();
    for t in &tokens {
        first.entry(t.span.line).or_insert(if let Tok::Cs(cs) = t.tok { Some(cs) } else { None });
    }
    // a primitive that is no definer defines nothing (`\ifx\undefined`)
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
                // a code file the package reads as its own text (`tikz.sty`'s `\input{tikz.code.tex}`)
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

/// The kinds of names a pgf or TikZ library declares besides macros, as [`declared`] records them.
pub const DECLARED: [&str; 3] = ["arrow", "shape", "key"];

/// The names a pgf or TikZ library declares besides macros: arrow tips (`\pgfdeclarearrow{name = Kite, …}`),
/// shapes (`\pgfdeclareshape{x}`) and keys (`/pgf/text mark/as node/.style`), each by its kind and the word an
/// error names (`arrow:Kite`, `key:as node`: a key path's last part). Never the bare word: it shares the names of
/// macros, and the key `as node` made pgflibraryplotmarks the provider of tikz's `\node`.
fn declared(text: &str) -> Vec<String> {
    static FORMS: std::sync::LazyLock<[regex::Regex; 3]> = std::sync::LazyLock::new(|| {
        [
            regex::Regex::new(r"\\pgfdeclarearrow\s*\{\s*name\s*=\s*([^,}]+?)\s*[,}]").expect("arrow regex"),
            regex::Regex::new(r"\\pgfdeclareshape\s*\{([^}]+)\}").expect("shape regex"),
            // a key's whole path, from the start of its line, a brace or a comma, up to its handler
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

/// Whether a package's text sets math fonts: it declares the symbol fonts letters, operators or
/// large symbols come from (fntguide § 4.4), as newtxmath, eulervm and mathpazo do.
fn math_font(text: &str) -> bool {
    static FORM: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"\\DeclareSymbolFont\s*\{\s*(?:letters|operators|largesymbols)\s*\}")
            .expect("math font regex")
    });
    FORM.is_match(text)
}

/// An OpenType font's family and whether the file is its regular face, when it has a `MATH` table.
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

/// The text of the group after `[options]` that `tokens` start with. A name in it, which a
/// macro makes, stays a backslash that matches no file.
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
    /// Bug: the `^^M` in hyperref's `{^^M}` swallowed its `}`, `\autoref` was no definition of hyperref's, and lwarp's
    /// copy was tried in its place.
    #[test]
    fn a_brace_the_reading_loses_leaves_later_definitions_at_the_top() {
        let text = "\\gdef\\lost{^^M}\n\\def\\top{a}\n{\\def\\grouped{b}}\n";
        let (.., outer) = super::scan(text, &["def", "gdef"].into_iter().collect());
        assert!(outer.contains("top") && !outer.contains("grouped"), "{outer:?}");
    }

    /// What a scan reads, its loads without their levels.
    fn names((defined, loaded, mentioned, _): super::Scanned) -> (Vec<String>, Vec<String>, Vec<String>) {
        (defined, loaded.into_iter().map(|(name, _)| name).collect(), mentioned)
    }

    /// The arguments of a name come with the shipped index, where a call on trial showed them, and never from a
    /// definition's text: `\\newcommand{\\a}[1]{\\b}` reads on where `\\b` does. A kernel name that only a class lets
    /// one call (`~caption` under article.cls) is that class's to say. Pins `\\tikzset`, written bare by its
    /// parameter text, and `\\caption` written bare before a first run.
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
        // with a text's files: the class's trial, unless a package loaded beside it (may) define the name itself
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
        // the shipped index says "takes none" too, apart from "not known"
        let ships = super::Exports::of_names("x.sty#1\tone#om\ttwo#\tthree\n");
        let of = |n: &str| ships.arguments(n, "x");
        assert_eq!([of("one"), of("two"), of("three")], [Some("om"), Some(""), None]);
        let e2 = super::Exports::of_names("rare.sty\tgeografi\ngeometry.sty#90\tgeometry\n");
        assert_eq!([e2.fame("geometry"), e2.fame("geografi")], [90, 0], "the shipped counts");
        let x = super::Brought { name: "one".into(), package: "x".into(), args: Some("om".into()) };
        assert_eq!(e.brought(&["x.sty".into()], |n| n.contains('o') && n.ends_with('e'), false), [x]);
    }

    /// The names a file defines depend on the definers asked with: a run that knows `\newcommand`
    /// finds `\a`, which a run knowing only `\def` misses. Pins a memo keyed by the file alone.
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

    /// Bug: `\\xspace` typed or pasted added hyperref, which lets it to something else for bookmarks and is loaded more
    /// than xspace.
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

    /// A control character or bad byte after a backslash is no macro name, so the names table
    /// (`satex query exports`) must not print one. Pins `\<tab>` and `\<U+FFFD>` listed as names.
    #[test]
    fn unprintable_names_are_not_defined() {
        let definers = ["def"].into_iter().collect();
        let (defined, _, _) = names(super::scan("\\def\\\t{}\\def\\\u{fffd}{}\\def\\ok{}", &definers));
        assert_eq!(defined, ["ok"]);
    }

    /// The index depends on the definers, so documents with other packages need other indexes.
    /// Both shared one cache file, so each lint read the whole installation again (700 ms, not 7).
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
        // A store renames a new file into place, and a use only sets the time: the file itself tells them apart.
        #[cfg(unix)]
        let written = |m: &std::fs::Metadata| std::os::unix::fs::MetadataExt::ino(m);
        #[cfg(not(unix))]
        let written = |m: &std::fs::Metadata| m.len();
        let files = || {
            let all = std::fs::read_dir(&cache).unwrap().flatten();
            // the index files, as pruning counts them: a `.used.lock` beside one is no cache entry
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

    /// Pins pgflibraryplotmarks' key `/pgf/text mark/as node/.style` indexed as the name `node`, so Insert ▸ Draw a
    /// figure loaded it beside tikz for `\\node` and the picture broke.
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

    /// A name right after a line-starting command the index knows as no definer is a candidate,
    /// not a definition (url's `\\DeclareUrlCommand\\url`). Pins the index losing url.sty for `\\url`.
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

    /// The playground's index ships one file per name, plus `+name` for other providers. Pins graphicx
    /// missing as a candidate for `\\includegraphics[width=…]`, and an alternative becoming the usual provider.
    /// A package fits where another does when it defines the name and all the other defines, without
    /// requiring it (xcolor for color's `\\textcolor`). Pins tcolorbox loaded for a TikZ picture.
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

    /// A package another one always loads, changes inside and is loaded far more than is that one's part (graphics of
    /// graphicx). One that only uses it (geometry and keyval), or that an option loads (hyperref and backref), is not
    /// the whole. Pins graphicx named in a setting for four commands, and `\\hl` loading soul-ori.
    #[test]
    fn a_part_is_loaded_through_its_whole() {
        let files = ["part.sty", "part-2017-06-25.sty", "whole.sty", "user.sty", "option.sty", "a.sty"];
        let mut e = super::Exports { files: files.map(String::from).to_vec(), ..Default::default() };
        // each of the rest is loaded by eight files, `part` by three and by those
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

    /// A load in an option's code or in a branch of the file's own switch does not always happen; one after a test of
    /// the format does (soul's `\\ifx\\documentclass\\@undefined … \\else`).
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

    /// What a load brings: the names a class or package defines, and those of what it always loads, from the shipped
    /// index as well, where each name has one package to load. Bug pinned: `\\subsection` and `\\includegraphics` were
    /// not offered before the first run ended, as the index had no classes and no loads.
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
        // a `+name` may come with an option alone. Without it, a document is offered `\\cellcolor` and etex's names
        assert_eq!(brought("xcolor.sty"), [row("colorlet", "xcolor", "omm")]);
        assert_eq!(brought("graphicx.sty"), [row("includegraphics", "graphicx", "soom")]);
        assert_eq!(e.arguments("includegraphics", "graphicx"), Some("soom"));
        assert!(e.defines.contains_key("=") && !e.defines.contains_key("maketitle"));
    }

    /// A name is a class's where packages nobody loads define it too, and is offered with that class, not with a load.
    /// Bugs pinned: `\\chapter` and `\\section` offered with `\\usepackage{book}` and achemso.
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
        // a class's own part is no package to load. Bug pinned: gridslides.sty, which lets `\\chapter` to nothing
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
        // the shipped index knows arguments from calls on trial. One definer's are not another's. Bug pinned:
        // glossaries' `\\entryname` with apacdoc's `[1]`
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

    /// The few lines a document needs say what the whole index says of its loads and of the names asked for.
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

    /// `\\newenvironment{align}` defines `\\align` and `\\endalign` (ltdefns.dtx), learned from runs as
    /// `newenvironment` and `newenvironment end`. Pins amstex's `\\def\\align` alone offering `align`.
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

    /// A package file of any shape is scanned for what it defines.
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
