//! What loading a package or class did to the state, as sets over names. Two loads whose footprints do not meet
//! commute.

use std::collections::{BTreeMap, BTreeSet};

use crate::analysis::machine::Analysis;
use crate::engine::builtins::{DefMode, OccKind};
use crate::engine::env::ReadKind;
use crate::engine::tex::{FileId, Meaning, Sym, Tok};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, serde::Serialize, serde::Deserialize)]
pub enum Guard {
    Blind,
    Test,
    Text,
    Later,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Parts {
    pub test: bool,
    pub text: bool,
    pub value: bool,
}

impl Parts {
    fn of(bits: u8) -> Option<Parts> {
        let has = |kinds: &[ReadKind]| kinds.iter().any(|k| bits & k.bit() != 0);
        let parts = Parts {
            test: has(&[ReadKind::Defined, ReadKind::Shape, ReadKind::Kept]),
            text: has(&[ReadKind::Meaning, ReadKind::Copy]),
            value: has(&[ReadKind::Value]),
        };
        (parts != Parts::default()).then_some(parts)
    }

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
    pub name: String,
    pub kind: Option<String>,
    pub guard: Guard,
    pub read: Parts,
    pub meaning: bool,
    pub certain: bool,
    pub digest: Option<u64>,
    pub public: bool,
    pub line: Option<u32>,
}

#[derive(Clone, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub struct Loaded {
    pub name: String,
    pub class: bool,
    pub options: Vec<String>,
    pub required: Option<String>,
    pub certain: bool,
}

#[derive(Clone, PartialEq, Eq, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Footprint {
    pub provides: Option<(String, Option<String>)>,
    pub writes: Vec<Write>,
    pub reads: Option<Vec<(String, Parts)>>,
    pub mentions: Vec<String>,
    pub patterns: Vec<(String, String)>,
    pub loads: Vec<Loaded>,
    pub options: Vec<String>,
    pub catcodes: Vec<String>,
    pub allocs: Vec<(String, u32)>,
    pub settled: bool,
}

pub fn writable(name: &str) -> bool {
    !name.is_empty() && !name.contains("__") && name.chars().all(|c| c.is_alphabetic() || matches!(c, '_' | ':' | '*'))
}

fn written_name(name: &str) -> bool {
    !name.is_empty() && !name.contains(|c: char| c < ' ')
}

impl Footprint {
    pub fn of(a: &Analysis, file: FileId) -> Footprint {
        let name = |sym: Sym| a.interner.name(sym);
        let rows: Vec<_> = a.facts.touched.iter().filter(|(f, _)| *f == file).map(|(_, t)| t).collect();
        let mut read: BTreeMap<Sym, u8> = BTreeMap::new();
        let mut wrote: BTreeMap<Sym, u8> = BTreeMap::new();
        for t in &rows {
            t.reads.iter().for_each(|(sym, bits)| *read.entry(*sym).or_insert(0) |= bits);
            t.writes.iter().for_each(|(sym, bits)| *wrote.entry(*sym).or_insert(0) |= bits);
        }
        let noted = |name: &str, guard, read, meaning| Write {
            name: name.to_string(),
            kind: None,
            guard,
            read,
            meaning,
            certain: true,
            digest: None,
            public: writable(name) && !a.settings.conventions.is_internal(name),
            line: None,
        };
        let parts = |sym: Sym| read.get(&sym).and_then(|bits| Parts::of(*bits)).unwrap_or_default();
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
            let guard = if at_load { read.guard(true) } else { Guard::Later };
            let write = writes.entry(spelled).or_insert_with(|| noted(spelled, guard, read, true));
            (write.kind, write.digest, write.line) = (Some(d.tag.to_string()), digest, Some(d.span.line));
            write.certain &= d.certain;
        }
        for (&sym, &bits) in wrote.iter().filter(|(sym, _)| written_name(name(**sym))) {
            let read = parts(sym);
            let meaning = bits & ReadKind::Meaning.bit() != 0;
            writes.entry(name(sym)).or_insert_with(|| noted(name(sym), read.guard(meaning), read, meaning));
        }
        for (_, text) in a.env.macros() {
            mentions.extend(named(text));
        }
        let defined = |sym: &Sym| !matches!(a.env.peek(sym.0).map(|b| &b.meaning), None | Some(Meaning::Undefined));
        let mentions = mentions.iter().filter(|sym| !writes.contains_key(name(**sym)) && written_name(name(**sym)));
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

    pub fn file(a: &Analysis, name: &str) -> Option<FileId> {
        let found = a.facts.loads.iter().rev().find(|l| l.name == name && l.kind.is_package() && l.file.is_some());
        found.and_then(|l| l.file)
    }
}

fn pattern(name: &str) -> Option<(String, String)> {
    let unknown = |c: char| !c.is_ascii() && crate::engine::tex::unknown_number_chars(c).is_some() || c < ' ';
    let first = name.find(unknown)?;
    let last = name.rfind(unknown)?;
    let after = last + name[last..].chars().next().map_or(1, char::len_utf8);
    Some((name[..first].to_string(), name[after..].to_string()))
}
