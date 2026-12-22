//! The footprint of a package or class file in a run: what loading it did to the state, as sets
//! over names. Two loads whose footprints do not meet (no name one writes that the other reads
//! or writes) commute, so every question about interference, an interface or a TeX Live range
//! is a question about footprints.
//!
//! The run notes it, with no spelling test: [`crate::engine::env::Env::watch_begin`] keeps, per
//! file being loaded, the parts of each name read before the file wrote it for good, and the
//! parts written. A package cache stores and serves the same record with each segment.

use std::collections::{BTreeMap, BTreeSet};

use crate::analysis::machine::Analysis;
use crate::engine::builtins::{DefMode, OccKind};
use crate::engine::env::ReadKind;
use crate::engine::tex::{FileId, Meaning, Sym, Tok};

/// What a file knew of a name when it first wrote it.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, serde::Serialize, serde::Deserialize)]
pub enum Guard {
    /// Nothing: `\def`, `\let`, `\gdef`. The last load wins.
    Blind,
    /// Whether it was defined, or what kind of meaning it had: `\newcommand`, `\providecommand`,
    /// `\@ifundefined`. On a name already defined it errors, skips or goes another way.
    Test,
    /// Its text or value: a patch, a `\let\old\x` before `\def\x`, an append.
    Text,
    /// The write was made after the file's load (a hook, a command's body): not watched.
    Later,
}

/// The parts of a name a load read ([`ReadKind`]), as the questions a conflict asks.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Parts {
    /// Whether it is defined, or which kind its meaning is.
    pub test: bool,
    /// The meaning itself: it was expanded, executed, copied or compared.
    pub text: bool,
    pub value: bool,
}

impl Parts {
    /// A name read only to link the dependency graph ([`ReadKind::Defs`]) was not read by TeX, and
    /// one in skipped text ([`ReadKind::Skip`]) not by the file: TeX looks there for conditionals alone.
    fn of(bits: u8) -> Option<Parts> {
        let has = |kinds: &[ReadKind]| kinds.iter().any(|k| bits & k.bit() != 0);
        let parts = Parts {
            test: has(&[ReadKind::Defined, ReadKind::Shape, ReadKind::Kept]),
            text: has(&[ReadKind::Meaning, ReadKind::Copy]),
            value: has(&[ReadKind::Value]),
        };
        (parts != Parts::default()).then_some(parts)
    }

    /// Of a write of the meaning, or of the value alone: an assignment asks what kind the name
    /// is, which tells nothing of what it held.
    fn guard(self, meaning: bool) -> Guard {
        match self {
            Parts { value: true, .. } => Guard::Text,
            Parts { text: true, .. } if meaning => Guard::Text,
            Parts { test: true, .. } if meaning => Guard::Test,
            _ => Guard::Blind,
        }
    }
}

#[derive(Clone, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub struct Write {
    /// Without its backslash.
    pub name: String,
    /// The definition's tag (`macro`, `count`, `option`, …). None: no definition of the file's
    /// own text, only an assignment or a definition a command it called made.
    pub kind: Option<String>,
    pub guard: Guard,
    /// What it had read of the name by then.
    pub read: Parts,
    /// The meaning changed, not only the value.
    pub meaning: bool,
    /// Made on every path.
    pub certain: bool,
    /// Of the last text the file gave it: equal digests are the same definition.
    pub digest: Option<u64>,
    pub public: bool,
    /// The line of its last definition in the file.
    pub line: Option<u32>,
}

#[derive(Clone, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub struct Loaded {
    pub name: String,
    pub class: bool,
    pub options: Vec<String>,
    /// `\RequirePackage{p}[date]`.
    pub required: Option<String>,
    pub certain: bool,
}

#[derive(Clone, PartialEq, Eq, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Footprint {
    /// `\ProvidesPackage{name}[date version]`, as the file says it.
    pub provides: Option<(String, Option<String>)>,
    /// What the file, its `\input` files and the commands they called wrote. By name. Names of numbered registers (allocation slots) are no names: see `allocs`.
    pub writes: Vec<Write>,
    /// Names read before the file wrote them, by name. None: the load was not watched to its end.
    pub reads: Option<Vec<(String, Parts)>>,
    /// Names in the bodies and hook code the file wrote that it does not define: read when
    /// they run, not at load.
    pub mentions: Vec<String>,
    /// Prefix and suffix of names it formed from text the run does not know.
    pub patterns: Vec<(String, String)>,
    pub loads: Vec<Loaded>,
    pub options: Vec<String>,
    /// Characters whose category code it changed, as the occurrence says them.
    pub catcodes: Vec<String>,
    /// Registers it allocated, per kind.
    pub allocs: Vec<(String, u32)>,
    /// The run reached the end, read the whole kernel and followed all of the file. Only then
    /// what the footprint lacks is absent.
    pub settled: bool,
}

/// Whether a name (without its backslash) is one a document or a package author writes: no `@`
/// internals, no expl3 `__` privates, no name with digits, spaces or other characters only
/// `\csname` reaches (`*`: `{tabular*}`).
pub fn writable(name: &str) -> bool {
    !name.is_empty() && !name.contains("__") && name.chars().all(|c| c.is_alphabetic() || matches!(c, '_' | ':' | '*'))
}

/// Whether the name is part of an interface: [`writable`], and not `internal` by the project's
/// conventions.
pub fn public(name: &str, internal: impl Fn(&str) -> bool) -> bool {
    writable(name) && !internal(name)
}

/// Whether the interner's name is one TeX code can write: not a numbered register's slot or
/// another name the analysis makes.
fn written_name(name: &str) -> bool {
    !name.is_empty() && !name.contains(|c: char| c < ' ')
}

impl Footprint {
    /// Of `file` in the run `a`. Every package and class file the run loaded has one.
    pub fn of(a: &Analysis, file: FileId) -> Footprint {
        let name = |sym: Sym| a.interner.name(sym);
        let rows: Vec<_> = a.facts.touched.iter().filter(|(f, _)| *f == file).map(|(_, t)| t).collect();
        let mut read: BTreeMap<Sym, u8> = BTreeMap::new();
        let mut wrote: BTreeMap<Sym, u8> = BTreeMap::new();
        for t in &rows {
            t.reads.iter().for_each(|(sym, bits)| *read.entry(*sym).or_insert(0) |= bits);
            t.writes.iter().for_each(|(sym, bits)| *wrote.entry(*sym).or_insert(0) |= bits);
        }
        let parts = |sym: Sym| read.get(&sym).and_then(|bits| Parts::of(*bits)).unwrap_or_default();
        // The file's unit: its own text and that of its `\input` files. What the kernel's commands
        // wrote for it has no text of its own: only that it was written is known.
        let load = a.facts.loads.iter().find(|l| l.file == Some(file) && l.kind.is_package());
        let mut files = vec![file];
        while let Some(more) = (a.facts.loads.iter())
            .filter(|l| !l.kind.is_package() && files.contains(&l.span.file))
            .find_map(|l| l.file.filter(|f| !files.contains(f)))
        {
            files.push(more);
        }
        let named = |text: &[crate::engine::tex::Token]| {
            let own = text.iter().filter(|t| files.contains(&t.span.file));
            own.filter_map(|t| if let Tok::Cs(sym) = t.tok { Some(sym) } else { None }).collect::<Vec<_>>()
        };
        let mut writes: BTreeMap<&str, Write> = BTreeMap::new();
        let (mut options, mut allocs, mut patterns) = (BTreeSet::new(), BTreeMap::new(), BTreeSet::new());
        let (mut mentions, mut allocated): (BTreeSet<Sym>, BTreeSet<Sym>) = Default::default();
        for d in a.facts.defs.iter().filter(|d| files.contains(&d.span.file)) {
            // A register a name was given: by the kind the name still has (`\newbox` and `\newwrite`
            // give constants, which are not told from any `\chardef`).
            if (d.mode == DefMode::New || d.tag == "register")
                && let Some(Meaning::Register(kind, _)) = a.env.peek(d.name.0).map(|b| &b.meaning)
                && !kind.is_constant()
                && allocated.insert(d.name)
            {
                *allocs.entry(kind.as_str().to_string()).or_insert(0u32) += 1;
            }
            if d.tag == "option"
                && let Some(option) = d.subject
            {
                options.insert(name(option).to_string());
            }
            let spelled = name(d.name);
            if let Some(pattern) = pattern(spelled) {
                patterns.insert(pattern);
                continue;
            }
            if !written_name(spelled) {
                continue;
            }
            if let Some(m) = &d.mac {
                mentions.extend(named(&m.replacement_text));
            }
            let at_load = wrote.get(&d.name).is_some_and(|bits| bits & ReadKind::Meaning.bit() != 0);
            let read = parts(d.name);
            let digest = d.mac.as_ref().map(|m| {
                let mut hash = crate::util::digest::Digest::new();
                hash.put(&(
                    m.arity(),
                    m.long,
                    m.protected,
                    crate::engine::tex::detokenize(&m.replacement_text, &a.interner),
                ));
                hash.0
            });
            let write = writes.entry(spelled).or_insert_with(|| Write {
                name: spelled.to_string(),
                kind: None,
                guard: if at_load { read.guard(true) } else { Guard::Later },
                read,
                meaning: true,
                certain: true,
                digest: None,
                public: public(spelled, |n| a.settings.conventions.is_internal(n)),
                line: None,
            });
            (write.kind, write.digest, write.line) = (Some(d.tag.to_string()), digest, Some(d.span.line));
            write.certain &= d.certain;
        }
        // What the commands it called wrote for it, and what it only assigned.
        for (&sym, &bits) in wrote.iter().filter(|(sym, _)| written_name(name(**sym))) {
            let read = parts(sym);
            writes.entry(name(sym)).or_insert_with(|| Write {
                name: name(sym).to_string(),
                kind: None,
                guard: read.guard(bits & ReadKind::Meaning.bit() != 0),
                read,
                meaning: bits & ReadKind::Meaning.bit() != 0,
                certain: true,
                digest: None,
                public: public(name(sym), |n| a.settings.conventions.is_internal(n)),
                line: None,
            });
        }
        // Tokens of the file in a text that stands at the end: hook code, a patched body.
        for (_, text) in a.env.macros() {
            mentions.extend(named(text));
        }
        let defined = |sym: &Sym| !matches!(a.env.peek(sym.0).map(|b| &b.meaning), None | Some(Meaning::Undefined));
        let mentions = mentions.iter().filter(|sym| !writes.contains_key(name(**sym)) && written_name(name(**sym)));
        // A name no file ever defined is a word of a parameter text or a typo: both are the author's.
        let mentions = mentions.filter(|sym| defined(sym) || a.facts.defs.iter().all(|d| d.name != **sym));
        let own = |o: &&crate::analysis::facts::Occurrence| files.contains(&o.span.file);
        let said = |kind: OccKind| {
            let keys = a.facts.occurrences.iter().filter(own).filter(move |o| o.kind == kind).map(|o| o.key.clone());
            keys.collect::<BTreeSet<_>>().into_iter().collect::<Vec<_>>()
        };
        let ident = a.facts.occurrences.iter().filter(own).find(|o| o.kind == OccKind::Identification);
        let coverage = a.coverage();
        Footprint {
            provides: ident.map(|o| (o.key.clone(), load.and_then(|l| l.provided.clone()).or(o.detail.clone()))),
            mentions: mentions.map(|sym| name(*sym).to_string()).collect::<BTreeSet<_>>().into_iter().collect(),
            reads: (!rows.is_empty()).then(|| {
                let named = read.iter().filter(|(sym, _)| written_name(name(**sym)));
                let all: BTreeMap<&str, Parts> =
                    named.filter_map(|(sym, bits)| Some((name(*sym), Parts::of(*bits)?))).collect();
                all.into_iter().map(|(name, parts)| (name.to_string(), parts)).collect()
            }),
            writes: writes.into_values().collect(),
            patterns: patterns.into_iter().collect(),
            loads: (a.facts.loads.iter().filter(|l| l.span.file == file && l.kind.is_package()))
                .map(|l| Loaded {
                    name: l.name.clone(),
                    class: l.kind != crate::engine::builtins::LoadKind::Package,
                    options: l.options.clone(),
                    required: l.required.clone(),
                    certain: l.certain,
                })
                .collect(),
            options: options.into_iter().collect(),
            catcodes: said(OccKind::Catcode),
            allocs: allocs.into_iter().collect(),
            settled: !rows.is_empty()
                && load.is_some_and(|l| l.certain)
                && coverage.complete()
                && a.format.as_ref().is_none_or(|f| f.complete())
                && !a
                    .facts
                    .diagnostics
                    .iter()
                    .any(|d| d.span.file == file && d.severity == crate::analysis::facts::Severity::Unsupported),
        }
    }

    /// Of every package and class file the run loaded, in the order their loads ended.
    pub fn all(a: &Analysis) -> Vec<(FileId, Footprint)> {
        let mut seen = BTreeSet::new();
        let files = a.facts.touched.iter().map(|(file, _)| *file).filter(|file| seen.insert(*file));
        files.map(|file| (file, Footprint::of(a, file))).collect()
    }

    /// The file a package or class name was loaded from.
    pub fn file(a: &Analysis, name: &str) -> Option<FileId> {
        let found = a.facts.loads.iter().rev().find(|l| l.name == name && l.kind.is_package() && l.file.is_some());
        found.and_then(|l| l.file)
    }
}

/// The prefix and suffix of a name formed around text the run does not know.
fn pattern(name: &str) -> Option<(String, String)> {
    let unknown = |c: char| !c.is_ascii() && crate::engine::tex::unknown_number_chars(c).is_some() || c < ' ';
    let first = name.find(unknown)?;
    let last = name.rfind(unknown)?;
    let after = last + name[last..].chars().next().map_or(1, char::len_utf8);
    Some((name[..first].to_string(), name[after..].to_string()))
}
