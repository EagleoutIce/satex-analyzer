//! Examples of use in a manual: the bodies of its verbatim environments, linked to the names they use as code.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use super::{Audience, Entry};
use crate::project::config::DocsConfig;

/// How many examples a name keeps.
const KEPT: usize = 3;

/// The body of one environment of the manual.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Example {
    /// Its file, where not the one of the description.
    pub path: Option<String>,
    /// Its first and last line, from 1.
    pub line: usize,
    pub end: usize,
    /// Its text where the file is not at hand (a `.satex-docs` file).
    pub text: Option<String>,
}

impl Example {
    /// Its text; `own` is the file of the description.
    pub fn text(&self, own: &str) -> Option<String> {
        if self.text.is_some() {
            return self.text.clone();
        }
        let path = Path::new(self.path.as_deref().unwrap_or(own));
        let source = source(path)?;
        let count = (self.end + 1).saturating_sub(self.line);
        let lines: Vec<&str> =
            source.lines().skip(self.line.saturating_sub(1)).take(count).map(|l| uncommented(path, l)).collect();
        Some(unindented(&lines))
    }
}

/// The text of `path`, the last one read kept: the examples of a package mostly stand in one file.
fn source(path: &Path) -> Option<Rc<str>> {
    thread_local!(static LAST: RefCell<Option<(PathBuf, Rc<str>)>> = const { RefCell::new(None) });
    let kept = LAST.with_borrow(|last| last.as_ref().filter(|(p, _)| p == path).map(|(_, text)| text.clone()));
    kept.or_else(|| {
        let text: Rc<str> = String::from_utf8_lossy(&super::read(path).ok()?).into();
        LAST.set(Some((path.to_path_buf(), text.clone())));
        Some(text)
    })
}

/// A line of a `.dtx` without the `%` that makes it documentation.
fn uncommented<'a>(path: &Path, line: &'a str) -> &'a str {
    match line.strip_prefix('%') {
        Some(rest) if path.extension().is_some_and(|e| e == "dtx") => rest.strip_prefix(' ').unwrap_or(rest),
        _ => line,
    }
}

fn unindented(lines: &[&str]) -> String {
    let indent = |l: &&str| l.len() - l.trim_start_matches(' ').len();
    let common = lines.iter().filter(|l| !l.trim().is_empty()).map(indent).min().unwrap_or(0);
    lines.iter().map(|l| l.get(common..).unwrap_or("").trim_end()).collect::<Vec<_>>().join("\n")
}

struct Block<'t> {
    file: &'t Path,
    name: &'t str,
    /// The line of its `\begin`, from 1, and of its `\end`.
    begin: usize,
    end: usize,
    body: Vec<&'t str>,
}

/// The name of the environment that `line` begins with `word`.
fn environment<'l>(line: &'l str, word: &str) -> Option<&'l str> {
    Some(line.trim_start().strip_prefix(word)?.strip_prefix('{')?.split_once('}')?.0)
}

/// Each `\begin{…}` at the start of a line with the lines up to the first `\end` of its name.
fn blocks<'t>(file: &'t Path, text: &'t str) -> Vec<Block<'t>> {
    let lines: Vec<&str> = text.lines().map(|l| uncommented(file, l)).collect();
    // in a `.dtx` a body without `%` is the package's own code, no example of use
    let dtx = file.extension().is_some_and(|e| e == "dtx");
    let code: Vec<bool> = text.lines().map(|l| dtx && !l.starts_with('%')).collect();
    let mut ends: HashMap<&str, Vec<usize>> = HashMap::new();
    for (at, line) in lines.iter().enumerate() {
        if let Some(name) = environment(line, "\\end") {
            ends.entry(name).or_default().push(at);
        }
    }
    let block = |(at, line): (usize, &&'t str)| {
        let name = environment(line, "\\begin")?;
        let ends = ends.get(name)?;
        let end = *ends.get(ends.partition_point(|end| *end <= at))?;
        if !code[at] && code.get(at + 1) == Some(&true) {
            return None;
        }
        Some(Block { file, name, begin: at + 1, end: end + 1, body: lines[at + 1..end].to_vec() })
    };
    lines.iter().enumerate().filter_map(block).collect()
}

/// Whether braces and environments close within the body.
fn complete(body: &[&str]) -> bool {
    let (mut braces, mut environments) = (0_i64, 0_i64);
    for line in body {
        let mut chars = line.char_indices();
        while let Some((at, c)) = chars.next() {
            match c {
                '%' => break,
                '\\' => {
                    environments += i64::from(line[at..].starts_with("\\begin{"));
                    environments -= i64::from(line[at..].starts_with("\\end{"));
                    if !chars.clone().next().is_some_and(|(_, c)| c.is_ascii_alphabetic()) {
                        chars.next();
                    }
                }
                '{' => braces += 1,
                '}' => braces -= 1,
                _ => {}
            }
            if braces < 0 || environments < 0 {
                return false;
            }
        }
    }
    braces == 0 && environments == 0
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Kind {
    Command,
    Environment,
    Key,
}

/// How many `{…}` follow, past a star and `[…]`.
fn arguments(mut rest: &str) -> usize {
    use super::markup::group;
    rest = rest.strip_prefix('*').unwrap_or(rest);
    let mut count = 0;
    loop {
        rest = rest.trim_start();
        match (group(rest, '{', '}'), group(rest, '[', ']')) {
            (Some((_, after)), _) => (count, rest) = (count + 1, after),
            (None, Some((_, after))) => rest = after,
            (None, None) => return count,
        }
    }
}

/// What the body uses as code, each with how many arguments it gets there.
fn used<'t>(body: &'t str) -> HashMap<(Kind, &'t str), usize> {
    let mut used = HashMap::new();
    let mut add = |kind, name: &'t str, given: usize| {
        let most = used.entry((kind, name)).or_insert(0);
        *most = given.max(*most);
    };
    for line in body.lines() {
        let mut end = line.len();
        let mut chars = line.char_indices();
        while let Some((at, c)) = chars.next() {
            if c == '%' {
                end = at;
                break;
            }
            if c != '\\' {
                continue;
            }
            let rest = &line[at + 1..];
            let length = rest.find(|c: char| !(c.is_ascii_alphabetic() || c == '@')).unwrap_or(rest.len());
            if length == 0 {
                chars.next();
                continue;
            }
            let (name, after) = rest.split_at(length);
            add(Kind::Command, name, arguments(after));
            if name == "begin"
                && let Some((environment, after)) = super::markup::group(after, '{', '}')
            {
                add(Kind::Environment, environment, arguments(after));
            }
        }
        for part in line[..end].split(['[', ']', '{', '}', ',']) {
            let key = part.split_once('=').map_or(part, |(key, _)| key).trim();
            if !key.is_empty() && !key.contains('\\') {
                add(Kind::Key, key, 0);
            }
        }
    }
    used
}

/// What an entry documents and how many arguments its usage shows. A package option is no code.
fn documented(entry: &Entry) -> Option<(&[Kind], &str, usize)> {
    if entry.audience != Audience::User || entry.name.starts_with("option:") {
        return None;
    }
    let usage = entry.usage.as_deref().unwrap_or_default();
    let wanted = usage.strip_prefix("\\begin").map_or(usage, |u| u.split_once('}').map_or(u, |(_, rest)| rest));
    let wanted = wanted.matches("{⟨").count();
    Some(match usage {
        _ if usage.starts_with("\\begin{") => (&[Kind::Environment], &entry.name, wanted),
        _ if usage.is_empty() || usage.starts_with('\\') => (&[Kind::Command, Kind::Environment], &entry.name, wanted),
        _ => (&[Kind::Key], entry.name.rsplit('/').next().unwrap_or(&entry.name), 0),
    })
}

/// Gives each user entry its best examples: with the arguments its usage shows, near its description, short.
pub(super) fn link(
    config: &DocsConfig,
    root: Option<&Path>,
    texts: &[(PathBuf, String)],
    entries: &mut HashMap<String, Entry>,
) {
    if entries.values().all(|e| documented(e).is_none() || !e.examples.is_empty()) {
        return;
    }
    let mut all: Vec<Block> = texts.iter().flat_map(|(path, text)| blocks(path, text)).collect();
    let names = all.iter().map(|b| b.name).collect();
    let mut verbatim = super::verbatim::verbatim(root, texts, &names);
    verbatim.extend(config.example_environments.iter().map(String::as_str));
    // what stands in verbatim text begins nothing
    let mut over: (&Path, usize) = (Path::new(""), 0);
    all.retain(|b| {
        let inside = b.file == over.0 && b.begin < over.1;
        let shown = !inside && verbatim.contains(b.name);
        if shown {
            over = (b.file, b.end);
        }
        // one that holds the package's code documents it, and is no example
        let code = b.body.iter().any(|l| l.contains("{macrocode}") || l.starts_with("<*"));
        shown
            && !code
            && b.body.len() <= config.example_lines
            && b.body.iter().any(|l| l.contains('\\'))
            && complete(&b.body)
    });
    let bodies: Vec<String> = all.iter().map(|b| unindented(&b.body)).collect();
    let uses: Vec<_> = bodies.iter().map(|b| used(b)).collect();
    let mut with: HashMap<(Kind, &str), Vec<usize>> = HashMap::new();
    for (at, names) in uses.iter().enumerate() {
        for name in names.keys() {
            with.entry(*name).or_default().push(at);
        }
    }
    for entry in entries.values_mut().filter(|e| e.examples.is_empty()) {
        let Some((kinds, name, wanted)) = documented(entry) else { continue };
        let own = entry.at.as_ref().map(|p| (p.path.as_str(), p.line));
        let mut found: Vec<(_, usize)> = Vec::new();
        for kind in kinds {
            for &at in with.get(&(*kind, name)).into_iter().flatten() {
                let block = &all[at];
                let distance = own
                    .filter(|(path, _)| block.file == Path::new(path))
                    .map_or(usize::MAX, |(_, line)| line.abs_diff(block.begin));
                // without its arguments it is named there, not used (`\cmd{\cref}`)
                if uses[at][&(*kind, name)] < wanted {
                    continue;
                }
                // within a screen of the description is beside it
                found.push(((distance > 60, block.body.len(), distance), at));
            }
        }
        found.sort_unstable();
        let mut seen = HashSet::new();
        found.retain(|(_, at)| seen.insert(&bodies[*at]));
        entry.examples = found
            .into_iter()
            .take(KEPT)
            .map(|(_, at)| {
                let block = &all[at];
                let path = block.file.to_string_lossy().into_owned();
                let path = Some(path).filter(|path| own.is_none_or(|(own, _)| own != path));
                Example { path, line: block.begin + 1, end: block.end - 1, text: None }
            })
            .collect();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(name: &str, usage: &str) -> (String, Entry) {
        let entry = Entry {
            name: name.into(),
            usage: Some(usage.into()),
            text: None,
            audience: Audience::User,
            from: "m".into(),
            link: None,
            at: None,
            examples: Vec::new(),
        };
        (name.into(), entry)
    }

    #[test]
    fn an_example_is_whole_short_and_linked_by_its_tokens() {
        let long = "\\bar\n".repeat(30);
        let manual = format!(
            "% \\documentclass{{article}}\n%    \\begin{{verbatim}}\n%    \\toprule \\midrule % \\other\n%    \\end{{verbatim}}\n\
             % \\begin{{verbatim}}\n% \\bar{{\n% \\end{{verbatim}}\n% \\begin{{verbatim}}\n{long}% \\end{{verbatim}}\n\
             % \\begin{{center}}\n% \\bar\n% \\end{{center}}\n% \\begin{{verbatim}}\n% \\bar{{x}} \\toprulex\n% \\end{{verbatim}}\n\
             \\documentclass{{article}}\n\\begin{{document}}\n"
        );
        let texts = vec![(PathBuf::from("doc/latex/m/m.dtx"), manual)];
        let mut entries: HashMap<String, Entry> =
            ["toprule", "midrule", "other", "bar"].map(|n| entry(n, &format!("\\{n}"))).into();
        entries.extend([entry("bar", "\\bar{⟨x⟩}")]);
        let given = DocsConfig { example_environments: vec!["verbatim".into()], ..Default::default() };
        link(&given, None, &texts, &mut entries);
        let lines = |n: &str| entries[n].examples.iter().map(|e| (e.line, e.end)).collect::<Vec<_>>();
        assert_eq!(lines("toprule"), [(3, 3)]);
        assert_eq!(lines("midrule"), [(3, 3)]);
        assert_eq!(lines("other"), []);
        // not the unbalanced one, the long one or the one TeX runs
        assert_eq!(lines("bar").len(), 1, "{:?}", lines("bar"));
    }

    #[test]
    fn an_environment_defined_by_a_verbatim_one_shows_its_body() {
        // the maker is known by what it does, not by its name
        let manual = "\\def\\verbatim{\\let\\do\\@makeother\\dospecials}\n\\def\\make#1{\\newenvironment{#1}{\\verbatim}{}}\n\
                      \\newenvironment{shown}{\\verbatim}{\\endverbatim}\n\\make{code}\n\
                      \\newenvironment{run}{\\center}{}\n\\begin{shown}\n\\a\n\\end{shown}\n\
                      \\begin{code}\n\\b\n\\end{code}\n\\begin{run}\n\\c\n\\end{run}\n";
        let texts = vec![(PathBuf::from("m.tex"), manual.to_string())];
        let mut entries: HashMap<String, Entry> = ["a", "b", "c"].map(|n| entry(n, &format!("\\{n}"))).into();
        link(&DocsConfig::default(), None, &texts, &mut entries);
        let found = ["a", "b", "c"].map(|n| entries[n].examples.len());
        assert_eq!(found, [1, 1, 0]);
    }

    #[test]
    fn a_text_is_read_without_the_comment_marks_of_a_dtx() {
        let file = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/scratch"))
            .join(format!("example-{}.dtx", std::process::id()));
        std::fs::create_dir_all(file.parent().expect("a folder")).unwrap();
        std::fs::write(&file, "% \\begin{verbatim}\n%   \\a{\n%     b}\n% \\end{verbatim}\n").unwrap();
        let example = Example { path: None, line: 2, end: 3, text: None };
        let text = example.text(&file.to_string_lossy());
        std::fs::remove_file(&file).ok();
        assert_eq!(text.as_deref(), Some("\\a{\n  b}"));
    }

    #[test]
    fn no_manual_is_too_broken() {
        const OWN: [&str; 9] = ["\\begin{", "\\end{", "a}", "{", "}", "\\", "%", "\n", "\\documentclass"];
        for text in crate::util::broken(&OWN, 14, 10_000) {
            let found = blocks(Path::new("a.dtx"), &text);
            found.iter().for_each(|b| _ = (complete(&b.body), used(&unindented(&b.body))));
        }
    }
}
