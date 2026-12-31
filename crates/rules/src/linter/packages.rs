//! Rules on how package loads relate, and on packages this machine lacks, where the distribution's manager
//! ([`crate::plugins::packages::Manager`]) knows which package ships the file.

use crate::analysis::facts::Code;
use crate::util::ends::{LOADED, package_file};
use std::collections::{BTreeMap, HashMap, HashSet};

use super::{Category, Ref, Report, Rule, Severity, Source};
use crate::analysis::facts::{Definition, Load};
use crate::engine::builtins::LoadKind;
use crate::engine::tex::{CatcodeTable, Sym};
use crate::linter::fix::{Applicability, Edit, Fix, Pos, Scan};
use crate::plugins::packages::{Manager, Provided, file_of, installable, shell, tree_writable, unresolved};
use crate::project::config::PackageSource;

pub static RULES: &[Rule] = &[
    Rule {
        code: Code::UninstalledPackage,
        since: "0.2.0",
        category: Category::Correctness,
        severity: Severity::Warning,
        summary: "package not installed",
        explanation: "\
The file was not found in any tree the run searched, and the distribution's
package manager names a package that ships it.  The load is therefore no
typo: the package is only missing from this machine, where LaTeX stops at
it (an error wherever the whole installation is known).  A LaTeX package and
the package that carries it often differ in name, so the finding names both.

Fix by running the command the finding gives, or `satex install`, which never
runs as part of `lint --fix`.  The question is off by default because it reads
the package repository: turn on `plugins.packages` in `satex.yaml`.  A package
that SaTeX downloaded for itself (`texmf.missing`) is always reported, as LaTeX
does not see it.",
        references: &[
            Ref { source: Source::TexLive, at: "tlmgr" },
            Ref { source: Source::MikTeX, at: "miktex packages" },
        ],
        fixes: &[],
        engines: &[],
        run: uninstalled_packages,
    },
    Rule {
        code: Code::PackageSuccessor,
        since: "0.2.1",
        category: Category::Style,
        severity: Severity::Info,
        summary: "package has a successor",
        explanation: "\
Some packages have a successor with the same commands and more.  For
example, the LaTeX team recommends `enumitem` over `enumerate`, `amsthm` over
`theorem` and `fancyvrb` over `verbatim`.  The rule names the successor and
what changes.  Its fix loads the successor instead, unless the document uses
a command that the successor lacks.  It stays quiet where the
switch would break something: when another package also loads the old one
(wrapfig2 refuses to load next to wrapfig), when something other than the old
package loads the successor already, or when it is not installed.

The pairs are data, not code: `lints.package-successor.successors` lists
each package, its successor and what changes, and a project adds its own or
clears the list.",
        references: &[
            Ref { source: Source::LatexNews, at: "issue 42, “Updating the status of some components”" },
            Ref { source: Source::L2tabu, at: "§§ 2.2 and 2.3" },
        ],
        fixes: &[Applicability::Unsafe],
        engines: &[],
        run: package_successors,
    },
    Rule {
        code: Code::PackageLoadOrder,
        since: "0.2.5",
        category: Category::Correctness,
        severity: Severity::Warning,
        summary: "package overrides an earlier one",
        explanation: "\
A package loaded later redefines a command an earlier package made, and the
document uses that command.  The later definition wins, often by accident.
The finding names the command and both packages, as the run saw them.  A
command the document defines itself, or one the later package gives the same
meaning again, is none.

Where a run of the document's packages in the other order leaves the earlier
version in force, with no new error or warning, the finding says so.  The
fix then moves the later `\\usepackage` above the earlier one.  The rule stays
quiet where the later package names the earlier one in its own file: it
adapts it on purpose, often after `\\@ifpackageloaded`.",
        references: &[Ref { source: Source::Source2e, at: "ltclass.dtx" }],
        fixes: &[Applicability::Unsafe],
        engines: &[],
        run: package_load_order,
    },
    Rule {
        code: Code::RedundantPackageLoad,
        since: "0.2.5",
        category: Category::Style,
        severity: Severity::Info,
        summary: "package loaded already",
        explanation: "\
The class or an earlier package loads this package already, with the options
the document asks for.  LaTeX ignores the second request.  The document's own
request twice is `duplicate-package`, and one with new options is
`option-clash`.

Fix by deleting the request.  Keep it if the document should still work with
another class that does not load the package.",
        references: &[Ref { source: Source::Source2e, at: "ltclass.dtx" }],
        fixes: &[Applicability::Safe],
        engines: &[],
        run: redundant_package_load,
    },
    Rule {
        code: Code::UnknownPackageName,
        since: "0.2.5",
        category: Category::Correctness,
        severity: Severity::Warning,
        summary: "package name misspelled",
        explanation: "\
No file of this name is installed, and an installed package has a name a
letter or two away.  The load is then most likely a typo, and LaTeX stops
with `File … not found`: an error wherever the whole installation is known.
A name the package manager can install is
`uninstalled-package` instead, and a name with no close match stays
`unresolved-file`.

Fix by loading the installed package the finding names.",
        references: &[Ref { source: Source::Source2e, at: "ltclass.dtx" }],
        fixes: &[Applicability::Unsafe],
        engines: &[],
        run: unknown_package_names,
    },
];

fn package_successors(report: &mut Report) {
    let analysis = report.analysis();
    let loads = &analysis.facts.loads;
    let loaded = |name: &str, but: &str| {
        let own = |l: &Load| !requesters(loads, &analysis.interner, l).any(|r| r.name == but);
        loads.iter().filter(|l| l.kind.is_package() && l.name == name).any(own)
    };
    let installed =
        |name: &str| crate::caches::distribution::tex_file(&analysis.distribution.roots, &package_file(name)).is_some();
    for entry in &analysis.settings.lints.package_successor.successors {
        let (from, to) = (entry.package.as_str(), entry.successor.as_str());
        let mut own = loads.iter().filter(|l| l.kind.is_package() && l.name == from);
        let by_package = |l: &&crate::analysis::facts::Load| l.by.is_some() || l.depth > 0;
        let Some(load) = own.clone().find(|l| !by_package(l)) else { continue };
        if own.any(|l| by_package(&l)) || loaded(to, from) || !installed(to) {
            continue;
        }
        let lost = |(name, span): (crate::engine::tex::Sym, crate::engine::tex::Span)| {
            entry.lost.iter().any(|l| l == analysis.interner.name(name)) && analysis.project_file(span.file)
        };
        let facts = &analysis.facts;
        let mut names =
            (facts.expansions.iter().map(|e| (e.name, e.span))).chain(facts.defs.iter().map(|d| (d.name, d.span)));
        let keeps = !entry.by_hand
            && !names.any(lost)
            && (!entry.options.is_empty() || !crate::linter::shared::loses(report, from, to));
        let edits = keeps.then(|| rename_load(report, load.span, from, to, &entry.options)).flatten();
        let message = format!("`{from}` is continued by `{to}`: {}", entry.changes);
        let fix = Fix::new(format!("load `{to}` instead of `{from}`"), Applicability::Unsafe, edits);
        report.add_fix(load.span, from, message, fix);
    }
}

fn rename_load(
    report: &Report,
    span: crate::engine::tex::Span,
    from: &str,
    to: &str,
    options: &str,
) -> Option<Vec<Edit>> {
    let (path, text) = report.edits().text(span.file)?;
    let mut scan = Scan::at(&text, Pos::new(span.line, span.col), CatcodeTable::latex())?;
    let head = scan.advance()?;
    let command = scan.name(&head)?.to_string();
    (crate::engine::builtins::load_command(&command)? == crate::engine::builtins::LoadKind::Package).then_some(())?;
    (options.is_empty() || !command.ends_with("WithOptions")).then_some(())?;
    let optional = scan.optional();
    let list = scan.group()?;
    if !options.is_empty() {
        let alone = optional.is_none() && text.slice(list.inner_start, list.inner_end)?.trim() == from;
        let edit =
            Edit { was: None, path, start: list.start, end: list.end, replacement: format!("[{options}]{{{to}}}") };
        return alone.then(|| vec![edit]);
    }
    let (base, inner) = (text.offset(list.inner_start)?, text.slice(list.inner_start, list.inner_end)?);
    let mut at = 0;
    for item in inner.split(',') {
        let lead = item.len() - item.trim_start().len();
        if item.trim() == from {
            let start = base + at + lead;
            let (start, end) = (text.pos(start), text.pos(start + from.len()));
            return Some(vec![Edit { was: None, path, start, end, replacement: to.to_string() }]);
        }
        at += item.len() + 1;
    }
    None
}

fn uninstalled_packages(report: &mut Report) {
    downloaded_packages(report);
    let analysis = report.analysis();
    let Ok(manager) = Manager::enabled(&analysis.settings, analysis.plugins.provider) else { return };
    if analysis.distribution.indexed == 0 {
        return;
    }
    let usermode = tree_writable(&analysis.distribution.roots) == Some(false);
    for missing in unresolved(analysis) {
        if may_not_load(report, &missing.file) {
            continue;
        }
        let Provided::By(package) = manager.provides(&missing.file) else { continue };
        let command = shell(&manager.install_command(std::slice::from_ref(&package), usermode));
        let message = format!("`{}` is not installed here, and `{package}` ships {}", missing.name, missing.file);
        let fix = Some(format!("run `{command}`, or `satex install`"));
        let (span, via) = crate::linter::shared::requested_at(analysis, report.text(), missing.span);
        let message = via.map_or_else(|| message.clone(), |via| format!("reading {via}: {message}"));
        report.add_lifted(missing.span, absent(report), span, &missing.name, message, fix);
    }
}

fn downloaded_packages(report: &mut Report) {
    let analysis = report.analysis();
    let settings = &analysis.settings;
    let Some(tree) = crate::caches::distribution::downloads(settings.cache.dir.as_deref()) else { return };
    if settings.texmf.packages == PackageSource::Downloaded {
        return;
    }
    for load in analysis.facts.loads.iter().filter(|load| analysis.project_file(load.span.file)) {
        if load.path.as_ref().is_some_and(|path| std::path::Path::new(path).starts_with(&tree)) {
            let message = format!("`{}` is not installed here: SaTeX reads the copy it downloaded", load.name);
            let fix = Some("install it, or LaTeX stops at this line".to_string());
            report.add_as(Severity::Error, load.span, &load.name, message, fix);
        }
    }
}

/// What a file a load stops at is when it is not found. Every file the installation has is listed: one
/// not found is absent, and LaTeX stops with "File … not found", whichever rule names it. A bundle (the
/// playground) holds only what was fetched: there the file may exist, and the rule's own level stands.
pub(crate) fn absent(report: &Report) -> Severity {
    let distribution = &report.analysis.distribution;
    if distribution.indexed == 0 || distribution.bundle.is_some() { report.rule.severity } else { Severity::Error }
}

/// The installed package that asks for the file, if it is not the document.
fn asking_package<'a>(report: &'a Report, load: &Load) -> Option<&'a str> {
    let analysis = report.analysis();
    let by = load.by.map(|by| analysis.interner.name(by));
    let asker = analysis.facts.loads.iter().find(|asker| Some(asker.name.as_str()) == by)?;
    asker.file.is_some_and(|file| !report.text().document(file)).then_some(asker.name.as_str())
}

pub(crate) fn package_asking_for<'a>(report: &'a Report, file: &'a str) -> Option<&'a str> {
    loads_of(report, file).find_map(|load| asking_package(report, load))
}

fn loads_of<'a>(report: &'a Report, file: &'a str) -> impl Iterator<Item = &'a Load> {
    let names_it =
        move |load: &&Load| file_of(&load.name, load.kind).is_some_and(|name| name == file || load.name == file);
    report.analysis().facts.loads.iter().filter(names_it)
}

/// Whether a package asks for the file, in a load that the run does not know to happen.
pub(crate) fn may_not_load(report: &Report, file: &str) -> bool {
    loads_of(report, file).any(|load| !load.certain && asking_package(report, load).is_some())
}

/// The installed name nearest to one the document asks for. What a package asks for is no slip of the author's.
pub(crate) fn respelled(report: &Report, file: &str) -> Option<(String, bool)> {
    let analysis = report.analysis();
    let (stem, extension) = file.rsplit_once('.')?;
    if package_asking_for(report, file).is_some() {
        return None;
    }
    if !LOADED.contains(&extension) {
        return None;
    }
    if analysis.distribution.indexed == 0 || installable(analysis, file).is_some() {
        return None;
    }
    let roots = &analysis.distribution.roots;
    let names = crate::caches::distribution::names_with(roots, "tex", &format!(".{extension}"));
    let near = crate::util::nearest::meant(stem, &names).filter(|(n, _)| *n != stem);
    near.map(|(n, sure)| (n.to_string(), sure))
}

fn unknown_package_names(report: &mut Report) {
    let analysis = report.analysis();
    for missing in unresolved(analysis) {
        let Some((near, sure)) = respelled(report, &missing.file) else { continue };
        let edits = sure.then(|| rename_load(report, missing.span, &missing.name, &near, "")).flatten();
        let message = format!("`{}` is not installed, but `{near}` is", missing.name);
        let fix = Fix::new(format!("load `{near}`"), Applicability::Unsafe, edits);
        report.add_fix_as(absent(report), missing.span, &missing.name, message, fix);
    }
}

pub(crate) fn loaded_before(load: &Load, options: &[String], first: Option<&Load>) -> Option<Sym> {
    let own = load.by.is_none() && load.depth == 0 && load.options.iter().all(|o| options.contains(o));
    first.filter(|f| own && f.certain).and_then(|f| f.by)
}

fn redundant_package_load(report: &mut Report) {
    let analysis = report.analysis();
    let loads = analysis.facts.loads.as_slice();
    for (load, options, _, first) in report.index().reloads() {
        let (Some(by), Some(first)) = (loaded_before(load, options, first), first) else { continue };
        let by = analysis.interner.name(by);
        let at = root_load(loads, &analysis.interner, first).span;
        let edits = report.edits().delete_load(load);
        let named = report.edits().load_item(load.span, &load.name);
        let listed = report.edits().load_request(load.span).is_some_and(|(_, names)| names.len() > 1);
        let fix = match listed {
            true => format!("delete `{}` from this list", load.name),
            false => format!("delete this `\\usepackage{{{}}}`", load.name),
        };
        report.add_fix(
            named.unwrap_or(load.span),
            &load.name,
            format!("`{by}` loads `{}` already, by the request at {}", load.name, report.place(at)),
            Fix::new(fix, Applicability::Safe, edits),
        );
    }
}

fn requesters<'a>(
    loads: &'a [Load],
    interner: &'a crate::engine::tex::Interner,
    load: &'a Load,
) -> impl Iterator<Item = &'a Load> {
    let parent = move |l: &&'a Load| l.by.and_then(|by| loads.iter().find(|p| p.name == interner.name(by)));
    std::iter::successors(Some(load), parent).take(loads.len())
}

fn root_load<'a>(loads: &'a [Load], interner: &'a crate::engine::tex::Interner, load: &'a Load) -> &'a Load {
    requesters(loads, interner, load).last().unwrap_or(load)
}

pub(crate) fn order_fix(report: &Report, headline: &str) -> Option<Fix> {
    let (p, rest) = headline.strip_prefix("Package ")?.split_once(" Error: ")?;
    let (after, q) = rest.split_once(" loaded after ").map(|(_, q)| (true, q)).or_else(|| {
        let (_, q) = rest.split_once(" loaded before ")?;
        Some((false, q))
    })?;
    let q = q.split(|c: char| !(c.is_alphanumeric() || c == '-')).next()?;
    let loads = &report.analysis().facts.loads;
    let own = |name: &str| loads.iter().find(|l| l.name == name && l.by.is_none() && l.kind == LoadKind::Package);
    let (p_load, q_load) = (own(p)?, own(q)?);
    let at = match after {
        true => (loads.iter())
            .filter(|l| l.by.is_none() && l.span.file == q_load.span.file && l.span > q_load.span)
            .map(|l| l.span)
            .min()
            .or_else(|| report.index().document_start())?,
        false => q_load.span,
    };
    let edits = report.edits().move_before(p_load, at)?;
    let fix = format!("load `{p}` {} `{q}`", if after { "after" } else { "before" });
    Some(Fix::new(fix, Applicability::Safe, Some(edits)))
}

fn own_loads(loads: &[Load]) -> impl Iterator<Item = &Load> {
    let own = |l: &&Load| l.by.is_none() && l.depth == 0 && l.kind.is_package();
    let first = move |(i, l): (usize, &Load)| !loads[..i].iter().filter(own).any(|e| e.name == l.name);
    loads.iter().enumerate().filter(move |(i, l)| own(l) && first((*i, l))).map(|(_, l)| l)
}

fn names(text: &str, name: &str) -> bool {
    let word = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '-' || c == '@');
    text.match_indices(name)
        .any(|(at, _)| !word(text[..at].chars().next_back()) && !word(text[at + name.len()..].chars().next()))
}

fn package_load_order(report: &mut Report) {
    let analysis = report.analysis();
    let (interner, loads, index) = (&analysis.interner, analysis.facts.loads.as_slice(), report.index());
    let mut by_name: HashMap<&str, &Load> = HashMap::default();
    loads.iter().rev().filter(|l| l.kind == LoadKind::Package).for_each(|l| _ = by_name.insert(&l.name, l));
    let own = |d: &Definition| {
        let load = by_name.get(interner.name(d.package?)).copied()?;
        (load.file == Some(d.span.file)).then_some(load)
    };
    let uses = analysis.facts.expansions.iter().filter(|e| index.own(e.span.file));
    let used: HashSet<Sym> = uses.clone().map(|e| e.name).collect();
    let reads = crate::analysis::graph::EdgeKind::READS;
    let read: HashSet<_> = uses
        .filter_map(|e| e.node)
        .flat_map(|n| analysis.graph.outgoing(n).iter().filter(|(_, k)| k.intersects(reads)).map(|(d, _)| *d))
        .collect();
    let wraps = |def: &Definition, made: &Definition| {
        let calls = |name| def.mac.iter().flat_map(|m| m.replacement_text.iter()).any(|t| t.cs() == Some(name));
        let kept = |d: &&Definition| d.package == def.package && d.name != def.name && calls(d.name);
        made.mac.is_some() && analysis.facts.defs.iter().filter(kept).any(|d| d.mac == made.mac)
    };
    let mut defs: Vec<&Definition> = analysis.facts.defs.iter().filter(|d| used.contains(&d.name)).collect();
    defs.sort_by_key(|d| d.node);
    let mut lasting: HashMap<Sym, Vec<&Definition>> = HashMap::default();
    let mut seen = HashSet::new();
    let mut pairs: BTreeMap<(usize, usize), Vec<&Definition>> = BTreeMap::new();
    let place = |l: &Load| loads.iter().position(|x| std::ptr::eq(x, l)).unwrap_or_default();
    let here = |d: &&Definition| d.package.is_none() && index.own(d.span.file);
    let defined_here: HashSet<Sym> = analysis.facts.defs.iter().filter(here).map(|d| d.name).collect();
    for def in defs {
        let earlier = lasting.entry(def.name).or_default();
        let made = earlier.iter().rev().find(|d| d.package != def.package).copied();
        if def.global || def.depth == 0 {
            earlier.push(def);
        }
        let Some(made) = made else { continue };
        let (Some(a), Some(b)) = (own(made), own(def)) else { continue };
        let changes = made.mac != def.mac && read.contains(&def.node) && !defined_here.contains(&def.name);
        if a.name != b.name && def.redefines && def.certain && changes && !wraps(def, made) && seen.insert(def.name) {
            pairs.entry((place(b), place(a))).or_default().push(made);
        }
    }
    let mut read: HashMap<String, String> = HashMap::default();
    for ((b, a), found) in pairs {
        let (a, b) = (&loads[a], &loads[b]);
        if analysis.facts.raised.iter().any(|e| e.text.contains("package") && names(&e.text, &b.name)) {
            continue;
        }
        // A package whose code names the other adapts to it on purpose, so another order keeps nothing.
        let mut adapts = |one: &Load, other: &str| {
            let text = read.entry(one.name.clone()).or_insert_with(|| {
                let path = one.path.as_deref().map(std::path::Path::new);
                let text = path.and_then(|p| crate::project::overlay::read_to_string(p).ok()).unwrap_or_default();
                crate::engine::tex::uncommented_text(&text)
            });
            names(text, other)
        };
        if adapts(b, &a.name) || adapts(a, &b.name) {
            continue;
        }
        let (ra, rb) = (root_load(loads, interner, a), root_load(loads, interner, b));
        if rb.by.is_some() || rb.kind != LoadKind::Package {
            continue;
        }
        let mut chain = requesters(loads, interner, a);
        let called = |at| crate::linter::tagging::metadata_calls(report).any(|call| call == at);
        if chain.any(|l| called(l.span) || crate::queries::query::is_kernel_file(analysis, l.span.file)) {
            continue;
        }
        let made = found[0];
        let name = interner.name(made.name);
        let more = match found.len() - 1 {
            0 => String::new(),
            n => format!(" and {n} more"),
        };
        let mut message = format!("`{}` redefines `\\{name}`{more}, which `{}` made", b.name, a.name);
        let mut order: Vec<&Load> = own_loads(loads).collect();
        let swapped = order.iter().position(|l| std::ptr::eq(*l, ra)).filter(|_| ra.kind == LoadKind::Package);
        if let Some(first) = swapped {
            order.retain(|l| !std::ptr::eq(*l, rb));
            order.insert(first, rb);
        }
        if swapped.is_none() || !crate::linter::shared::holds_in_order(analysis, &order, &a.name, name) {
            report.add(rb.span, &b.name, message, None);
            continue;
        }
        message.push_str(&format!(": loading `{}` before `{}` keeps `{}`'s version", rb.name, ra.name, a.name));
        let movable = ra.span != rb.span && ra.span.file == rb.span.file;
        let edits = movable.then(|| report.edits().move_before(rb, ra.span)).flatten();
        let fix = Fix::new(format!("load `{}` before `{}`", rb.name, ra.name), Applicability::Unsafe, edits);
        report.add_fix(rb.span, &b.name, message, fix);
    }
}
