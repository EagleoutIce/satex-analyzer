//! What completion lists when the engine does not answer in time. It runs on the connection's side and must
//! wait for nothing the engine does.

use std::collections::HashSet;
use std::sync::{Arc, LazyLock};

use lsp_types::{CompletionItem, CompletionList, CompletionTextEdit, InsertTextFormat, Position, Uri};
use regex::Regex;

use crate::fixed::HashMap;

const SHOWN: usize = 200;
const COLD: &str = "*Still working this out: hover again for more.*\n";
const KEPT: usize = 64;
/// Bytes of a bibliography a cold list reads.
const BIB_READ: u64 = 1 << 20;

#[derive(Default)]
pub(super) struct Offers {
    lists: HashMap<(Uri, String), Arc<Vec<CompletionItem>>>,
    names: HashMap<Option<Uri>, Arc<Vec<Name>>>,
}

/// A command, the arguments it takes and the package it is from.
pub(super) type Name = (String, Option<String>, Option<String>);

#[derive(Debug, PartialEq)]
pub(super) struct Place {
    kind: String,
    typed: String,
}

fn letter(c: char) -> bool {
    c.is_alphabetic() || c == '@'
}

fn name_char(c: char) -> bool {
    c.is_alphanumeric() || ":-_./*@".contains(c)
}

impl Place {
    pub(super) fn at(text: &str, pos: Position) -> Option<Place> {
        let line = text.lines().nth(pos.line as usize)?;
        let mut units = 0;
        let end = line.char_indices().find(|(_, c)| {
            let here = units >= pos.character as usize;
            units += c.len_utf16();
            here
        });
        let before = &line[..end.map_or(line.len(), |(i, _)| i)];
        let head = before.trim_end_matches(letter);
        // an even run of `\` is control symbols, no name's start (tex.web §354)
        if (head.len() - head.trim_end_matches('\\').len()) % 2 == 1 {
            return Some(Place { kind: "\\".into(), typed: before[head.len()..].into() });
        }
        let head = before.trim_end_matches(name_char);
        let call = &head[head.rfind('\\')? + 1..];
        let name = &call[..call.find(|c: char| !letter(c))?];
        let open = call.rfind(['{', '['])?;
        let inside = &call[open + 1..];
        if name.is_empty() || inside.contains(['}', ']']) {
            return None;
        }
        let item = inside.rsplit(',').next().unwrap_or_default().trim_start();
        let kind = format!("\\{name}{}{item}", &call[open..=open]);
        Some(Place { kind, typed: before[head.len()..].into() })
    }

    fn fits(&self, label: &str) -> bool {
        label.to_lowercase().contains(&self.typed.to_lowercase())
            && (self.kind != "\\" || self.typed.contains('@') || !label.contains('@'))
    }

    fn words<'t>(&self, text: &'t str) -> impl Iterator<Item = &'t str> {
        let part = if self.kind == "\\" { letter } else { name_char };
        text.match_indices(self.kind.as_str())
            .map(move |(i, kind)| &text[i + kind.len()..])
            .map(move |rest| &rest[..rest.find(|c: char| !part(c)).unwrap_or(rest.len())])
            .filter(move |word| !word.is_empty() && *word != self.typed)
    }
}

fn offer(word: &str, args: Option<&str>, sort_text: String) -> CompletionItem {
    let mut item = CompletionItem { label: word.to_string(), sort_text: Some(sort_text), ..Default::default() };
    let writes = args.map(|a| super::handlers::letters_snippet(word, a));
    if let Some(writes) = writes.filter(|w| w != word) {
        (item.insert_text, item.insert_text_format) = (Some(writes), Some(InsertTextFormat::SNIPPET));
    }
    item
}

/// What `text` and its bibliographies introduce for `place`, with the arguments a command's definer says.
fn introduced(uri: &Uri, text: &str, place: &Place) -> Vec<(String, Option<String>)> {
    static DEFS: LazyLock<[Regex; 5]> = LazyLock::new(|| {
        [
            r"\\(?:[gex]?def|[A-Za-z]*(?:[Nn]ew|[Pp]rovide|[Dd]eclare)[A-Za-z]*\*?)\s*\{?\s*\\([A-Za-z@]+)\s*\}?((?:#\d)*)(?:\[(\d)\](\[)?)?(?:\s*\{([ !+a-zA-Z]*)\})?",
            r"\\[A-Za-z]*(?:[Nn]ew|[Pp]rovide)[A-Za-z]*[Ee]nvironment\*?\s*\{([^}]+)\}",
            r"\\label\s*\{([^}]+)\}",
            r"\\bibitem(?:\[[^\]]*\])?\s*\{([^}]+)\}",
            r"\\(?:bibliography|addbibresource)\s*(?:\[[^\]]*\])?\{([^}]+)\}",
        ]
        .map(|r| Regex::new(r).expect("valid regex"))
    });
    let [command, environment, label, item, database] = &*DEFS;
    let code: String = text.lines().map(|l| [super::handlers::uncommented(l), "\n"].concat()).collect();
    let named = |re: &Regex| re.captures_iter(&code).map(|c| (c[1].to_string(), None)).collect::<Vec<_>>();
    match place.kind.as_str() {
        "\\" => command
            .captures_iter(&code)
            .map(|c| {
                let group = |i: usize| c.get(i).map_or("", |m| m.as_str());
                let count = match group(3).parse::<usize>() {
                    Ok(n) => n.saturating_sub(usize::from(!group(4).is_empty())),
                    Err(_) => group(2).matches('#').count().max(group(5).matches('m').count()),
                };
                (group(1).to_string(), Some("m".repeat(count)))
            })
            .collect(),
        "\\begin{" | "\\end{" => named(environment),
        k if k.ends_with("ref{") => named(label),
        k if k.contains("cite") => {
            let mut keys = named(item);
            let dir = super::handlers::uri_to_path(uri).and_then(|p| p.parent().map(std::path::Path::to_path_buf));
            for found in database.captures_iter(&code) {
                for file in found[1].split(',').map(str::trim) {
                    let file = dir.as_deref().map(|d| d.join(file).with_extension("bib"));
                    let Some(bytes) = file.and_then(|f| crate::util::head(&f, BIB_READ).ok()) else { continue };
                    let entries = String::from_utf8_lossy(&bytes);
                    keys.extend(entries.lines().filter_map(|l| {
                        let (kind, rest) = l.trim_start().strip_prefix('@')?.split_once('{')?;
                        let text = ["string", "preamble", "comment"].iter().any(|s| kind.eq_ignore_ascii_case(s));
                        (!text).then(|| (rest.split(',').next().unwrap_or_default().trim().to_string(), None))
                    }));
                }
            }
            keys
        }
        _ => Vec::new(),
    }
}

/// Whether `line` gives `\name` or the environment `name` a meaning, by the words of the usual definers.
fn defines(line: &str, name: &str) -> bool {
    let line = line.split('%').next().unwrap_or_default();
    [format!("\\{name}"), format!("{{{name}}}")].iter().any(|target| {
        line.match_indices(target.as_str()).any(|(at, _)| {
            let next = line[at + target.len()..].chars().next();
            let maker = line[..at].trim_end().trim_end_matches(['{', '*']).rsplit('\\').next().unwrap_or_default();
            let maker = maker.to_ascii_lowercase();
            let makes = ["new", "renew", "provide", "declare"].iter().any(|w| maker.starts_with(w));
            !next.is_some_and(|c| c.is_alphabetic())
                && (makes || ["def", "gdef", "edef", "xdef", "let"].contains(&maker.as_str()))
        })
    })
}

impl Offers {
    /// Items that also edit elsewhere are not kept, as they only hold at this place.
    pub(super) fn keep(&mut self, uri: &Uri, text: &str, pos: Position, items: &[CompletionItem]) {
        let Some(place) = Place::at(text, pos).filter(|_| !items.is_empty()) else { return };
        let start = pos.character.saturating_sub(place.typed.encode_utf16().count() as u32);
        let start = Position { line: pos.line, character: start };
        let items = items.iter().filter(|i| i.additional_text_edits.is_none()).filter_map(|i| {
            let mut item = i.clone();
            match item.text_edit.take() {
                Some(CompletionTextEdit::Edit(edit)) if edit.range.start != start => return None,
                Some(CompletionTextEdit::InsertAndReplace(_)) => return None,
                Some(_) if item.insert_text.is_none() => item.insert_text_format = Some(InsertTextFormat::PLAIN_TEXT),
                _ => {}
            }
            Some(item)
        });
        let items = Arc::new(items.collect());
        if self.lists.len() >= KEPT {
            self.lists.clear();
        }
        self.lists.insert((uri.clone(), place.kind), items);
    }

    pub(super) fn named(&mut self, uri: Option<Uri>, names: Arc<Vec<Name>>) {
        self.names.insert(uri, names);
    }

    pub(super) fn unread(&mut self, uri: &Uri, brought: Vec<Name>) {
        let said: HashSet<&str> = brought.iter().map(|n| n.0.as_str()).collect();
        let every = self.names.get(&None).into_iter().flat_map(|n| n.iter());
        let every: Vec<Name> = every.filter(|n| !said.contains(n.0.as_str())).cloned().collect();
        self.named(Some(uri.clone()), Arc::new(brought.into_iter().chain(every).collect()));
    }

    pub(super) fn close(&mut self, uri: &Uri) {
        self.lists.retain(|(u, _), _| u != uri);
        self.names.remove(&Some(uri.clone()));
    }

    /// The hover of a command, environment or package from the text and the names at hand, for while no run can say.
    pub(super) fn hover(&self, uri: &Uri, line: &str, col: u32, text: &str) -> Option<String> {
        let (name, command) = super::handlers::word_at(line, col)?;
        if !command {
            let before = &line[..crate::engine::source::byte_of_col(line, col).min(line.len())];
            let call = before.rfind('\\').map_or("", |i| &before[i + 1..]);
            let kind = match call.split(['{', '[']).next().unwrap_or_default() {
                "usepackage" | "RequirePackage" => "Package",
                "documentclass" | "LoadClass" => "Class",
                "begin" | "end" => "Environment",
                _ => return None,
            };
            let about = match kind {
                "Environment" => self.about(uri, &name, text),
                _ => format!("[texdoc {name}](https://texdoc.org/serve/{name}/0)\n\n"),
            };
            return Some(format!("### {kind} `{name}`\n\n{about}{COLD}"));
        }
        let about = self.about(uri, &name, text);
        (!about.is_empty()).then(|| format!("### `\\{name}`\n\n{about}{COLD}"))
    }

    fn about(&self, uri: &Uri, name: &str, text: &str) -> String {
        let mut out = String::new();
        let own = text.lines().enumerate().find(|(_, l)| defines(l, name));
        if let Some(does) = crate::queries::query::describe(name).filter(|_| own.is_none()) {
            out.push_str(&format!("{does}\n\n"));
        }
        let run = self.names.get(&Some(uri.clone())).or_else(|| self.names.get(&None));
        let known = run.and_then(|n| n.iter().find(|n| n.0 == name));
        match (own, known) {
            (Some((at, line)), _) => {
                let line = crate::util::markdown::block(line.trim());
                out.push_str(&format!("Defined in the document, line {}:\n{line}\n\n", at + 1));
            }
            (None, Some((_, args, package))) => {
                if let Some(args) = args {
                    let sig = format!("\\{name}{}", super::handlers::usage(args));
                    out.push_str(&format!("{}\n\n", crate::util::markdown::code(&sig)));
                }
                match package.as_deref() {
                    Some("kernel") => out.push_str("From the LaTeX kernel\n\n"),
                    Some(p) => {
                        out.push_str(&format!("From package `{p}` · [texdoc {p}](https://texdoc.org/serve/{p}/0)\n\n"))
                    }
                    None => {}
                }
            }
            _ => {}
        }
        out
    }

    /// What the text itself introduces for the place, ahead of what a run that did not read it can list.
    pub(super) fn own(uri: &Uri, text: &str, pos: Position) -> Vec<CompletionItem> {
        let Some(place) = Place::at(text, pos) else { return Vec::new() };
        let mut had = HashSet::new();
        (introduced(uri, text, &place).into_iter())
            .filter(|(word, _)| *word != place.typed && place.fits(word) && had.insert(word.clone()))
            .enumerate()
            .map(|(i, (word, args))| offer(&word, args.as_deref(), format!("!{i:04}")))
            .collect()
    }

    pub(super) fn known(&self, uri: &Uri, text: &str, pos: Position) -> CompletionList {
        let Some(place) = Place::at(text, pos) else {
            return CompletionList { is_incomplete: true, items: Vec::new() };
        };
        let kept = self.lists.get(&(uri.clone(), place.kind.clone()));
        let mut items: Vec<CompletionItem> =
            kept.into_iter().flat_map(|l| l.iter()).filter(|i| place.fits(&i.label)).cloned().collect();
        let mut had: HashSet<String> = items.iter().map(|i| i.label.clone()).collect();
        let mut names: Vec<&Name> = Vec::new();
        if place.kind == "\\" {
            let run = self.names.get(&Some(uri.clone())).or_else(|| self.names.get(&None));
            names = run.into_iter().flat_map(|n| n.iter()).collect();
            names.sort_by_key(|&n| (!n.0.starts_with(&place.typed), &n.0));
        }
        let own = introduced(uri, text, &place);
        let args: HashMap<&str, &str> = (names.iter().filter_map(|(n, a, _)| Some((n.as_str(), a.as_deref()?))))
            .chain(own.iter().filter_map(|(n, a)| Some((n.as_str(), a.as_deref()?))))
            .collect();
        let words = (own.iter().map(|(n, _)| (0, n.as_str())))
            .chain(place.words(text).map(|w| (0, w)))
            .chain(names.iter().map(|(n, ..)| (1, n.as_str())));
        for (rank, word) in words {
            if items.len() >= SHOWN {
                break;
            }
            if place.fits(word) && had.insert(word.to_string()) {
                items.push(offer(word, args.get(word).copied(), format!("~{rank}{:04}", items.len())));
            }
        }
        CompletionList { is_incomplete: true, items }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn end(line: &str) -> Position {
        Position { line: 0, character: line.encode_utf16().count() as u32 }
    }

    fn at(line: &str) -> Option<(String, String)> {
        Place::at(line, end(line)).map(|p| (p.kind, p.typed))
    }

    fn labels(list: &CompletionList) -> Vec<&str> {
        list.items.iter().map(|i| i.label.as_str()).collect()
    }

    #[test]
    fn a_place_is_named_by_its_command_and_bracket() {
        let is = |line: &str, kind: &str, typed: &str| {
            assert_eq!(at(line), Some((kind.into(), typed.into())), "{line}");
        };
        is("ä \\sec", "\\", "sec");
        is("\\", "\\", "");
        is("\\usepackage[utf8]{input", "\\usepackage{", "input");
        is("see \\cite{knuth:84, lam", "\\cite{", "lam");
        is("\\includegraphics[width=.5", "\\includegraphics[width=", ".5");
        assert_eq!(at("\\\\foo"), None);
        assert_eq!(at("\\emph{a} (b"), None);
        assert_eq!(at("plain"), None);
    }

    #[test]
    fn a_cold_start_lists_the_words_of_the_text() {
        let uri: Uri = "file:///a.tex".parse().unwrap();
        let text = "\\sec\n\\section{A}\\label{fig:a}\\begin{figure}\n\\ref{fig:b}\n";
        let offers = Offers::default();
        let list = offers.known(&uri, text, end("\\sec"));
        assert!(list.is_incomplete);
        assert_eq!(labels(&list), ["section"]);
        let list = offers.known(&uri, &format!("\\begin{{fi\n{text}"), end("\\begin{fi"));
        assert_eq!(labels(&list), ["figure"]);
    }

    #[test]
    fn a_cold_start_lists_what_the_text_defines() {
        let uri: Uri = "file:///a.tex".parse().unwrap();
        let text = "\\newcommand\\one[1]{#1}\\newcommand{\\opt}[2][d]{}\\def\\onedef#1{}\n\
                    \\NewDocumentCommand{\\onedoc}{s m m}{}\\newenvironment{mine}{}{}\\label{eq:a}\\bibitem[x]{knuth}\n";
        let offers = Offers::default();
        let of = |typed: &str| {
            let list = offers.known(&uri, &format!("{typed}\n{text}"), end(typed));
            let written = |i: &CompletionItem| i.insert_text.clone().unwrap_or_else(|| i.label.clone());
            list.items.iter().map(written).collect::<Vec<_>>()
        };
        assert_eq!(of("\\one"), ["one{$1}$0", "onedef{$1}$0", "onedoc{$1}{$2}$0"]);
        assert_eq!(of("\\opt"), ["opt{$1}$0"]);
        assert_eq!(of("\\begin{mi"), ["mine"]);
        assert_eq!(of("\\cref{"), ["eq:a"]);
        assert_eq!(of("\\citep{kn"), ["knuth"]);
        let text = format!("\\on\n{text}");
        let own = Offers::own(&uri, &text, end("\\on"));
        assert_eq!(own.iter().map(|i| i.label.as_str()).collect::<Vec<_>>(), ["one", "onedef", "onedoc"]);
    }

    #[test]
    fn a_kept_list_holds_at_another_line() {
        let uri: Uri = "file:///a.tex".parse().unwrap();
        let line = "\\cite{lam";
        let range = |start| lsp_types::Range { start: Position { line: 0, character: start }, end: end(line) };
        let edit = |start| lsp_types::TextEdit { range: range(start), new_text: "x}".into() };
        let item = |label: &str, start: u32| CompletionItem {
            label: label.into(),
            text_edit: Some(CompletionTextEdit::Edit(edit(start))),
            ..Default::default()
        };
        let loads = CompletionItem { additional_text_edits: Some(vec![edit(0)]), ..item("lamport:load", 6) };
        let mut offers = Offers::default();
        offers.keep(&uri, line, end(line), &[item("lamport", 6), item("lampe", 0), loads, item("knuth", 6)]);
        let list = offers.known(&uri, "\n\\cite{lam", Position { line: 1, character: 9 });
        assert_eq!(labels(&list), ["lamport"]);
        assert!(list.items[0].text_edit.is_none());
        offers.close(&uri);
        assert!(offers.known(&uri, line, end(line)).items.is_empty());
    }

    #[test]
    fn a_hover_without_a_run_says_what_the_text_and_names_say() {
        let uri: Uri = "file:///a.tex".parse().unwrap();
        let text = "\\usepackage{csquotes}\n\\newcommand\\hi[1]{Hello #1}\n\\hi{x} \\enquote{y} \\zzz\n";
        let mut offers = Offers::default();
        offers.unread(&uri, vec![("enquote".into(), Some("m".into()), Some("csquotes".into()))]);
        let at = |line: usize, col: u32| offers.hover(&uri, text.lines().nth(line).unwrap(), col, text);
        let package = at(0, 15).unwrap();
        assert!(package.starts_with("### Package `csquotes`") && package.contains("texdoc csquotes"), "{package}");
        let own = at(2, 2).unwrap();
        assert!(own.contains("Defined in the document, line 2") && own.contains("hover again for more"), "{own}");
        let brought = at(2, 9).unwrap();
        assert!(brought.contains("`\\enquote{⟨arg1⟩}`") && brought.contains("From package `csquotes`"), "{brought}");
        assert_eq!(at(2, 22), None);
    }

    #[test]
    fn names_follow_the_run() {
        let uri: Uri = "file:///a.tex".parse().unwrap();
        let mut offers = Offers::default();
        let names = |n: &[&str]| Arc::new(n.iter().map(|n| (n.to_string(), None, None)).collect::<Vec<_>>());
        offers.named(None, names(&["relax", "@relax", "norelax"]));
        assert_eq!(labels(&offers.known(&uri, "\\rel", end("\\rel"))), ["relax", "norelax"]);
        assert_eq!(labels(&offers.known(&uri, "\\@rel", end("\\@rel"))), ["@relax"]);
        offers.unread(&uri, vec![("relate".into(), Some("om".into()), None)]);
        let list = offers.known(&uri, "\\rel", end("\\rel"));
        assert_eq!(labels(&list), ["relate", "relax", "norelax"]);
        assert_eq!(list.items[0].insert_text.as_deref(), Some("relate{$1}$0"));
        assert_eq!(list.items[1].insert_text, None);
        offers.named(Some(uri.clone()), names(&["relative"]));
        assert_eq!(labels(&offers.known(&uri, "\\rel", end("\\rel"))), ["relative"]);
    }
}
