//! Which environments of a manual show their body as it is, by what defines them: no list of names. An environment
//! or the command that makes it is such, where what its definition reaches, macro by macro through the sources the
//! manual loads, makes the backslash an ordinary character.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};

use super::kept;
use super::markup::group;
use crate::engine::builtins::primitive_names;
use crate::engine::engines::Engine;

/// The files followed from a manual, and how many definitions deep a name is read.
const FILES: usize = 400;
const DEPTH: usize = 3;

/// The sources a manual loads by name, with the files beside each package: those hold what it loads by a made name.
pub(super) fn loaded(root: &Path, texts: &[(PathBuf, String)]) -> Vec<String> {
    let mut seen: HashSet<PathBuf> = texts.iter().map(|(path, _)| path.clone()).collect();
    let mut found = Vec::new();
    // what `\begin{verbatim}` means is the format's
    let format = std::iter::once("latex.ltx".to_string());
    let mut ask: VecDeque<String> = format.chain(texts.iter().flat_map(|(_, text)| loads(text))).collect();
    let mut beside = HashSet::new();
    while let Some(file) = ask.pop_front() {
        if found.len() >= FILES {
            break;
        }
        let Some(path) = kept::class(root, file) else { continue };
        let folder = path.parent().filter(|_| path.extension().is_some_and(|e| e == "sty"));
        if let Some(folder) = folder.filter(|folder| beside.insert(folder.to_path_buf())) {
            let code = |p: &PathBuf| p.extension().is_some_and(|e| e == "tex" || e == "sty");
            let mut there: Vec<PathBuf> = super::entries_of(folder).filter(code).collect();
            there.sort();
            ask.extend(there.iter().filter_map(|p| p.file_name()?.to_str().map(String::from)));
        }
        if !seen.insert(path.clone()) {
            continue;
        }
        let Ok(bytes) = super::read(&path) else { continue };
        let text = String::from_utf8_lossy(&bytes).into_owned();
        // the format's own loads are no package of the manual
        if path.extension().is_none_or(|e| e != "ltx") {
            ask.extend(loads(&text));
        }
        found.push(text);
    }
    found
}

/// The files `text` asks for by a written name.
fn loads(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in text.lines() {
        let line = code(line);
        for (at, _) in line.match_indices('\\') {
            let rest = &line[at + 1..];
            let (command, mut after) = split_name(rest);
            let extension = match command {
                "usepackage" | "RequirePackage" => ".sty",
                "documentclass" | "LoadClass" => ".cls",
                "input" | "include" => "",
                _ => continue,
            };
            after = skip_optional(after);
            let names = match group(after, '{', '}') {
                Some((inner, _)) => inner,
                None if command == "input" => after.split_whitespace().next().unwrap_or_default(),
                None => continue,
            };
            for name in names.split(',').map(str::trim) {
                if name.is_empty() || name.contains(['\\', '#']) {
                    continue;
                }
                let suffix = if extension.is_empty() && !name.contains('.') { ".tex" } else { extension };
                out.push(format!("{name}{suffix}"));
            }
        }
    }
    out
}

/// A line without its comment.
fn code(line: &str) -> &str {
    let mut escaped = false;
    let comment = line.char_indices().find(|&(_, c)| {
        let found = c == '%' && !escaped;
        escaped = c == '\\' && !escaped;
        found
    });
    &line[..comment.map_or(line.len(), |(at, _)| at)]
}

/// The name of the command that begins `rest`, and what follows it.
fn split_name(rest: &str) -> (&str, &str) {
    let letter = |c: char| c.is_ascii_alphabetic() || matches!(c, '@' | '_' | ':');
    rest.split_at(rest.find(|c| !letter(c)).unwrap_or(rest.len()))
}

fn skip_optional(mut rest: &str) -> &str {
    rest = rest.trim_start();
    rest = rest.strip_prefix('*').unwrap_or(rest).trim_start();
    while let Some((_, after)) = group(rest, '[', ']') {
        rest = after.trim_start();
    }
    rest
}

/// The names a command of a definition can give: `\x` or `{x}`.
fn defined(rest: &str) -> Option<(&str, &str)> {
    let rest = rest.trim_start().strip_prefix('*').unwrap_or(rest).trim_start();
    let (inner, after) = match group(rest, '{', '}') {
        Some((inner, after)) => (inner.trim(), after),
        None => {
            let (name, after) = split_name(rest.strip_prefix('\\')?);
            return (!name.is_empty()).then_some((name, after));
        }
    };
    let name = inner.strip_prefix('\\').unwrap_or(inner);
    let written = !name.is_empty() && !name.contains(['\\', '#', ' ']);
    written.then_some((name, after))
}

/// The text of the group that begins `rest`: an escaped brace opens none.
fn braced(rest: &str) -> Option<&str> {
    let body = rest.trim_start().strip_prefix('{')?;
    let (mut depth, mut escaped) = (0_usize, false);
    for (at, c) in body.char_indices() {
        match c {
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            '{' => depth += 1,
            '}' if depth == 0 => return Some(&body[..at]),
            '}' => depth -= 1,
            _ => {}
        }
    }
    None
}

/// Each name `text` defines with what it is defined as.
fn definitions<'t>(text: &'t str, out: &mut HashMap<&'t str, Vec<&'t str>>) {
    for (at, _) in text.match_indices('\\') {
        let (command, rest) = split_name(&text[at + 1..]);
        let primitive = matches!(command, "def" | "gdef" | "edef" | "xdef");
        let found = if primitive {
            rest.trim_start().strip_prefix('\\').map(split_name).and_then(|(name, after)| {
                let open = after.find('{')?;
                Some((name, braced(&after[open..])?))
            })
        } else if command == "let" {
            rest.trim_start().strip_prefix('\\').map(split_name).and_then(|(name, after)| {
                let after = after.trim_start().strip_prefix('=').unwrap_or(after).trim_start();
                let (of, _) = split_name(after.strip_prefix('\\')?);
                Some((name, &after[..of.len() + 1]))
            })
        } else if command.contains("new") || command.starts_with("Declare") || command.starts_with("provide") {
            defined(rest).and_then(|(name, after)| {
                let mut after = skip_optional(after);
                // a signature stands before the body
                if command.contains("Document") {
                    after = skip_optional(group(after, '{', '}')?.1);
                }
                Some((name, braced(after)?))
            })
        } else {
            None
        };
        if let Some((name, body)) = found.filter(|(name, _)| !name.is_empty()) {
            out.entry(name).or_default().push(body);
        }
    }
}

/// Whether `body` makes the backslash an ordinary character.
fn takes_backslash(body: &str) -> bool {
    if body.contains("\\dospecials") && (body.contains("\\@makeother") || body.contains("\\catcode")) {
        return true;
    }
    if body.contains("\\@makeother\\\\") {
        return true;
    }
    body.match_indices("\\catcode`\\\\").any(|(at, found)| {
        let value = body[at + found.len()..].trim_start();
        let value = value.strip_prefix('=').unwrap_or(value).trim_start();
        ["11", "12", "13", "\\active"].iter().any(|v| value.starts_with(v))
    })
}

/// Whether `body` defines an environment that an argument names: it gives the end a name too.
fn names_by_argument(body: &str) -> bool {
    let ends = ["environment{#", "Environment{#", "Environment {#", "@namedef{end#", "csname end#"];
    ends.iter().any(|made| body.contains(made))
}

/// The text outside the braces of `body`: what stands there still holds as the environment's body is read.
fn top(body: &str) -> String {
    let (mut depth, mut escaped, mut out) = (0_i32, false, String::new());
    for c in body.chars() {
        match c {
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            '{' => depth += 1,
            '}' => depth -= 1,
            _ => {}
        }
        if depth <= 0 {
            out.push(c);
        }
    }
    out
}

struct Sourced<'t> {
    bodies: HashMap<&'t str, Vec<&'t str>>,
    known: HashMap<(&'t str, usize), bool>,
}

impl<'t> Sourced<'t> {
    fn reaches(&mut self, name: &str, depth: usize) -> bool {
        // what some file redefines a primitive as is not what a body that names it runs
        if primitive_names(Engine::DEFAULT).contains_key(name) {
            return false;
        }
        let Some((&name, bodies)) = self.bodies.get_key_value(name) else { return false };
        if let Some(&known) = self.known.get(&(name, depth)) {
            return known;
        }
        if depth == 0 {
            return false;
        }
        let bodies = bodies.clone();
        self.known.insert((name, depth), false);
        let found = bodies.iter().any(|body| self.holds(&top(body), depth - 1));
        self.known.insert((name, depth), found);
        found
    }

    fn holds(&mut self, body: &str, depth: usize) -> bool {
        takes_backslash(body) || used(body).any(|used| self.reaches(used, depth))
    }

    /// Whether `name` makes an environment that shows its body as it is, named by an argument: there the braces of
    /// the maker hold the definition.
    fn makes(&mut self, name: &str, depth: usize) -> bool {
        let Some(bodies) = self.bodies.get(name).cloned() else { return false };
        bodies.iter().any(|body| {
            names_by_argument(body) && self.holds(body, DEPTH)
                || depth > 0 && used(body).any(|used| used != name && self.makes(used, depth - 1))
        })
    }
}

/// The names of the commands in `body`.
fn used(body: &str) -> impl Iterator<Item = &str> {
    body.match_indices('\\').map(|(at, _)| split_name(&body[at + 1..]).0).filter(|name| !name.is_empty())
}

/// The names of `candidates` that show their body as it is.
pub(super) fn verbatim<'n>(
    root: Option<&Path>,
    texts: &[(PathBuf, String)],
    candidates: &HashSet<&'n str>,
) -> HashSet<&'n str> {
    let loaded = root.map_or_else(Vec::new, |root| loaded(root, texts));
    let all: Vec<String> = (texts.iter().map(|(_, text)| text).chain(&loaded))
        .map(|text| text.lines().map(code).collect::<Vec<_>>().join("\n"))
        .collect();
    let mut sourced = Sourced { bodies: HashMap::new(), known: HashMap::new() };
    // the format comes first of what is loaded, and none of its commands makes such an environment
    let mut format = HashMap::new();
    if let Some(text) = all.get(texts.len()) {
        definitions(text, &mut format);
    }
    all.iter().for_each(|text| definitions(text, &mut sourced.bodies));
    let mut found: HashSet<&str> = candidates.iter().copied().filter(|name| sourced.reaches(name, DEPTH)).collect();
    // `\maker{name}`: the command that makes the environment
    let mut makers: HashMap<&str, bool> = HashMap::new();
    for text in &all {
        for (at, _) in text.match_indices('\\') {
            let (command, rest) = split_name(&text[at + 1..]);
            let Some((name, _)) = group(skip_optional(rest), '{', '}') else { continue };
            let Some(&name) = candidates.get(name) else { continue };
            // a manual writes no internal command to make its environments
            let own = !command.is_empty() && !command.contains('@') && !format.contains_key(command);
            if own && *makers.entry(command).or_insert_with(|| sourced.makes(command, 1)) {
                found.insert(name);
            }
        }
    }
    found
}
