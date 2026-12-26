//! The formal semantics covers every primitive SaTeX knows: each engine name has a row in
//! `semantics/primitives.tsv`, and each rule a row names is a constructor in
//! `semantics/lean/Satex/Concrete.lean`. Each engine enum variant has a row in
//! `semantics/correspondence.tsv`, and the Rust names the Lean comments cite exist. All of
//! it reads text, so it runs without Lean; `lean` runs the model itself.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use satex::engine::builtins::catalog;
use satex::engine::tex::Interner;
use satex::project::config::Engine;

fn repo(path: &str) -> String {
    let file = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(path);
    std::fs::read_to_string(&file).unwrap_or_else(|e| panic!("{}: {e}", file.display()))
}

struct Row {
    name: String,
    rules: Vec<String>,
    kind: String,
}

/// The rows of the table; a control space is written `\ `.
fn rows() -> Vec<Row> {
    repo("semantics/primitives.tsv")
        .lines()
        .filter(|l| !l.starts_with('#') && !l.starts_with("name\t") && !l.is_empty())
        .map(|l| {
            let cols: Vec<&str> = l.split('\t').collect();
            assert_eq!(cols.len(), 4, "a row has name, rule, source, kind: {l:?}");
            let name = if cols[0] == "\\ " { " ".to_string() } else { cols[0].to_string() };
            let rules = cols[1].split(',').filter(|r| *r != "-").map(str::to_string).collect();
            Row { name, rules, kind: cols[3].to_string() }
        })
        .collect()
}

/// Every name `catalog` registers for some engine: what each engine leaves out, another has.
fn known() -> BTreeSet<String> {
    let mut it = Interner::default();
    let syms: Vec<_> = Engine::ALL.iter().flat_map(|e| catalog(&mut it, *e).into_keys()).collect();
    syms.into_iter().map(|s| it.name(s).to_string()).collect()
}

#[test]
fn every_primitive_has_a_semantics_row() {
    let table: BTreeSet<String> = rows().into_iter().map(|r| r.name).collect();
    let known = known();
    let missing: Vec<_> = known.difference(&table).collect();
    assert!(missing.is_empty(), "primitives without a row in semantics/primitives.tsv: {missing:?}");
    let stale: Vec<_> = table.difference(&known).collect();
    assert!(stale.is_empty(), "rows for names no engine has: {stale:?}");
}

/// The constructors of `inductive <name>` in the Lean source, also several on one line.
fn constructors(lean: &str, inductive: &str) -> Option<BTreeSet<String>> {
    let head = format!("inductive {inductive} ");
    let at = lean.find(&head).or_else(|| lean.find(&format!("inductive {inductive}\n")))?;
    let body = &lean[at + head.len()..];
    let end = ["\ninductive ", "\nend", "\ndef ", "\nmutual", "\nstructure ", "\ntheorem ", "\nabbrev ", "\n/-"]
        .iter()
        .filter_map(|m| body.find(m))
        .min()
        .unwrap_or(body.len());
    Some(
        body[..end]
            .lines()
            .filter_map(|l| l.trim_start().strip_prefix("| "))
            .flat_map(|l| l.split(" -- ").next().unwrap_or(l).split(" | "))
            .filter_map(|l| l.split([' ', ':']).next())
            .map(str::to_string)
            .collect(),
    )
}

/// Every file of the model, as one text.
fn model() -> String {
    files("semantics/lean/Satex", "lean").into_values().collect()
}

/// The files below `dir` with the extension, by their path in the repository.
fn files(dir: &str, ext: &str) -> BTreeMap<String, String> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let (mut out, mut todo) = (BTreeMap::new(), vec![root.join(dir)]);
    while let Some(dir) = todo.pop() {
        for entry in std::fs::read_dir(&dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display())).flatten() {
            let path = entry.path();
            if path.is_dir() {
                todo.push(path);
            } else if path.extension().is_some_and(|e| e == ext) {
                let name = path.strip_prefix(&root).expect("below the root").to_string_lossy().replace('\\', "/");
                out.insert(name, std::fs::read_to_string(&path).expect("readable"));
            }
        }
    }
    out
}

/// The Rust sources of every crate.
fn rust() -> BTreeMap<String, String> {
    let mut all = files("crates", "rs");
    all.extend(files("src", "rs"));
    all
}

/// The variants of `pub enum <name>` in Rust source.
fn variants(source: &str, name: &str) -> Option<BTreeSet<String>> {
    let at = source.find(&format!("pub enum {name} {{"))?;
    let (mut depth, mut out, mut expect) = (0, BTreeSet::new(), true);
    for line in source[at..].lines() {
        let line = line.trim();
        if line.starts_with("//") || line.starts_with("#[") {
            continue;
        }
        let word: String = line.chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
        if depth == 1 && expect && !word.is_empty() {
            out.insert(word);
        }
        depth += line.matches(['{', '(']).count();
        depth -= line.matches(['}', ')']).count();
        // A variant starts after the comma that ends the last one.
        expect = depth == 1 && (line.ends_with(',') || line.ends_with('{'));
        if depth == 0 {
            break;
        }
    }
    Some(out)
}

/// A row of `semantics/correspondence.tsv`: its enum's file and name, the variant, the constructors, the reason.
struct Match {
    file: String,
    of: String,
    variant: String,
    constructors: Vec<String>,
    reason: String,
}

fn matches() -> Vec<Match> {
    let (mut file, mut of, mut out) = (String::new(), String::new(), Vec::new());
    for line in repo("semantics/correspondence.tsv").lines().filter(|l| !l.starts_with('#')) {
        let cols: Vec<&str> = line.split('\t').collect();
        assert!((2..=3).contains(&cols.len()), "a row has two or three columns: {line:?}");
        if cols[0] == "enum" {
            (file, of) = (cols[1].into(), cols[2].into());
            continue;
        }
        out.push(Match {
            file: file.clone(),
            of: of.clone(),
            variant: cols[0].into(),
            constructors: cols[1].split(',').filter(|c| *c != "-").map(str::to_string).collect(),
            reason: cols.get(2).copied().unwrap_or_default().into(),
        });
    }
    out
}

/// The variants the model leaves out, as `Enum::Variant`.
pub fn left_out() -> BTreeSet<String> {
    matches().iter().filter(|m| m.constructors.is_empty()).map(|m| format!("{}::{}", m.of, m.variant)).collect()
}

/// A new kind of meaning, value or test is a new case of every proof. The row
/// makes whoever adds one decide: model it, or say why not.
#[test]
fn every_variant_is_modelled_or_left_out() {
    let (lean, rows) = (model(), matches());
    let mut wrong = Vec::new();
    for (file, of) in rows.iter().map(|m| (&m.file, &m.of)).collect::<BTreeSet<_>>() {
        let listed: BTreeSet<String> = rows.iter().filter(|m| m.of == *of).map(|m| m.variant.clone()).collect();
        let Some(real) = variants(&repo(file), of) else {
            wrong.push(format!("{file} has no enum {of}"));
            continue;
        };
        wrong.extend(real.difference(&listed).map(|v| format!("{of}::{v} has no row")));
        wrong.extend(listed.difference(&real).map(|v| format!("{of}::{v} is listed, the enum has no such variant")));
    }
    for m in &rows {
        if m.constructors.is_empty() && m.reason.is_empty() {
            wrong.push(format!("{}::{} is left out without a reason", m.of, m.variant));
        }
        for c in &m.constructors {
            let (inductive, ctor) = c.split_once('.').unwrap_or((c, ""));
            if !constructors(&lean, inductive).is_some_and(|all| all.contains(ctor)) {
                wrong.push(format!("{}::{}: the model has no {c}", m.of, m.variant));
            }
        }
    }
    assert!(wrong.is_empty(), "semantics/correspondence.tsv is out of step:\n{}", wrong.join("\n"));
}

/// What Rust source defines: functions, types, constants, fields and variants.
fn definitions(source: &str) -> BTreeSet<&str> {
    let item = r"(?m)\b(?:fn|struct|enum|trait|type|const|static|mod|macro_rules!) (\w+)";
    let member = r"(?m)^\s*(?:pub(?:\([a-z ]+\))? )?(\w+)(?::|,| ?\{| ?\()";
    let all = |r: &str| {
        regex::Regex::new(r)
            .expect("a pattern")
            .captures_iter(source)
            .map(|c| c.get(1).expect("a name").as_str())
            .collect::<Vec<_>>()
    };
    all(item).into_iter().chain(all(member)).collect()
}

/// Links take a reader from a rule to its code. A renamed or moved function leaves the rule
/// describing nothing.
#[test]
fn the_rust_names_lean_cites_exist() {
    let sources = rust();
    let src: BTreeMap<&str, BTreeSet<&str>> = sources.iter().map(|(f, s)| (f.as_str(), definitions(s))).collect();
    let cite =
        regex::Regex::new(r"SaTeX ((?:`[^`]+`(?:, )?)+) https://\S+?/blob/main/([\w/.]+\.rs)").expect("a pattern");
    let path = regex::Regex::new(r"`([A-Z]\w+)::(\w+)`").expect("a pattern");
    let mut wrong = BTreeSet::new();
    let mut cited = 0;
    for (file, lean) in files("semantics/lean/Satex", "lean") {
        for c in cite.captures_iter(&lean) {
            for name in c[1].split('`').filter(|n| !n.is_empty() && *n != ", ") {
                cited += 1;
                // `spacefactor (Owned::List)`: the name in parentheses is the Rust one.
                let last = name.trim_end_matches(['(', ')']).rsplit([':', '(']).next().expect("a name");
                if src.get(&c[2]).is_some_and(|s| s.contains(last)) {
                    continue;
                }
                let now: Vec<&str> = src.iter().filter(|(_, s)| s.contains(last)).map(|(f, _)| *f).take(3).collect();
                wrong.insert(match now.is_empty() {
                    true => format!("{file}: `{name}` exists nowhere in src"),
                    false => format!("{file}: `{name}` is not in {}, but in {}", &c[2], now.join(", ")),
                });
            }
        }
        // `Type::method` in running text: some file has the type and the method.
        for c in path
            .captures_iter(&lean)
            .filter(|c| !src.values().any(|s| s.contains(&c[2])) && src.values().any(|s| s.contains(&c[1])))
        {
            wrong.insert(format!("{file}: `{}::{}` exists nowhere in src", &c[1], &c[2]));
        }
    }
    assert!(cited > 50, "only {cited} links were read: the pattern no longer fits the comments");
    assert!(
        wrong.is_empty(),
        "{} names the Lean comments cite are stale:\n{}",
        wrong.len(),
        wrong.into_iter().collect::<Vec<_>>().join("\n")
    );
}

/// Every Lean name in the first column of `mapping.md` must exist. Pins two theorems removed from
/// the model while their rows stayed, which broke the site's build.
#[test]
fn the_lean_names_the_mapping_lists_exist() {
    let lean: String = files("semantics/lean/Satex", "lean").into_values().collect();
    let code = regex::Regex::new(r"`\.?([\w.]+)`").expect("a pattern");
    let mapping = repo("semantics/mapping.md");
    let rows = mapping.lines().filter(|l| l.starts_with("| `")).filter_map(|l| l.split('|').nth(1));
    let names: BTreeSet<&str> =
        rows.flat_map(|c| code.captures_iter(c).map(|c| c.get(1).expect("a name").as_str())).collect();
    assert!(names.len() > 50, "only {} names were read", names.len());
    let words: BTreeSet<&str> = lean.split(|c: char| !c.is_alphanumeric() && c != '_' && c != '\'').collect();
    let gone: Vec<_> = names.iter().filter(|n| !words.contains(n.rsplit('.').next().unwrap_or(n))).collect();
    assert!(gone.is_empty(), "mapping.md lists Lean names that are gone: {gone:?}");
}

/// Intuition: a place in `mapping.md` is a file and names in it, so both can be checked. A line number cannot: it is
/// wrong after the next edit. Pins 78 line numbers up to 2000 lines off and 13 names cited in files they had left.
#[test]
fn the_rust_names_the_mapping_lists_stand_in_the_files_it_cites() {
    let (src, mapping) = (rust(), repo("semantics/mapping.md"));
    let words: BTreeMap<&str, BTreeSet<&str>> = src
        .iter()
        .map(|(file, text)| (file.as_str(), text.split(|c: char| !c.is_alphanumeric() && c != '_').collect()))
        .collect();
    let path = regex::Regex::new(r"[\w/]+\.rs").expect("a pattern");
    let code = regex::Regex::new(r"`([\w:. ]+)`").expect("a pattern");
    let line = regex::Regex::new(r"\.rs:\d+").expect("a pattern");
    let mut wrong: Vec<String> = line.find_iter(&mapping).map(|m| format!("a line number: {}", m.as_str())).collect();
    let mut checked = 0;
    for cell in mapping.lines().filter(|l| l.starts_with("| `")).filter_map(|l| l.split(" | ").nth(1)) {
        let mut cited: Vec<&BTreeSet<&str>> = Vec::new();
        for p in path.find_iter(cell).map(|m| m.as_str()) {
            let before = cited.len();
            cited.extend(words.iter().filter(|(f, _)| format!("/{f}").ends_with(&format!("/{p}"))).map(|(_, w)| w));
            if cited.len() == before {
                wrong.push(format!("no file {p}"));
            }
        }
        if cited.is_empty() {
            continue;
        }
        for name in code.captures_iter(cell).map(|c| c.get(1).expect("a name").as_str()) {
            let last = name.rsplit([':', '.']).next().unwrap_or(name).trim();
            checked += 1;
            if !cited.iter().any(|w| w.contains(last)) {
                wrong.push(format!("`{name}` is in none of the files its row cites: {cell}"));
            }
        }
    }
    assert!(checked > 80, "only {checked} names were read");
    assert!(wrong.is_empty(), "mapping.md is stale:\n{}", wrong.join("\n"));
}

#[test]
fn every_row_names_lean_rules() {
    let lean = repo("semantics/lean/Satex/Concrete.lean");
    let mut wrong = Vec::new();
    for row in rows() {
        assert!(matches!(row.kind.as_str(), "exact" | "over" | "open"), "kind of {:?}: {}", row.name, row.kind);
        assert_eq!(row.rules.is_empty(), row.kind == "open", "{:?}: an open row names no rule, others do", row.name);
        for rule in &row.rules {
            let (inductive, ctor) = rule.split_once('.').unwrap_or((rule, ""));
            if !constructors(&lean, inductive).is_some_and(|c| c.contains(ctor)) {
                wrong.push(format!("{} -> {rule}", row.name));
            }
        }
    }
    assert!(wrong.is_empty(), "rules not found in Concrete.lean: {wrong:?}");
}

/// `--list`, the wiki and the playground print a heading where a group changes, so a group in
/// two pieces gets two headings.
#[test]
fn queries_of_one_group_stand_together() {
    // a query of no group is an older name kept for scripts: no list shows it
    let all = satex::queries::query::Query::ALL.iter().map(|(_, q)| q.group());
    let mut groups: Vec<&str> = all.filter(|g| !g.is_empty()).collect();
    groups.dedup();
    let distinct: std::collections::BTreeSet<&str> = groups.iter().copied().collect();
    assert_eq!(groups.len(), distinct.len(), "{groups:?}");
}
