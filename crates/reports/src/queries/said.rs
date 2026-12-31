//! What documents a command. The first source that speaks wins: satex's own
//! description, the manual of the first package defining it, the manuals of what
//! an alias copies, any loaded package's manual, the kernel's manual, then the
//! comment above its definition. Hover and `scope` both read it.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use crate::analysis::facts::Definition;
use crate::analysis::machine::Analysis;
use crate::engine::tex::{MacroDef, Span, Sym};
use crate::plugins::docs::Entry;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Source {
    Satex,
    Manual,
    Comment,
}

#[derive(Clone, Debug, Default)]
pub struct Said {
    pub owner: Option<String>,
    pub text: Option<(String, Source)>,
    pub usage: Option<String>,
    pub manual: Option<Entry>,
    pub via: Option<String>,
    pub tried: Vec<String>,
}

pub const NONE: &str = "No documentation found";

impl Said {
    pub fn none(&self) -> String {
        format!("{NONE} (tried {}).", self.tried.join(", "))
    }
}

pub fn said(analysis: &Analysis, name: &str, at: Option<(&str, usize)>, wait: bool) -> Said {
    said_in(analysis, name, at, wait, &mut HashSet::new())
}

fn said_in(analysis: &Analysis, name: &str, at: Option<(&str, usize)>, wait: bool, seen: &mut HashSet<String>) -> Said {
    let mut out = Said::default();
    seen.insert(name.to_string());
    let Some(sym) = analysis.interner.lookup(name) else { return out };
    let meaning = analysis.env.meaning(sym);
    let counter = name.strip_prefix("the").and_then(|c| {
        let reg = analysis.interner.lookup(&format!("c@{c}"))?;
        matches!(
            analysis.env.meaning(reg),
            crate::engine::tex::Meaning::Register(crate::engine::tex::RegKind::Count, _)
        )
        .then(|| format!("The printed value of counter {c}."))
    });
    let counter = counter.or_else(|| {
        let own = super::query::counter_of(analysis, name)?;
        Some(format!("The register of counter {own}."))
    });
    let satex = super::query::describe_meaning(analysis, name, &meaning).map(str::to_string);
    out.text = satex.map(|t| (t, Source::Satex));
    // A format macro in a primitive's place is no primitive.
    let primitive = crate::engine::builtins::primitive_names(analysis.plugins.engine).contains_key(name);
    let engine = analysis.settings.plugins.docs && primitive && meaning.as_macro().is_none();
    let index = crate::plugins::docs::index(&analysis.settings.docs);
    let look = |file: &Path| if wait { index.lookup_now(file, name) } else { index.lookup(file, name) };
    let run = analysis.said.get_or_init(|| crate::project::told::Kept::new(Run::of(analysis))).get::<Run>();
    let mut defs: Vec<&Definition> = analysis.defs_of(sym).iter().map(|&i| &analysis.facts.defs[i]).collect();
    defs.sort_by_key(|d| (d.tag == "alias", d.node));
    let own = defs.iter().filter(|d| d.tag != "alias" && analysis.project_file(d.span.file)).any(|d| {
        at.map_or_else(
            || d.mac.as_ref().is_some_and(|m| meaning.as_macro() == Some(m)),
            |(path, line)| d.span.line as usize == line && analysis.files[usize::from(d.span.file)].path == path,
        )
    });
    let docs = analysis.settings.plugins.docs && !primitive && !own;
    let file = |f: crate::engine::tex::FileId| analysis.files.get(usize::from(f)).map(|f| PathBuf::from(&f.path));
    let mut sites: Vec<(PathBuf, String)> = Vec::new();
    let kernel = analysis.kernel_sites.get(&sym).and_then(|s| file(s.file));
    sites.extend(kernel.clone().map(|k| (k, "kernel".to_string())));
    for d in &defs {
        let package = super::query::origin_of(analysis, d.package, d.span.file).1;
        let package = package.as_str().unwrap_or("document").to_string();
        if let Some(path) = file(d.span.file).filter(|p| !sites.iter().any(|(q, _)| q == p)) {
            sites.push((path, package));
        }
    }
    out.owner = sites.first().map(|(_, p)| p.clone());
    let found = |e: Entry, out: &mut Said| {
        out.usage = out.usage.take().or_else(|| e.usage.clone());
        if out.manual.as_ref().is_none_or(|m| m.text.is_none()) {
            out.manual = Some(e);
        }
        out.manual.as_ref().is_some_and(|m| m.text.is_some())
    };
    let mut done = !docs;
    for manual in engine.then_some(&analysis.settings.docs.engine_manuals).into_iter().flatten() {
        let Some(dir) = analysis.distribution.roots.iter().map(|r| r.join(manual)).find(|d| d.is_dir()) else {
            continue;
        };
        out.tried.push(format!("the manual in {manual}"));
        let dirs = crate::plugins::docs::Dirs { source: None, doc: Some(dir) };
        if let Some(e) = index.lookup_in(dirs, name, wait && !index.listened())
            && found(e, &mut out)
        {
            out.text = out.manual.as_ref().and_then(|m| Some((m.text.clone()?, Source::Manual)));
            break;
        }
    }
    for (path, package) in &sites {
        if done {
            break;
        }
        if package == "document" {
            continue;
        }
        out.tried.push(format!("the {package} manual"));
        if let Some(e) = look(path) {
            done = found(e, &mut out);
        }
    }
    done |= out.text.is_some();
    if !done && let Some(target) = copied(analysis, run, &defs, seen) {
        let more = said_in(analysis, &target, None, wait, seen);
        if more.text.is_some() {
            out.text = more.text;
            out.via = Some(format!("\\{target}"));
            out.usage = out.usage.or(more.usage);
            out.manual = more.manual.or(out.manual.take());
            done = true;
        } else {
            out.tried.push(format!("the documentation of `\\{target}`"));
        }
    }
    let format = kernel.is_some()
        || analysis.kernel.as_ref().is_some_and(|k| !matches!(k.meaning(sym), crate::engine::tex::Meaning::Undefined));
    if !done && !format {
        out.tried.push("every loaded package's manual".into());
        // Never waits where a listener asks again once a manual is mined.
        let wait = wait && !index.listened();
        if let Some((hit, e)) = run.loaded.iter().find_map(|f| {
            let e = if wait { index.lookup_now(f, name) } else { index.lookup(f, name) };
            e.filter(|e| e.text.is_some()).map(|e| (f, e))
        }) {
            let owns = defs.iter().all(|d| d.tag == "alias");
            if owns && let Some(o) = defining(analysis, hit, name) {
                out.owner = Some(o);
            }
            done = found(e, &mut out);
        }
    }
    if !done && format && kernel.is_none() {
        out.tried.push("the kernel manual".into());
        if let Some(e) =
            crate::caches::distribution::tex_file(&analysis.distribution.roots, "latex.ltx").and_then(|f| look(&f))
        {
            found(e, &mut out);
        }
    }
    if out.text.is_none()
        && let Some(e) = out.manual.as_ref().filter(|m| m.text.is_some())
    {
        out.text = Some((e.text.clone().unwrap_or_default(), Source::Manual));
    }
    if out.text.is_none() {
        out.tried.push("satex's descriptions".into());
        out.text = counter.map(|t| (t, Source::Satex));
    }
    if out.text.is_none() {
        let at = at.map(|(p, l)| (PathBuf::from(p), l)).or_else(|| {
            let d = defs.iter().filter(|d| d.tag != "alias").chain(&defs).next()?;
            Some((file(d.span.file)?, d.span.line as usize))
        });
        out.tried.push("the comment above its definition".into());
        let comment = at.as_ref().and_then(|(p, l)| {
            crate::knowledge::doccomment::above(&run.text(p)?, *l, &analysis.settings.docs.comment_markers)
        });
        if let Some(c) = comment.filter(|c| !c.text.is_empty()) {
            out.text = Some((c.text, Source::Comment));
        } else if let Some((usage, text)) =
            at.filter(|(p, _)| analysis.distribution.roots.iter().any(|r| p.starts_with(r))).and_then(|(p, _)| {
                out.tried.push("the header of its package".into());
                crate::knowledge::doccomment::header(&run.text(&p)?, name)
            })
        {
            out.usage = out.usage.take().or(Some(usage));
            out.text = Some((text, Source::Comment));
        }
    }
    out
}

fn copied(analysis: &Analysis, run: &Run, defs: &[&Definition], seen: &HashSet<String>) -> Option<String> {
    let alias = defs.iter().rev().find(|d| d.tag == "alias")?;
    let mac = alias.mac.as_ref()?;
    let at = body(mac)?;
    let copies = run.copies.get_or_init(|| Copies::of(analysis));
    let same = |m: Option<&Rc<MacroDef>>| {
        crate::util::work::did("copy compared");
        m.is_some_and(|m| **m == **mac)
    };
    let unseen = |s: Sym| Some(analysis.interner.name(s)).filter(|n| !seen.contains(*n));
    let defined = copies.defs.get(&at).into_iter().flatten().map(|&i| &analysis.facts.defs[i]);
    defined
        .filter(|d| d.node < alias.node && same(d.mac.as_ref()))
        .max_by_key(|d| d.node)
        .and_then(|d| unseen(d.name))
        .or_else(|| {
            let kernel = analysis.kernel.as_ref()?;
            let sites = copies.format.get(&at)?.iter().filter(|(s, _)| same(kernel.meaning(*s).as_macro()));
            sites.min_by_key(|(_, site)| *site).and_then(|&(s, _)| unseen(s))
        })
        .map(str::to_string)
}

/// Where a macro's body was written: a copy of the macro carries the same place.
fn body(mac: &MacroDef) -> Option<Span> {
    mac.replacement_text.first().map(|t| t.span)
}

/// The definitions and the format's commands by their body's place, so finding what an alias copies compares only those.
#[derive(Clone, Default)]
struct Copies {
    defs: crate::fixed::HashMap<Span, Vec<usize>>,
    format: crate::fixed::HashMap<Span, Vec<(Sym, Span)>>,
}

impl Copies {
    fn of(analysis: &Analysis) -> Copies {
        let mut copies = Copies::default();
        for (i, d) in analysis.facts.defs.iter().enumerate().filter(|(_, d)| d.tag != "alias") {
            if let Some(at) = d.mac.as_deref().and_then(body) {
                copies.defs.entry(at).or_default().push(i);
            }
        }
        for (&s, &site) in analysis.kernel.iter().flat_map(|_| analysis.kernel_sites.iter()) {
            if let Some(at) = analysis.kernel.as_ref().and_then(|k| k.meaning(s).as_macro().and_then(|m| body(m))) {
                copies.format.entry(at).or_default().push((s, site));
            }
        }
        copies
    }
}

#[derive(Clone, Default)]
pub struct Run {
    loaded: Vec<PathBuf>,
    copies: std::cell::OnceCell<Copies>,
    texts: std::cell::RefCell<crate::fixed::HashMap<PathBuf, Option<Rc<str>>>>,
}

impl Run {
    fn of(analysis: &Analysis) -> Run {
        let mut run = Run::default();
        let mut dirs = HashSet::new();
        run.loaded = (analysis.files.iter().map(|f| PathBuf::from(&f.path)))
            .filter(|p| p.parent().is_some_and(|d| dirs.insert(d.to_path_buf())))
            .collect();
        run
    }

    fn text(&self, path: &Path) -> Option<Rc<str>> {
        let mut texts = self.texts.borrow_mut();
        let text = texts
            .entry(path.to_path_buf())
            .or_insert_with(|| crate::project::overlay::read_to_string(path).ok().map(Rc::from));
        text.clone()
    }
}

fn defining(analysis: &Analysis, hit: &Path, name: &str) -> Option<String> {
    let index = crate::plugins::docs::index(&analysis.settings.docs);
    let dirs = index.dirs(hit)?;
    let definers: crate::fixed::HashSet<&str> =
        analysis.format.iter().flat_map(|f| f.definers.iter().map(String::as_str)).collect();
    analysis.files.iter().enumerate().find_map(|(id, f)| {
        let path = Path::new(&f.path);
        (index.dirs(path).as_ref() == Some(&dirs)).then_some(())?;
        crate::caches::exports::defined_in(path, &definers, name).then_some(())?;
        let id = id as crate::engine::tex::FileId;
        let def = analysis.facts.defs.iter().find(|d| d.span.file == id);
        let package = super::query::origin_of(analysis, def.and_then(|d| d.package), id).1;
        package.as_str().map(str::to_string)
    })
}

pub fn insert(record: &mut super::query::Record, said: &Said) {
    use serde_json::json;
    if let Some(owner) = &said.owner {
        record.insert("provider".into(), json!(owner));
    }
    match &said.text {
        Some((text, source)) => {
            record.insert("does".into(), json!(text));
            let from = match source {
                Source::Satex => "satex".to_string(),
                Source::Comment => "the source comment".to_string(),
                Source::Manual => said.manual.as_ref().map(manual).unwrap_or_default(),
            };
            record.insert("does_from".into(), json!(from));
        }
        None => {
            record.insert("tried".into(), json!(said.tried));
        }
    }
    if let Some(via) = &said.via {
        record.insert("via".into(), json!(via));
    }
    if let Some((label, url)) = said.manual.as_ref().and_then(|m| m.link.as_ref()) {
        record.insert("manual".into(), json!([label, url]));
    }
}

pub fn manual(e: &Entry) -> String {
    let name = e.link.as_ref().and_then(|(l, _)| l.strip_prefix("texdoc ")).unwrap_or(&e.from);
    format!("the {name} manual")
}
