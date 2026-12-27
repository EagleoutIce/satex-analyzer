use std::collections::{BTreeMap, BTreeSet};

use crate::analysis::facts::LoadStatus;
use crate::engine::tex::{Span, Sym};
use crate::linter::fix::{Applicability, Fix};
use crate::linter::{Category, Ref, Report, Rule, Severity, Source};
use crate::project::config::Engine;

pub static RULES: &[Rule] = &[
    Rule {
        code: "duplicate-package",
        since: "0.1.0",
        category: Category::Style,
        severity: Severity::Info,
        summary: "package loaded twice",
        explanation: "\
The second request is ignored by LaTeX.  It costs nothing at run time but it
hides which load carries the options.  A request with options the first did
not have is an option clash instead (`option-clash`).

Fix by deleting the later `\\usepackage`.",
        references: &[Ref { source: Source::Source2e, at: "ltclass.dtx" }],
        fixes: &[Applicability::Safe],
        engines: &[],
        run: duplicate_package,
    },
    Rule {
        code: "unused-package",
        since: "0.1.0",
        category: Category::Performance,
        severity: Severity::Info,
        summary: "unused package",
        explanation: "\
Every name the package defines is unused, and no code outside it reads a
setting it made (a class's `\\textheight` is read for every page).  It may
still act through hooks or fonts, so this is a hint, not a verdict.

Fix, if the package really is unused, by deleting the `\\usepackage`: it is read
on every build.",
        references: &[],
        fixes: &[Applicability::Unsafe],
        engines: &[],
        run: unused_package,
    },
    Rule {
        code: "recursive-macro",
        since: "0.1.0",
        category: Category::Performance,
        severity: Severity::Info,
        summary: "recursive macro",
        explanation: "\
Recursion is normal in TeX, but an unguarded one loops until TeX runs out of
memory, and the analysis has to widen at it. Everything the recursion would
have defined becomes unknown.

Fix, if the recursion is unintended, by breaking the cycle.  Otherwise make sure
a conditional terminates it.",
        references: &[],
        fixes: &[],
        engines: &[],
        run: recursive_macro,
    },
    Rule {
        code: "package-after-preamble",
        since: "0.1.0",
        category: Category::Correctness,
        severity: Severity::Error,
        summary: "package loaded after the preamble",
        explanation: "\
`\\usepackage` belongs in the preamble.  After `\\begin{document}` LaTeX stops
with `Can be used only in preamble` and the package cannot set anything up.

Fix by moving the load into the preamble.",
        references: &[Ref { source: Source::Source2e, at: "ltclass.dtx" }],
        fixes: &[Applicability::Unsafe],
        engines: &[],
        run: package_after_preamble,
    },
    Rule {
        code: "missing-dependency",
        since: "0.1.0",
        category: Category::Correctness,
        severity: Severity::Warning,
        summary: "package missing from the dependency file",
        explanation: "\
depp names the TeX Live package of every file a run reads by where it sits in
the tree (`tex/⟨format⟩/⟨package⟩/`) and writes them to `DEPENDS.txt`.  The
project's dependency file lacks one of them, so an installation made from it
(a minimal Docker image, a `texlive.withPackages`) cannot build the
document.

Fix by adding the package to the dependency file, or by rerunning depp.",
        references: &[],
        fixes: &[Applicability::Safe],
        engines: &[],
        run: missing_dependency,
    },
    Rule {
        code: "unused-dependency",
        since: "0.1.0",
        category: Category::Performance,
        severity: Severity::Info,
        summary: "unused entry in the dependency file",
        explanation: "\
Every installation made from the dependency file carries the package, but the
run reads nothing from it.  It may still be needed for what satex does not
read (fonts, hyphenation patterns, Lua libraries, programs), so this is a
hint, not a verdict.

Fix, if the package really is unused, by deleting its line.",
        references: &[],
        fixes: &[Applicability::Unsafe],
        engines: &[],
        run: unused_dependency,
    },
    Rule {
        code: "preamble-cost",
        since: "0.1.0",
        category: Category::Performance,
        severity: Severity::Info,
        summary: "slow preamble",
        explanation: "\
The packages the document asks for and the files read before
`\\begin{document}`, reported when the preamble takes most of the tokens
the build interprets and is no small one.

A format holds the preamble already interpreted, so a build that starts from
one skips all of it.  [mylatexformat](https://ctan.org/pkg/mylatexformat)
dumps one from the document's own preamble, and TeX reads a `%&`(format) line
before anything else (web2c manual, \"Format files\").

Fix by dumping the preamble into a format and building with it: with `-fmt=⟨name⟩`,
or with `%&⟨name⟩` as the document's first line.  A changed preamble needs a new dump.",
        references: &[Ref { source: Source::TeXWeb, at: "1299" }],
        fixes: &[Applicability::Unsafe],
        engines: &[],
        run: preamble_cost,
    },
    Rule {
        code: "includeonly-available",
        since: "0.2.0",
        category: Category::Performance,
        severity: Severity::Info,
        summary: "parts built whole",
        explanation: "\
`\\includeonly` names the parts a build reads.  The others keep their page
numbers and labels from their `.aux` files (source2e, ltfiles.dtx).  A draft
build of one chapter then skips the rest.  The rule fires when the document
`\\include`s at least two parts, no `\\includeonly` is in force, and the body
is most of what the build interprets.  It also has to set a book's worth of
paragraph text, `lints.build-cost.characters` in `satex.yaml`: a shorter
document builds whole in seconds.

Fix by listing the parts being written in `\\includeonly` while drafting.",
        references: &[Ref { source: Source::Source2e, at: "ltfiles.dtx" }],
        fixes: &[Applicability::Unsafe],
        engines: &[],
        run: includeonly_available,
    },
    Rule {
        code: "transparent-image",
        since: "0.2.11",
        category: Category::Performance,
        severity: Severity::Info,
        summary: "large PNG with an alpha channel",
        explanation: "\
pdfTeX and LuaTeX copy the data of a plain PNG into the PDF as it is.  A PNG
with an alpha channel or interlacing has to be unpacked, split and compressed
again, in every build.  That takes about a second per 13 million pixels, and
the rule fires from `lints.build-cost.pixels` in `satex.yaml` on.

Fix by saving the image without transparency and interlacing, on the color of
the page.",
        references: &[],
        fixes: &[],
        engines: &[Engine::PdfTeX, Engine::LuaTeX],
        run: transparent_image,
    },
    Rule {
        code: "repeated-test",
        since: "0.2.11",
        category: Category::Performance,
        severity: Severity::Info,
        summary: "switch tested again inside its own arm",
        explanation: "\
A switch `\\newif` made is tested inside an arm of a test of the same switch,
and nothing sets it in between.  The inner test always selects the same arm, so
the other arm never runs.

Fix by keeping only the arm the inner test selects.",
        references: &[Ref { source: Source::TeXWeb, at: "498" }],
        fixes: &[],
        engines: &[],
        run: repeated_test,
    },
];

/// The PNGs the engine recodes, each once, at its first inclusion.
fn transparent_image(report: &mut Report) {
    let analysis = report.analysis();
    let least = analysis.settings.lints.build_cost.pixels;
    let mut seen = BTreeSet::new();
    for image in analysis.facts.occurrences.iter().filter(|o| o.kind == crate::engine::builtins::OccKind::Graphics) {
        let Some(path) = image.detail.as_deref().filter(|p| seen.insert(p.to_string())) else { continue };
        let Some(recoded) = crate::project::overlay::read_bytes(std::path::Path::new(path))
            .ok()
            .and_then(|bytes| crate::engine::pdfbox::recoded_png(&bytes))
            .filter(|png| png.width * png.height >= least)
        else {
            continue;
        };
        let why = if recoded.alpha { "has an alpha channel" } else { "is interlaced" };
        let message = format!(
            "{} ({} × {} pixels) {why}: every build unpacks and compresses it again",
            image.key, recoded.width, recoded.height
        );
        report.add(image.span, &image.key, message, None);
    }
}

/// The tests of a `\newif` switch inside an arm testing the same switch. Quiet where anything
/// between the two may set it: an assignment, or a call reaching a macro that names it.
fn repeated_test(report: &mut Report) {
    use crate::analysis::facts::Conditional;
    use crate::engine::builtins::{Cond, Primitive};
    let analysis = report.analysis();
    let switch = |name: Sym| {
        matches!(analysis.env.meaning(name).prim(), Some(Primitive::If(Cond::True | Cond::False)))
            && !matches!(analysis.interner.name(name), "iftrue" | "iffalse")
    };
    let between = |at: &Span, from: &Span, to: &Span| {
        at.file == from.file && from.before(at.line, at.col) && at.before(to.line, to.col)
    };
    let mut tests: BTreeMap<Sym, Vec<&Conditional>> = BTreeMap::new();
    for test in analysis.facts.conditionals.iter().filter(|c| switch(c.name)) {
        tests.entry(test.name).or_default().push(test);
    }
    let mut nested: Vec<(&Conditional, &Conditional)> = Vec::new();
    for sites in tests.values() {
        for inner in sites.iter().filter(|c| !c.undecided && c.taken.len() == 1) {
            let outer = sites.iter().find(|o| o.fi.is_some_and(|fi| between(&inner.at, &o.at, &fi)));
            nested.extend(outer.map(|outer| (*outer, *inner)));
        }
    }
    if nested.is_empty() {
        return;
    }
    let graph = &analysis.calls;
    for (outer, inner) in nested {
        if !analysis.project_file(inner.at.file) {
            continue;
        }
        let name = outer.name;
        let assigned = (0..analysis.graph.len())
            .filter_map(|i| analysis.graph.vertex(crate::engine::env::NodeId::at(i)))
            .any(|v| v.name == name && between(&v.span, &outer.at, &inner.at));
        let setters: BTreeSet<Sym> = (analysis.facts.defs.iter())
            .filter(|d| d.mac.as_ref().is_some_and(|m| m.replacement_text.iter().any(|t| t.cs() == Some(name))))
            .map(|d| d.name)
            .collect();
        let called = analysis.facts.expansions.iter().filter(|e| between(&e.span, &outer.at, &inner.at));
        let mut queue: Vec<Sym> = called.map(|e| e.name).collect();
        let mut reached: BTreeSet<Sym> = queue.iter().copied().collect();
        while let Some(sym) = queue.pop() {
            let calls = graph.get(sym).map(|i| graph.calls(i)).unwrap_or_default();
            queue.extend(calls.iter().map(|&j| graph.name(j as usize)).filter(|&s| reached.insert(s)));
        }
        if assigned || !reached.is_disjoint(&setters) {
            continue;
        }
        let shown = analysis.interner.cs(name);
        let message = format!("{shown} is tested again inside its own test at {}", report.place(outer.at));
        report.add(inner.at, &shown, message, None);
    }
}

fn duplicate_package(report: &mut Report) {
    let analysis = report.analysis();
    for (load, options, at, first_load) in report.index().reloads() {
        // one the class or a package made first is `redundant-package-load`'s
        if load.options.iter().any(|o| !options.contains(o))
            || super::packages::loaded_before(load, options, first_load).is_some()
        {
            continue;
        }
        let edits = report.edits().delete_load(load);
        // The first load may be a package's own request (`tikz` loads `pgf`).
        let by =
            first_load.and_then(|l| l.by).map(|by| format!(" by {}", analysis.interner.name(by))).unwrap_or_default();
        report.add_fix(
            load.span,
            &load.name,
            format!("{} is already loaded{by} at {}", load.name, report.place(at)),
            Fix::new(format!("delete this `\\usepackage{{{}}}`", load.name), Applicability::Safe, edits),
        );
    }
}

/// A package none of whose bindings reaches the document: no name it defines is used, no
/// register it sets is read while typesetting, and it changes no parameter TeX reads then.
fn unused_package(report: &mut Report) {
    report.absent("used");
    let analysis = report.analysis();
    // The document's own package loads: none of them, none unused.
    let own = |load: &&crate::analysis::facts::Load| {
        load.kind.is_package() && load.status == LoadStatus::Read && analysis.project_file(load.span.file)
    };
    let asked: Vec<(&crate::analysis::facts::Load, Sym)> = (analysis.facts.loads.iter().filter(own))
        .filter_map(|l| Some((l, analysis.interner.lookup(&l.name)?)))
        .collect();
    if asked.is_empty() {
        return;
    }
    let files = package_files(analysis);
    let consumed = consumed_names(analysis, &files);
    let mut bound: BTreeMap<Sym, BTreeSet<Sym>> = BTreeMap::new();
    let mut acts: BTreeSet<Sym> = BTreeSet::new();
    // which packages' loads read each file, looked up once per binding
    let mut readers: crate::fixed::HashMap<crate::engine::tex::FileId, Vec<Sym>> = crate::fixed::HashMap::default();
    for (package, read) in files.iter().filter(|(package, _)| asked.iter().any(|(_, name)| name == *package)) {
        read.iter().for_each(|f| readers.entry(*f).or_default().push(*package));
    }
    // The font values the text was set in (`T1`, `lmr`, `m`, `n`). A package setting a default
    // to one acts on every character set so, whoever reads the default (`\\normalfont` at
    // `\\begin{document}`), not only the document's own call: fontenc's `\\encodingdefault`.
    let states = analysis.facts.fonts_set();
    let set_in: crate::fixed::HashSet<&str> = (states.iter())
        .filter_map(|&state| analysis.font_states.get(state as usize).filter(|_| state != 0))
        .flat_map(|f| [&*f.encoding, &*f.family, &*f.series, &*f.shape])
        .collect();
    let sets_font = |b: &crate::engine::env::Binding| match &b.meaning {
        crate::engine::tex::Meaning::Macro(m) if m.arity() == 0 => {
            let text: String = m
                .replacement_text
                .iter()
                .filter_map(|t| match t.tok {
                    crate::engine::tex::Tok::Chr(c, _) => Some(c),
                    _ => None,
                })
                .collect();
            !text.is_empty() && text.len() == m.replacement_text.len() && set_in.contains(text.as_str())
        }
        _ => false,
    };
    for (i, binding) in analysis.env.slots.iter().enumerate() {
        let Some(binding) = binding else { continue };
        let sym = Sym(i as u32);
        // the name the definition was made under: a register's value lives in its `\\dimen` slot,
        // its reads and uses name `\\textwidth`
        let Some((file, name)) =
            binding.defs.last().and_then(|d| analysis.graph.vertex(d.site)).map(|v| (v.span.file, v.name))
        else {
            continue;
        };
        // only a binding a package's files made counts: the comparison with the format's after that
        let Some(packages) = readers.get(&file) else { continue };
        let format = analysis.kernel.as_ref().and_then(|k| k.slot(sym));
        let changed = format.is_none_or(|f| f.meaning != binding.meaning || f.value != binding.value);
        let parameter =
            matches!(binding.meaning.prim(), Some(p) if p.is_parameter()) || (changed && sets_font(binding));
        for &package in packages {
            match (changed, parameter) {
                (true, true) => _ = acts.insert(package),
                (true, false) if analysis.env.is_defined(name) => _ = bound.entry(package).or_default().insert(name),
                _ => {}
            }
        }
    }
    // a meaning the document used and lost since (`\\appendix` puts another in its place) is bound no more
    let reads = crate::analysis::graph::EdgeKind::READS;
    // one the document's own definition replaced counts for the package, unless something else read it first
    // (`\\renewcommand` asks for it)
    let mut replaced: BTreeMap<crate::engine::env::NodeId, &[Sym]> = BTreeMap::new();
    for d in analysis.facts.defs.iter().filter(|d| d.global || d.depth == 0) {
        let now = analysis.env.slot(d.name).and_then(|b| b.defs.last()).and_then(|m| analysis.graph.vertex(m.site));
        if let Some(packages) = readers.get(&d.span.file)
            && now.is_some_and(|v| analysis.project_file(v.span.file) && !readers.contains_key(&v.span.file))
        {
            replaced.insert(d.node, packages);
            packages.iter().for_each(|p| _ = bound.entry(*p).or_default().insert(d.name));
        }
    }
    let replaced_names: BTreeSet<Sym> =
        (replaced.keys().filter_map(|n| analysis.graph.vertex(*n))).map(|v| v.name).collect();
    let every = (0..if replaced.is_empty() { 0 } else { analysis.graph.len() }).map(crate::engine::env::NodeId::at);
    for from in every.filter(|&n| analysis.graph.vertex(n).is_some_and(|v| !readers.contains_key(&v.span.file))) {
        let read = analysis.graph.outgoing(from).iter().filter(|(_, k)| k.intersects(reads));
        acts.extend(read.filter_map(|(to, _)| replaced.get(to)).copied().flatten());
    }
    for e in analysis.facts.expansions.iter().filter(|e| analysis.project_file(e.span.file)) {
        let last = analysis.env.slot(e.name).and_then(|b| b.defs.last()).map(|d| &d.site);
        for (def, _) in e.node.iter().flat_map(|n| analysis.graph.outgoing(*n)).filter(|(_, k)| k.intersects(reads)) {
            let made = analysis.graph.vertex(*def).filter(|v| v.name == e.name && last != Some(def));
            acts.extend(made.and_then(|v| readers.get(&v.span.file)).into_iter().flatten());
        }
    }
    for (load, package) in asked {
        let Some(names) = bound.get(&package) else { continue };
        if acts.contains(&package) || names.iter().any(|n| consumed.contains(n) && !replaced_names.contains(n)) {
            continue;
        }
        let message = format!("nothing {} adds to the format is used ({} names)", load.name, names.len());
        let edits = report.edits().delete_load(load);
        report.add_fix(
            load.span,
            &load.name,
            message,
            Fix::new(
                format!("delete `\\usepackage{{{}}}`: nothing it defines or changes is used", load.name),
                Applicability::Unsafe,
                edits,
            ),
        );
    }
}

/// Whether `span` lies in the command written at `at` as long as `text` (`\\end{document}` is shorter).
fn within_command(span: &Span, at: &Span, text: &str) -> bool {
    span.file == at.file && span.line == at.line && span.col >= at.col && span.col < at.col + text.len() as u32
}

/// The files each package's load read: its own and those it requested.
fn package_files(analysis: &crate::analysis::machine::Analysis) -> BTreeMap<Sym, BTreeSet<crate::engine::tex::FileId>> {
    let mut files: BTreeMap<Sym, BTreeSet<crate::engine::tex::FileId>> = BTreeMap::new();
    // who loaded each name first: a file counts for every load above it (`pgfplots.sty` inputs the
    // code that defines `axis` through files of its own)
    let mut parent: BTreeMap<Sym, Sym> = BTreeMap::new();
    // a load names its loader by file (`pgfplots.sty`), the package's own load by name (`pgfplots`)
    let mut named: BTreeMap<Sym, Sym> = BTreeMap::new();
    for load in &analysis.facts.loads {
        let Some(name) = analysis.interner.lookup(&load.name) else { continue };
        if let Some(by) = load.by {
            parent.entry(name).or_insert(by);
        }
        let base = load.path.as_deref().and_then(|p| std::path::Path::new(p).file_name()?.to_str());
        if let Some(file) = base.and_then(|b| analysis.interner.lookup(b)).filter(|f| *f != name) {
            named.entry(file).or_insert(name);
        }
    }
    for load in &analysis.facts.loads {
        let (Some(file), Some(name)) = (load.file, analysis.interner.lookup(&load.name)) else { continue };
        let mut at = Some(name);
        // a cycle of names stops at the first repeat
        let mut seen = BTreeSet::new();
        while let Some(n) = at.filter(|n| seen.insert(*n)) {
            files.entry(n).or_default().insert(file);
            at = parent.get(&n).map(|p| *named.get(p).unwrap_or(p));
        }
        if let Some(by) = load.by {
            files.entry(by).or_default().insert(file);
        }
    }
    files
}

/// The names the document consumes: what its own code calls, transitively through the macros it
/// runs (`\begin{document}`'s hooks are the packages'), and registers code outside every package
/// reads while typesetting (a class's `\textheight`, read by the kernel per page).
fn consumed_names(
    analysis: &crate::analysis::machine::Analysis,
    packages: &BTreeMap<Sym, BTreeSet<crate::engine::tex::FileId>>,
) -> crate::fixed::HashSet<Sym> {
    // The calls the document writes itself, not those its macros make, nor package loads:
    // `\subfile` and `\import` read a file and are uses.
    let loads: crate::fixed::HashSet<Span> =
        analysis.facts.loads.iter().filter(|l| l.kind.is_package()).map(|l| l.span).collect();
    // per file, not per call: the origin compares paths
    let in_document: Vec<bool> = (0..analysis.files.len()).map(|f| analysis.project_file(f as _)).collect();
    let own = |e: &&crate::analysis::facts::Expansion| {
        e.within.is_none()
            && in_document.get(e.span.file as usize).copied().unwrap_or(false)
            && e.span.line > 0
            && !loads.contains(&e.span)
    };
    let document = |kind| analysis.facts.occurrences.iter().find(|o| o.kind == kind && o.key == "document");
    let begun = document(crate::engine::builtins::OccKind::BeginEnvironment);
    let ended = document(crate::engine::builtins::OccKind::EndEnvironment);
    let typeset = begun.map_or(crate::engine::env::NodeId(u32::MAX), |o| o.node);
    // the body's own calls, not those `\begin{document}` and `\end{document}` make: their hooks are the packages'
    let in_frame =
        |s: &Span| [begun, ended].into_iter().flatten().any(|o| within_command(s, &o.span, "\\begin{document}"));
    let in_body = |e: &&crate::analysis::facts::Expansion| e.node.is_some_and(|n| n > typeset) && !in_frame(&e.span);
    let named: crate::fixed::HashSet<Sym> = analysis.facts.expansions.iter().filter(own).map(|e| e.name).collect();
    let body: crate::fixed::HashSet<Sym> =
        analysis.facts.expansions.iter().filter(own).filter(in_body).map(|e| e.name).collect();
    let graph = &analysis.calls;
    let mut reached = vec![false; graph.len()];
    let mut queue: Vec<usize> = body.iter().filter_map(|&name| graph.get(name)).collect();
    while let Some(i) = queue.pop() {
        if !std::mem::replace(&mut reached[i], true) {
            queue.extend(graph.calls(i).iter().map(|&j| j as usize).filter(|&j| !reached[j]));
        }
    }
    let called = reached.iter().enumerate().filter(|r| *r.1).map(|(i, _)| graph.name(i));
    let read_by_packages: crate::fixed::HashSet<crate::engine::tex::FileId> =
        packages.values().flatten().copied().collect();
    let outside = |from: crate::engine::env::NodeId| {
        analysis.graph.vertex(from).is_some_and(|v| !read_by_packages.contains(&v.span.file))
    };
    let register = |sym: Sym| matches!(analysis.env.meaning(sym), crate::engine::tex::Meaning::Register(..));
    let read = (typeset.index()..analysis.graph.len())
        .map(crate::engine::env::NodeId::at)
        .filter(|&from| outside(from))
        .flat_map(|from| {
            analysis
                .graph
                .outgoing(from)
                .iter()
                .filter(|(_, kind)| kind.intersects(crate::analysis::graph::EdgeKind::READS))
        });
    let read = read.filter_map(|&(to, _)| analysis.graph.vertex(to)).map(|v| v.name).filter(|&n| register(n));
    named.iter().copied().chain(called).chain(read).collect()
}

fn recursive_macro(report: &mut Report) {
    let analysis = report.analysis();
    let index = report.index();
    let sites = index.definition_order();
    // A cycle nothing expands costs nothing to run.
    let found: Vec<(Span, String, String)> = index
        .recursion()
        .iter()
        .filter(|r| r.observed)
        .filter_map(|crate::analysis::machine::Recursion { name, cycle, .. }| {
            let &span = sites.get(name)?;
            let rendered = analysis.interner.cs(*name);
            let message = if cycle.len() > 1 {
                let others: Vec<String> =
                    cycle.iter().filter(|s| *s != name).map(|s| analysis.interner.cs(*s)).collect();
                format!("{rendered} is mutually recursive with {}", others.join(", "))
            } else {
                format!("{rendered} calls itself")
            };
            Some((span, rendered, message))
        })
        .collect();
    for (span, rendered, message) in found {
        report.add(span, &rendered, message, None);
    }
}

fn package_after_preamble(report: &mut Report) {
    let analysis = report.analysis();
    let Some(end) = report.index().document_start() else { return };
    let late = analysis.facts.loads.iter().filter(|load| {
        // A load at `\begin{document}` itself ran in its hooks, where LaTeX still takes one.
        let within = load.span == end || !behind_start(report, load.span, end);
        load.kind.is_package() && report.index().own(load.span.file) && !within
    });
    let late: Vec<_> = late.collect();
    let refused = refused_loads(report, end);
    let found = (late.into_iter())
        .map(|load| (load, "is loaded after `\\begin{document}`"))
        .chain(refused.iter().map(|load| (load, "is requested after `\\begin{document}`, where LaTeX refuses it")));
    for (load, how) in found {
        let edits = report.edits().move_before(load, end);
        report.add_fix(
            load.span,
            &load.name,
            format!("{} {how}", load.name),
            Fix::new("move the `\\usepackage` into the preamble", Applicability::Unsafe, edits),
        );
    }
}

/// Whether `at` is read behind `\begin{document}` at `begin`: also in a file `\input` there.
fn behind_start(report: &Report, mut at: Span, begin: Span) -> bool {
    let loads = &report.analysis().facts.loads;
    // a chain with no cycle passes each load at most once
    for _ in 0..=loads.len() {
        if at.file == begin.file {
            return begin.before(at.line, at.col);
        }
        let Some(load) = loads.iter().find(|l| l.file == Some(at.file)) else { break };
        at = load.span;
    }
    false
}

/// Load requests the kernel refused after `\begin{document}`: `\@onlypreamble` points the
/// command to `\@notprerr`, whose `\errmessage` stands at the call. It is a package request when
/// a preamble meaning of it passes the kernel's `\@pkgextension`.
fn refused_loads(report: &Report, begin: crate::engine::tex::Span) -> Vec<crate::analysis::facts::Load> {
    let analysis = report.analysis();
    let index = report.index();
    let edits = report.edits();
    let mut asks: BTreeMap<Sym, bool> = BTreeMap::new();
    let mut requests =
        |name: Sym| *asks.entry(name).or_insert_with(|| crate::linter::shared::requests_packages(analysis, name));
    let mut out = Vec::new();
    let mut seen = BTreeSet::new();
    // where each error stands, by the command that raised it: a document macro's body may hold the request
    let errors = analysis.facts.occurrences.iter().filter(|o| crate::linter::shared::is_error(analysis, o));
    let mut raised: BTreeMap<Span, Span> = BTreeMap::new();
    for o in errors {
        for by in std::iter::once(o.span).chain(o.expanded) {
            raised.entry(by).or_insert(o.span);
        }
    }
    for expansion in &analysis.facts.expansions {
        let span = expansion.span;
        let Some(&at) = raised.get(&span) else { continue };
        if !behind_start(report, at, begin) {
            continue;
        }
        if index.load_spans().contains(&span) || !requests(expansion.name) {
            continue;
        }
        let Some((options, names)) = edits.load_request(span) else { continue };
        // once per error: the call of a document macro and the request in its body both lead there
        if !seen.insert(at) {
            continue;
        }
        for name in names {
            out.push(crate::analysis::facts::Load {
                name,
                kind: crate::engine::builtins::LoadKind::Package,
                options: options.clone(),
                span: at,
                by: Some(expansion.name),
                file: None,
                path: None,
                status: LoadStatus::NotFollowed,
                required: None,
                provided: None,
                depth: 0,
                certain: false,
                call: None,
            });
        }
    }
    out
}

/// How a message names the dependency file, and what its fix says where satex does not edit it.
/// The document's own depp option may name any file.
fn dependency_file(report: &Report, file: &std::path::Path) -> (String, &'static str) {
    let path = file.to_str().unwrap_or_default();
    match report.edits().sources.editable(report.analysis, path) {
        true => (file.file_name().and_then(|n| n.to_str()).unwrap_or_default().to_string(), ""),
        false => (path.to_string(), " yourself: it is not in the document's folder, so satex leaves it alone"),
    }
}

fn missing_dependency(report: &mut Report) {
    let Some(depp) = &report.analysis.plugins.depp else { return };
    let Some(file) = &depp.file else { return };
    let (name, left) = dependency_file(report, file);
    for needed in depp.missing() {
        let directive = depp.declared.last().and_then(|d| d.directive.as_deref());
        let edits = report.edits().add_dependency(file, &needed.package, directive);
        report.add_fix(
            needed.span,
            &needed.package,
            format!("{} is read from but {name} does not list it", needed.package),
            Fix::new(format!("add `{}` to {name}{left}", needed.package), Applicability::Safe, edits),
        );
    }
}

fn unused_dependency(report: &mut Report) {
    report.absent("used");
    let analysis = report.analysis;
    let Some(depp) = &analysis.plugins.depp else { return };
    let Some(file) = &depp.file else { return };
    let (name, left) = dependency_file(report, file);
    let at = depp
        .loaded
        .as_ref()
        .map(|(span, _)| *span)
        .unwrap_or_else(|| crate::engine::tex::Span::new(analysis.main_file, 1, 1));
    for declared in depp.unused() {
        let edits = report.edits().drop_dependency(file, declared.line, &declared.package);
        report.add_fix(
            at,
            &declared.package,
            format!("{name}:{} lists {}, but nothing the run reads comes from it", declared.line, declared.package),
            Fix::new(
                format!("delete `{}` from {name} if nothing else needs it{left}", declared.package),
                Applicability::Unsafe,
                edits,
            ),
        );
    }
}

/// The command that dumps a format from this document's preamble, as mylatexformat's manual gives
/// it: the `ini` engine, the LaTeX format it starts from, then `mylatexformat.ltx` and the document.
/// A name with a space reaches TeX in quotes of its own, which it needs around a file's name.
fn dump_command(engine: crate::project::config::Engine, job: &str, file: &str) -> String {
    use crate::project::config::Engine;
    let (ini, format) = match engine {
        Engine::LuaTeX => ("luatex", "lualatex"),
        Engine::LuaHBTeX | Engine::LuaJitTeX | Engine::LuaJitHBTeX => (engine.as_str(), "lualatex"),
        Engine::PTeX | Engine::EPTeX => ("eptex", "platex"),
        Engine::UpTeX | Engine::EUpTeX => ("euptex", "uplatex"),
        Engine::XeTeX => ("xetex", "xelatex"),
        // LaTeX needs ε-TeX, so a dump is always pdfTeX's.
        Engine::Tex | Engine::PdfTeX => ("pdftex", "pdflatex"),
    };
    let file = if file.contains(' ') { format!("\"{file}\"") } else { file.to_string() };
    let [job, format, file] = [format!("-jobname={job}"), format!("&{format}"), file];
    crate::plugins::packages::shell(&[ini.into(), "-ini".into(), job, format, "mylatexformat.ltx".into(), file])
}

fn preamble_cost(report: &mut Report) {
    let analysis = report.analysis;
    // `\usepackage` lines only: the class is not a package the message counts.
    let direct = analysis
        .facts
        .loads
        .iter()
        .filter(|l| l.kind == crate::engine::builtins::LoadKind::Package && l.span.file == analysis.main_file)
        .count();
    let (files, steps) = analysis.preamble_cost.unwrap_or((analysis.files.len(), analysis.tex_steps()));
    // Only a preamble that is most of the build, and no small one, is worth a format.
    if !analysis.settings.lints.build_cost.costly(steps, analysis.tex_steps()) {
        return;
    }
    let span = report.index().document_start().unwrap_or_default();
    // no `\\usepackage` of its own: the class is what reads the files (beamer's 375)
    let class = analysis.facts.loads.iter().find(|l| l.kind == crate::engine::builtins::LoadKind::Class);
    let read = crate::util::plural(files, "file");
    let share = steps * 100 / analysis.tex_steps().max(1);
    let message = match class {
        Some(c) if direct == 0 => format!("the class {} reads {read}, {share}% of the tokens the build takes", c.name),
        _ => format!(
            "{} requested directly, {read} read, {share}% of the tokens the build takes",
            crate::util::plural(direct, "package")
        ),
    };
    // A format the build already starts from leaves nothing to suggest.
    // nor does a text piped in, which has no file to name in the command
    if analysis.plugins.preload.is_some() || analysis.file_name(analysis.main_file) == crate::project::overlay::NO_FILE
    {
        report.add(span, "", message, None);
        return;
    }
    let path = analysis.file_name(analysis.main_file).to_string();
    let name = std::path::Path::new(&path);
    let job = name.file_stem().and_then(|s| s.to_str()).unwrap_or("preamble");
    let file = name.file_name().and_then(|s| s.to_str()).unwrap_or(&path);
    let command = dump_command(analysis.plugins.engine, job, file);
    // TeX honors `%&` only as the very first line of the file, and the line names a format
    // that must exist: before the dump the fix is the advice alone.
    let dumped = crate::project::overlay::is_file(&name.with_extension("fmt"));
    // TeX ends the line's name at a space, whatever quotes stand around it
    let line = (!job.contains(' ')).then(|| format!("%&{job}"));
    let start = line.as_ref().map(|l| format!(" or with `{l}` as the document's first line")).unwrap_or_default();
    let fmt = crate::plugins::packages::shell(&[format!("-fmt={job}")]);
    let edits = dumped.then(|| report.edits().insert_first(analysis.main_file, line.as_deref()?)).flatten();
    report.add_fix(
        span,
        "",
        message,
        Fix::new(
            format!("dump the preamble into a format with `{command}`, then build with `{fmt}`{start}"),
            Applicability::Unsafe,
            edits,
        ),
    );
}

fn includeonly_available<'a>(report: &mut Report<'a>) {
    let analysis = report.analysis;
    let preamble = analysis.preamble_cost.map_or(0, |(_, steps)| steps);
    let body = analysis.tex_steps().saturating_sub(preamble);
    let only = analysis.interner.lookup("if@partsw").is_none() || analysis.includeonly();
    // An `\include`d part is read with an `.aux` file of its own (ltfiles.dtx).
    let stem = |f: &'a str| std::path::Path::new(f).file_stem().and_then(|s| s.to_str());
    let aux: BTreeSet<&str> =
        analysis.facts.written_files.iter().filter(|f| f.ends_with(".aux")).filter_map(|f| stem(f)).collect();
    let parts: Vec<&str> = analysis
        .facts
        .loads
        .iter()
        .filter(|l| l.span.file == analysis.main_file && stem(&l.name).is_some_and(|s| aux.contains(s)))
        .map(|l| l.name.as_str())
        .collect();
    let cost = &analysis.settings.lints.build_cost;
    let long = analysis.facts.text.justified(|i| !report.text().code(i)) as u64 >= cost.characters;
    if only || parts.len() < 2 || !long || !cost.costly(body, body + preamble) {
        return;
    }
    let Some(span) = report.index().document_start() else { return };
    let edits = report.edits().insert_before(span, &format!("\\includeonly{{{}}}", parts.join(",")));
    report.add_fix(
        span,
        "",
        format!("the build reads all {} `\\include`'d parts", parts.len()),
        Fix::new("while drafting, list only the parts being written in `\\includeonly`", Applicability::Unsafe, edits),
    );
}
