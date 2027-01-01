//! The doc/ltxdoc convention (doc.dtx): `\DescribeMacro{\x}` before the
//! user documentation of `\x`, `\begin{macro}{\x}` before its code.

use std::path::Path;

use super::markup::{
    Places, anchors, argument, description, environments, group, names, placeholders, render, unquoted, usage,
    variants, with_stars,
};
use super::{Audience, DocPlugin, Entry, stem};
use crate::project::config::DocsConfig;

pub struct Ltxdoc;

impl DocPlugin for Ltxdoc {
    fn mine(&self, config: &DocsConfig, file: &Path, text: &str, out: &mut Vec<Entry>) {
        let from = stem(file);
        let (doc, places) = Places::of(file, text);
        let entry = |name: String, usage: Option<String>, text: Option<String>, audience, at| Entry {
            name,
            usage,
            text,
            audience,
            from: from.clone(),
            link: None,
            at: Some(places.at(at)),
            examples: Vec::new(),
        };
        for env in &config.ltxdoc_environments {
            for (at, opts, list, after) in anchors(&doc, env) {
                let own = names(list);
                let text = description(after, own.first().map(String::as_str));
                out.extend(
                    variants(opts, names(list)).into_iter().map(|n| entry(n, None, text.clone(), Audience::Code, at)),
                );
            }
        }
        // `\begin{command}{\x\marg{a}}`: the name, then its usage.
        for env in &config.usage_environments {
            for (at, _, head, after) in anchors(&doc, env) {
                let head = head.trim_start();
                let (name, args) = match group(head, '{', '}') {
                    _ if head.starts_with('/') => key(head),
                    Some((env, args)) => {
                        (env.trim().to_string(), format!("\\begin{{{}}}{}", env.trim(), render(args, true)))
                    }
                    None => {
                        let cs = head.trim_start_matches('\\');
                        let len = cs.chars().take_while(|c| c.is_alphanumeric() || "@*".contains(*c)).count();
                        (cs[..len].to_string(), format!("\\{}{}", &cs[..len], render(&cs[len..], true)))
                    }
                };
                // Without a usage and a backslash it is doc.sty's implementation `environment`, no user's manual.
                if !name.is_empty() && (args.contains('⟨') || head.starts_with(['\\', '/'])) {
                    out.push(entry(name, Some(args), description(after, None), Audience::User, at));
                }
            }
        }
        // tcolorbox's `\begin{docCommand}[opts]{name}{\marg{a}}`: name and usage in two groups, prose after.
        for (env, kind) in &config.named_environments {
            for (at, _, list, after) in anchors(&doc, env) {
                let after = after.trim_start_matches(|c: char| c.is_whitespace() || c == '%');
                let (args, prose) = group(after, '{', '}').unwrap_or(("", after));
                let args = render(args, true);
                // a key's third group is its default and initial value
                let prose = if kind == "key" { group(prose, '{', '}').map_or(prose, |(_, p)| p) } else { prose };
                for name in names(list) {
                    let usage = match kind.as_str() {
                        "environment" => format!("\\begin{{{name}}}{args}"),
                        "key" => format!("{name}{args}"),
                        _ => format!("\\{name}{args}"),
                    };
                    out.push(entry(name.clone(), Some(usage), description(prose, Some(&name)), Audience::User, at));
                }
            }
        }
        // tikzpingus' `\showkeyexplain[/pingu/]{hat}{color}{default}`: the key in its group, prose after.
        for (command, nth) in &config.key_commands {
            let open = format!("\\{command}");
            for at in unquoted(&doc, &open) {
                let rest = &doc[at + open.len()..];
                if rest.starts_with(|c: char| c.is_ascii_alphabetic()) {
                    continue;
                }
                let (path, mut rest) = group(rest, '[', ']').unwrap_or(("", rest));
                let mut name = None;
                for k in 1.. {
                    let Some((g, after)) = group(rest, '{', '}') else { break };
                    rest = after;
                    if k == *nth {
                        name = Some(render(g, true).trim().to_string());
                    }
                }
                let Some(name) = name.filter(|n| !n.is_empty()) else { continue };
                // the block up to `\endshowkeyexplain`: a key shown only by an example has its call as usage
                let block = rest.split(&format!("\\end{command}")).next().unwrap_or(rest);
                let example =
                    (block.split_once("listing}").and_then(|(_, l)| l.split_once("\\end{"))).and_then(|(l, _)| {
                        l.lines().map(str::trim).find(|l| l.contains(name.as_str())).map(str::to_string)
                    });
                let text = description(block, Some(&name));
                if !path.is_empty() {
                    let full = format!("{}/{name}", path.trim().trim_end_matches('/'));
                    out.push(entry(full, example.clone(), text.clone(), Audience::User, at));
                }
                out.push(entry(name, example, text, Audience::User, at));
            }
        }
        // KOMA-Script's `\begin{Declaration}\OptionVName{fontsize}{size}\end{Declaration}`, the prose after it
        for env in &config.declaration_environments {
            for (at, body, prose) in environments(&doc, env) {
                let text = description(prose, None);
                for (command, kind) in &config.declaration_commands {
                    let named = format!("\\{command}");
                    for (i, _) in body.match_indices(&named) {
                        let rest = &body[i + named.len()..];
                        if rest.starts_with(|c: char| c.is_ascii_alphabetic()) {
                            continue;
                        }
                        let Some((name, _)) = group(rest, '{', '}') else { continue };
                        let name = render(name, true).trim().trim_start_matches('\\').to_string();
                        if name.is_empty() {
                            continue;
                        }
                        let name = if kind == "option" { format!("option:{name}") } else { name };
                        out.push(entry(name, None, text.clone(), Audience::User, at));
                    }
                }
            }
        }
        // fancyqr's table `Option & Type & Default & Explanation`: one option or key per row, its prose last.
        // Without that head, one set in typewriter under a heading of options (hyperref's manual).
        for (env, start) in ["tabular", "longtable"]
            .iter()
            .flat_map(|e| doc.match_indices(&format!("\\begin{{{e}}}")).map(move |(i, _)| (*e, i)).collect::<Vec<_>>())
        {
            let Some(table) = doc[start..].split(&format!("\\end{{{env}}}")).next() else { continue };
            let rows: Vec<&str> = table.split("\\\\").collect();
            let cells = |row: &str| -> Vec<String> {
                // no line that only sets something up (`\rowcolor{x}`)
                let setup =
                    |l: &str| l.starts_with("\\begin{") || l.starts_with('\\') && l.ends_with('}') && !l.contains('&');
                let row = row.lines().filter(|l| !setup(l.trim())).collect::<Vec<_>>().join(" ");
                let row =
                    ["\\toprule", "\\midrule", "\\bottomrule", "\\hline"].iter().fold(row, |r, m| r.replace(m, ""));
                row.split('&')
                    .map(|c| {
                        // `\multicolumn{1}{l}{Option}`: its last group is the cell
                        let c = c.trim();
                        let inner = c.strip_prefix("\\multicolumn").and_then(|r| {
                            let (_, r) = group(r, '{', '}')?;
                            let (_, r) = group(r, '{', '}')?;
                            Some(group(r, '{', '}')?.0)
                        });
                        render(inner.unwrap_or(c), true).trim().to_string()
                    })
                    .collect()
            };
            let head = rows.iter().position(|r| cells(r).first().is_some_and(|c| config.option_tables.contains(c)));
            let listed = || {
                let typed = table.lines().next().is_some_and(|l| l.contains(">{\\ttfamily}"));
                let above = config.labels.iter().filter(|l| *l != "item").filter_map(|l| {
                    let heading = format!("\\{l}{{");
                    doc[..start].rfind(&heading).map(|i| (i, &doc[i + heading.len() - 1..]))
                });
                let title = above.max_by_key(|a| a.0).and_then(|(_, t)| group(t, '{', '}'));
                typed && title.is_some_and(|(t, _)| t.to_lowercase().contains("option"))
            };
            let Some(from) = head.map(|h| h + 1).or_else(|| listed().then_some(0)) else { continue };
            for row in &rows[from..] {
                let cells = cells(row);
                let (Some(name), Some(text)) = (cells.first(), cells.last()) else { continue };
                // one cell may name several (`dvipsnames, dvipsnames*`)
                let names: Vec<&str> = name.split(',').map(str::trim).collect();
                let plain = names.iter().all(|n| {
                    let n = n.strip_suffix('*').unwrap_or(n);
                    !n.is_empty() && n.chars().all(|c| c.is_ascii_alphanumeric() || " -".contains(c))
                });
                // a manual's own table may say more than a description's first sentence
                let text = match head {
                    Some(_) => text.clone(),
                    None => super::markup::sentence(text).filter(|s| super::markup::is_sentence(s)).unwrap_or_default(),
                };
                // a description is a sentence: a cell of one word (`String`, `PS`) is a type column
                let sentence =
                    text.split_whitespace().count() > 1 && text.trim_end().ends_with(['.', '!', '?', ':', '…']);
                if plain && cells.len() > 1 && sentence {
                    for name in names {
                        out.push(entry(format!("option:{name}"), None, Some(text.clone()), Audience::User, start));
                    }
                }
            }
        }
        // beamer's `\begin{classoption}{aspectratio=169}`: an environment that says it documents an option
        for at in unquoted(&doc, "\\begin{") {
            let Some((env, rest)) = group(&doc[at + "\\begin".len()..], '{', '}') else { continue };
            let Some((head, prose)) = group(rest, '{', '}').filter(|_| env.ends_with("option")) else { continue };
            let name = render(head.split('=').next().unwrap_or_default(), true);
            if !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
                out.push(entry(format!("option:{name}"), None, description(prose, None), Audience::User, at));
            }
        }
        // classes.dtx: `\DeclareOption{a4paper}` in a code block, documented by the comment paragraph above the block
        for declarer in &config.option_declarers {
            let open = format!("\\{declarer}{{");
            // the raw text: a .dtx's documentation view leaves out the code that declares
            for (at, _) in text.match_indices(&open) {
                let Some((name, _)) = group(&text[at + open.len() - 1..], '{', '}') else { continue };
                let Some(block) = text[..at].rfind("\\begin{macrocode}") else { continue };
                // the block's paragraph is an option's own if the block declares no other, or if it names it
                let inside = text[block..].split("\\end{macrocode}").next().unwrap_or_default();
                let declared: usize =
                    config.option_declarers.iter().map(|d| inside.matches(&format!("\\{d}{{")).count()).sum();
                // the comment lines above it up to a blank one (`%` alone in a .dtx), unmarked, no heading
                let lines: Vec<&str> = text[..text[..block].rfind('\n').unwrap_or(0)].lines().rev().collect();
                let mut paragraph: Vec<&str> = lines
                    .iter()
                    .map(|l| l.trim_start().trim_start_matches('%').trim())
                    .skip_while(|l| l.is_empty())
                    .take_while(|l| !l.is_empty())
                    .filter(|l| !config.labels.iter().any(|h| h != "item" && l.starts_with(&format!("\\{h}{{"))))
                    .collect();
                paragraph.reverse();
                // as a word of its own: `\if@twoside` names no option
                let word = |c: char| c.is_alphanumeric() || "-@\\".contains(c);
                let names = || paragraph.iter().any(|l| l.split(|c| !word(c)).any(|w| w == name));
                if declared > 1 && !names() {
                    continue;
                }
                let said = description(&paragraph.join("\n"), None);
                // its place: where the paragraph stands in the documentation view
                let place = paragraph.first().and_then(|first| doc.find(first)).unwrap_or(0);
                if said.is_some() && !name.is_empty() && !name.contains('\\') {
                    // a comment on the code: it speaks only where no manual does
                    out.push(entry(format!("option:{name}"), None, said, Audience::Code, place));
                }
            }
        }
        // enumitem's and titlesec's `\begin{desc}` with a verbatim usage line, `|\titleformat{<command>}|`, prose after.
        for env in &config.usage_blocks {
            for (at, body, prose) in environments(&doc, env) {
                for line in body.lines().filter_map(|l| l.trim().strip_prefix('|')?.strip_suffix('|')) {
                    let Some(name) = verbatim_name(line) else { continue };
                    let usage = line.replace('<', "⟨").replace('>', "⟩");
                    out.push(entry(name.clone(), Some(usage), description(prose, Some(&name)), Audience::User, at));
                }
            }
        }
        // oberdiek's `\begin{declcs}{x} \M{a}\end{declcs}`: the name without its backslash, its arguments, prose
        for env in &config.declare_environments {
            let end = format!("\\end{{{env}}}");
            for (at, _, list, after) in anchors(&doc, env) {
                let Some((args, prose)) = after.split_once(&end) else { continue };
                let args = ["} {", "} [", "] {", "] ["]
                    .iter()
                    .fold(render(args, true), |a, gap| a.replace(gap, &gap.replace(' ', "")));
                for name in names(list) {
                    let usage = format!("\\{name}{}{args}", if args.starts_with(['{', '[']) { "" } else { " " });
                    let text = description(prose, Some(&name));
                    out.push(entry(name, Some(usage.trim_end().to_string()), text, Audience::User, at));
                }
            }
        }
        for anchor in config.describe.iter().map(|c| format!("\\{c}")) {
            for at in unquoted(&doc, &anchor) {
                let Some((list, after)) = argument(&doc[at + anchor.len()..]) else { continue };
                // an anchor in an environment's option (`\begin{definition}[\DescribeMacro\x]`)
                let after = after.strip_prefix(']').unwrap_or(after);
                let own = doc[..at].rfind('\n').map_or(0, |i| i + 1);
                let around = std::iter::once(&doc[own..at]).chain(after.split('\n').take(config.usage_lines));
                let around: Vec<String> = around.map(|l| render(l, true)).collect();
                // A bare name (`\cmditem{x}{arg}`) is followed by its arguments.
                let bare = !list.trim_start().starts_with('\\');
                let (line, rest) = after.split_once('\n').unwrap_or((after, ""));
                // its variants' anchors stacked below (`\cmditem*{x*}`) are no description
                let rest = match bare {
                    true => rest
                        .trim_start_matches('\n')
                        .split_inclusive('\n')
                        .skip_while(|l| l.starts_with(&anchor))
                        .collect(),
                    false => after.to_string(),
                };
                // `\DescribeMacro\x\marg{a}`: the name of the anchor begins the usage
                let begun = || render(&with_stars(line, &doc), true);
                for name in names(list) {
                    let own = match bare {
                        true => Some(format!("\\{name}{}", placeholders(line))),
                        false if line.starts_with(char::is_whitespace) => None,
                        false => usage(&format!("\\{name}{}", begun()), &name),
                    };
                    let usage = own.filter(|u| u.contains('⟨')).or_else(|| around.iter().find_map(|l| usage(l, &name)));
                    // `\DescribeOption{x}` says what it describes
                    if anchor.ends_with("Option") {
                        let text = description(&rest, Some(&name));
                        out.push(entry(format!("option:{name}"), None, text, Audience::User, at));
                        continue;
                    }
                    let text = description(&rest, Some(&name));
                    // a name its own prose calls an option (cleveref's `\DescribeMacro{capitalise}`)
                    let said = render(rest.trim_start().split("\n\n").next().unwrap_or_default(), false);
                    if bare
                        && text.is_some()
                        && format!(" {}", said.replace('`', "")).contains(&format!(" {name} option"))
                    {
                        out.push(entry(format!("option:{name}"), None, text.clone(), Audience::User, at));
                    }
                    out.push(entry(name, usage, text, Audience::User, at));
                }
            }
        }
    }
}

/// The name a verbatim usage line documents: the command after its backslash
/// (`\titleformat{<x>}`), or the key before its `=` (`label=<commands>`).
fn verbatim_name(line: &str) -> Option<String> {
    let word = |c: &char| c.is_alphanumeric() || "@*-".contains(*c);
    let (head, key) = match line.strip_prefix('\\') {
        Some(cs) => (cs, false),
        None => (line.split('=').next().unwrap_or(line), true),
    };
    let name: String = head.chars().take_while(word).collect();
    let name = name.trim().trim_end_matches('*').to_string();
    (!name.is_empty() && (!key || name.len() == head.trim().trim_end_matches('*').len())).then_some(name)
}

/// pgf's `\begin{key}{/tikz/xshift=\meta{dimension} (default 0pt)}`: the
/// key's path, then its usage without the trailing `(default …)` note.
fn key(head: &str) -> (String, String) {
    // the name ends at its value or at its note: `/tikz/help lines (initially {line width=…})`
    let end = [head.find('='), head.find(" (")].into_iter().flatten().min().unwrap_or(head.len());
    let key = head[..end].trim().to_string();
    let value = head[end..].strip_prefix('=').unwrap_or("");
    let value = match value.rfind(" (") {
        Some(at) if value.trim_end().ends_with(')') => &value[..at],
        _ => value,
    };
    let usage = if value.trim().is_empty() { key.clone() } else { format!("{key}={}", render(value.trim(), true)) };
    (key, usage)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn describe_macro_and_macro_blocks() {
        // A manual's headings are what its class defines to start a section.
        let root = std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
            .join("target/scratch/ltxdoc-headings");
        let classes = root.join("tex/latex/base");
        std::fs::create_dir_all(&classes).unwrap();
        std::fs::write(classes.join("doclike.cls"), "\\LoadClass{bookish}").unwrap();
        std::fs::write(classes.join("bookish.cls"), "\\newcommand\\chapter{\\secdef\\@chapter\\@schapter}\n\\newcommand\\section{\\@startsection{section}{1}{0pt}{1ex}{1ex}{}}").unwrap();
        let dtx = "% \\documentclass{doclike}\n% \\chapter{Use}\n% \\section{Tests}\n% \\DescribeMacro{\\ifthenelse}\n% |\\ifthenelse{|^^A\n%   \\meta{test}|}{|\\meta{then}|}|\n%\n% Evaluates \\meta{test} as a boolean. Then more.\n%\n% \\begin{macro}{\\@latex@error}\n% \\begin{macro}{\\@latex@info}\n% \\changes{v1}{1994}{Added}\n%    Errors and other info, for use in the \\LaTeX{} core.\n%    \\begin{macrocode}\n\\gdef\\@latex@error#1#2{}\n";
        let mut out = Vec::new();
        Ltxdoc.mine(&DocsConfig::default(), &root.join("source/latex/x/x.dtx"), dtx, &mut out);
        let get = |n: &str| out.iter().find(|e| e.name == n).cloned().expect(n);
        let ite = get("ifthenelse");
        assert_eq!(ite.usage.as_deref(), Some("\\ifthenelse{⟨test⟩}{⟨then⟩}"));
        assert_eq!(ite.text.as_deref(), Some("Evaluates ⟨test⟩ as a boolean."));
        let core = Some("Errors and other info, for use in the LaTeX core.");
        assert_eq!(get("@latex@error").text.as_deref(), core);
        assert_eq!(get("@latex@info").text.as_deref(), core);
        // Each entry knows its line, past a joined `^^A` line, and the section it stands in.
        let line = |s: &str| dtx.lines().position(|l| l.contains(s)).unwrap() + 1;
        let at = |n: &str| get(n).at.map(|p| (p.line, p.section));
        assert_eq!(at("ifthenelse"), Some((line("DescribeMacro"), Some("Tests".into()))));
        assert_eq!(at("@latex@info"), Some((line("{\\@latex@info}"), Some("Tests".into()))));
    }

    /// A `\changes` text spanning lines is metadata to its end: its tail
    /// (`in the THEN case}`) never stands in for a description.
    #[test]
    fn metadata_arguments_are_no_description() {
        let dtx = "% \\begin{macro}{\\@writefile}\n% \\changes{v1}{1995}{Added missing percent and use \\cs{relax}\n%  in the THEN case}\n% \\changes{v2}{2018}{Mask the endline\n%    char (github/73)}\n%    \\begin{macrocode}\n\\long\\def\\@writefile#1#2{}\n%    \\end{macrocode}\n%    If we write to the file we first prepare it.\n";
        let mut out = Vec::new();
        Ltxdoc.mine(&DocsConfig::default(), Path::new("ltmiscen.dtx"), dtx, &mut out);
        let entry = out.iter().find(|e| e.name == "@writefile").expect("anchored");
        assert_eq!(entry.text, None);
        let after = "% \\begin{macro}{\\x}\n% \\changes{v1}{1995}{Split\n%  over lines}\n% Sets the {value}.\n";
        let mut out = Vec::new();
        Ltxdoc.mine(&DocsConfig::default(), Path::new("x.dtx"), after, &mut out);
        assert_eq!(out[0].text.as_deref(), Some("Sets the value."));
    }

    /// oberdiek's manuals declare a command by its bare name, its arguments
    /// inside the environment, and describe it in the prose after.
    #[test]
    fn declared_commands_take_their_usage_and_prose() {
        let dtx = "% \\begin{declcs}{intcalcMin} \\M{x} \\M{y}\n% \\end{declcs}\n% Macro \\cs{intcalcMin} returns the smaller of both. More.\n";
        let mut out = Vec::new();
        Ltxdoc.mine(&DocsConfig::default(), Path::new("intcalc.dtx"), dtx, &mut out);
        let min = out.iter().find(|e| e.name == "intcalcMin").expect("declared");
        assert_eq!(min.usage.as_deref(), Some("\\intcalcMin{⟨x⟩}{⟨y⟩}"));
        assert_eq!(min.text.as_deref(), Some("Macro `\\intcalcMin` returns the smaller of both."));
    }

    /// blindtext's manual starts the prose on the usage line and ends a paragraph with `\par`. Both lost the
    /// description, so the card of `\Blinddocument` only linked the package. A plain usage line is still skipped.
    #[test]
    fn prose_on_the_usage_line_and_before_par() {
        let dtx = "% \\DescribeMacro{\\Blinddocument}\n% \\cmd{\\Blinddocument} create a\n% document with longer\n% lists.\\par\n%\n% \\DescribeMacro{\\blindtext}\n% \\cmd{\\blindtext}\\oarg{x} create a text. The optional parameter define a\n% repetition.\n%\n% \\DescribeMacro{\\plain}\n% \\cmd{\\plain}\\oarg{x}\n% Prints it.\n";
        let mut out = Vec::new();
        Ltxdoc.mine(&DocsConfig::default(), Path::new("blindtext.dtx"), dtx, &mut out);
        let text = |n: &str| out.iter().find(|e| e.name == n).expect(n).text.clone().unwrap_or_default();
        assert_eq!(text("Blinddocument"), "`\\Blinddocument` create a document with longer lists.");
        assert!(text("blindtext").ends_with("create a text."), "{}", text("blindtext"));
        assert_eq!(text("plain"), "Prints it.");
    }

    /// A pgf key's name ends at its value or at its note, whichever comes first.
    #[test]
    fn pgf_keys_lose_their_notes() {
        assert_eq!(key("/tikz/xshift=\\meta{dimension}"), ("/tikz/xshift".into(), "/tikz/xshift=⟨dimension⟩".into()));
        assert_eq!(key("/tikz/cs/y=\\meta{dimension} (initially 0pt)").1, "/tikz/cs/y=⟨dimension⟩");
        assert_eq!(
            key("/tikz/help lines (initially {line width=0.2pt})"),
            ("/tikz/help lines".into(), "/tikz/help lines".into())
        );
    }

    /// An unbraced anchor takes one command (`\DescribeMacro\see`, makeidx);
    /// stacked unbraced anchors share the prose below; an anchor in an
    /// environment's option (datetime2) is described after that environment.
    #[test]
    fn unbraced_anchors_find_their_prose() {
        let dtx = "% \\DescribeMacro\\see\n%    The command |\\see| cross references.\n%\n% \\DescribeMacro\\emph\n% \\DescribeMacro\\emforce\n%\n% This declaration sets emphasis.\n%\n%\\begin{definition}[\\DescribeMacro\\DTMcentury]\n%\\cs{DTMcentury}\\marg{year}\n%\\end{definition}\n%This converts \\meta{year} to the century.\n";
        let mut out = Vec::new();
        Ltxdoc.mine(&DocsConfig::default(), Path::new("x.dtx"), dtx, &mut out);
        let text = |n: &str| out.iter().find(|e| e.name == n).and_then(|e| e.text.clone());
        assert_eq!(text("see").as_deref(), Some("The command `\\see` cross references."));
        assert_eq!(text("emph").as_deref(), Some("This declaration sets emphasis."));
        assert_eq!(text("DTMcentury").as_deref(), Some("This converts ⟨year⟩ to the century."));
    }

    /// tcolorbox's documentation library names a command, environment or key
    /// in one group and its arguments in the next, a `%` may end the line
    /// between: all three are documented with the prose after them.
    #[test]
    fn named_environments_take_name_usage_and_prose() {
        let tex = "\\begin{docCommand}[doc new=2014-05-05]{tcbsettowidthofnode}{\\marg{register}\\marg{node}}\nSets a register to the width.\n\\end{docCommand}\n\\begin{docEnvironment}%\n  {tcbexternal}{\\oarg{options}}\nExternalizes a box.\n\\end{docEnvironment}\n\\begin{docKey}[foo]{footitle}{=\\meta{text}}{no default}\nSets the title.\n\\end{docKey}\n";
        let mut out = Vec::new();
        Ltxdoc.mine(&DocsConfig::default(), Path::new("x.doc.tex"), tex, &mut out);
        let get = |n: &str| out.iter().find(|e| e.name == n).cloned().expect(n);
        let w = get("tcbsettowidthofnode");
        assert_eq!(w.usage.as_deref(), Some("\\tcbsettowidthofnode{⟨register⟩}{⟨node⟩}"));
        assert_eq!(w.text.as_deref(), Some("Sets a register to the width."));
        assert_eq!(get("tcbexternal").usage.as_deref(), Some("\\begin{tcbexternal}[⟨options⟩]"));
        assert_eq!(get("tcbexternal").text.as_deref(), Some("Externalizes a box."));
        assert_eq!(get("footitle").usage.as_deref(), Some("footitle=⟨text⟩"));
        assert_eq!(get("footitle").text.as_deref(), Some("Sets the title."));
    }

    /// A manual's own key command names the key in one of its groups, its path in an optional
    /// argument: each key is documented by the prose after the groups. Pins tikzpingus' keys, whose
    /// hover showed only a stray source comment (`#endregion`) and no manual (2026-12-17).
    #[test]
    fn key_commands_document_their_key() {
        let tex = "\\subsubsection{The hat}\n\\showkeyexplain{hat}{color}{brown!50!white}\nPuts a hat on the pingu.\n\\endshowkeyexplain\n\\subkeyexplain{hat}{hat ribbon}{color}{x}\nColors the ribbon.\n\\endsubkeyexplain\n\\keyexplain[/pingu/]{eyes wink}{}{}\nCloses one eye.\n";
        let mut out = Vec::new();
        Ltxdoc.mine(&DocsConfig::default(), Path::new("x-doc.tex"), tex, &mut out);
        let get = |n: &str| out.iter().find(|e| e.name == n).cloned().expect(n);
        assert_eq!(get("hat").text.as_deref(), Some("Puts a hat on the pingu."));
        assert_eq!(get("hat ribbon").text.as_deref(), Some("Colors the ribbon."));
        assert_eq!(get("/pingu/eyes wink").text.as_deref(), Some("Closes one eye."));
        // a key the manual shows by an example only: the example's call is its usage
        let tex = "\\showkeyexplain{hat}{color}{x}\n\\begin{tcblisting}{@}\n\\begin{tikzpicture}\n\t\\pingu[hat=green]\n\\end{tikzpicture}\n\\end{tcblisting}\n\\endshowkeyexplain\n";
        let mut out = Vec::new();
        Ltxdoc.mine(&DocsConfig::default(), Path::new("x-doc.tex"), tex, &mut out);
        let hat = out.iter().find(|e| e.name == "hat").expect("hat");
        assert_eq!(hat.usage.as_deref(), Some("\\pingu[hat=green]"), "{out:?}");
    }

    /// Options are documented three ways: KOMA-Script declares them in a `Declaration`, fancyqr in a
    /// table row, classes.dtx in the comment above the `\DeclareOption` code. Pins option hovers that
    /// showed no documentation for these (2026-12-17).
    /// hyperref-doc.tex lists its options in tables without a head, under a heading of options.
    #[test]
    fn a_typewriter_table_under_options_lists_them() {
        let mine = |tex: &str| {
            let mut out = Vec::new();
            Ltxdoc.mine(&DocsConfig::default(), Path::new("a.tex"), tex, &mut out);
            out.into_iter().map(|e| (e.name, e.text.unwrap_or_default())).collect::<Vec<_>>()
        };
        let table =
            "\\begin{longtable}{@{}>{\\ttfamily}ll}\ncolorlinks & Colors the links. More.\\\\\n\\end{longtable}\n";
        assert_eq!(mine(table), []);
        let under = format!("\\subsection{{Extension options}}\n{table}");
        assert_eq!(mine(&under), [("option:colorlinks".into(), "Colors the links.".into())]);
        let said = "\\DescribeMacro{capitalise}\nPass the \\option{capitalise} option to capitalise.\n";
        assert!(mine(said).iter().any(|(n, _)| n == "option:capitalise"));
    }

    /// beamer's guide, microtype's `\DescribeOption` and xcolor's table of options.
    #[test]
    fn environments_anchors_and_cells_that_name_options_are_read() {
        let said = |tex: &str| {
            let mut out = Vec::new();
            Ltxdoc.mine(&DocsConfig::default(), Path::new("a.tex"), tex, &mut out);
            out.into_iter().filter(|e| e.text.is_some()).map(|e| e.name).collect::<Vec<_>>()
        };
        let beamer = "\\begin{classoption}{aspectratio=169}\nSets the ratio.\n\\end{classoption}\n";
        assert_eq!(said(beamer), ["option:aspectratio"]);
        assert_eq!(said("\\DescribeOption{expansion}\nThese are the main options.\n"), ["option:expansion"]);
        let table = "\\begin{tabular}{ll}\n\\rowcolor{head}\n\\em Option & Description\\\\\n\\Option{a}, \\Option{a*}& Loads colors.\\\\\n\\end{tabular}\n";
        assert_eq!(said(table), ["option:a", "option:a*"]);
    }

    /// natbib declares many options in one block under a paragraph about `openbib` alone.
    #[test]
    fn a_blocks_paragraph_documents_the_options_it_names() {
        let said = |dtx: &str| {
            let mut out = Vec::new();
            Ltxdoc.mine(&DocsConfig::default(), Path::new("a.dtx"), dtx, &mut out);
            out.into_iter().map(|e| e.name).collect::<Vec<_>>()
        };
        let block = |declared: &str| {
            format!(
                "% \\subsection{{The openbib option}}\n% The openbib option is defined here.\n\\begin{{macrocode}}\n{declared}\\end{{macrocode}}\n"
            )
        };
        assert_eq!(said(&block("\\DeclareOption{sort}{}\n\\DeclareOption{openbib}{}\n")), ["option:openbib"]);
        assert_eq!(said(&block("\\DeclareOption{sort}{}\n")), ["option:sort"]);
    }

    #[test]
    fn options_are_documented_by_declarations_tables_and_code() {
        let tex = "\\begin{Declaration}\n  \\OptionVName{fontsize}{size}\n\\end{Declaration}\nSets the main font size.\n\n\\begin{tabular}{llcp{5cm}}\n\\toprule\n\\multicolumn{1}{l}{Option} & Type & Default & Explanation \\\\\n\\midrule\ngradient angle & angle & 135 & Change the gradient angle. \\\\\n\\bottomrule\n\\end{tabular}\n\nSets the paper size to A4.\n\\begin{macrocode}\n\\DeclareOption{a4paper}{}\n\\end{macrocode}\n";
        let mut out = Vec::new();
        Ltxdoc.mine(&DocsConfig::default(), Path::new("x-en.tex"), tex, &mut out);
        let text = |n: &str| out.iter().find(|e| e.name == n).and_then(|e| e.text.clone());
        assert_eq!(text("option:fontsize").as_deref(), Some("Sets the main font size."));
        assert_eq!(text("option:gradient angle").as_deref(), Some("Change the gradient angle."));
        assert_eq!(text("option:a4paper").as_deref(), Some("Sets the paper size to A4."));
        // a .dtx: the comment paragraph, `%` alone ending it
        let dtx = "% Other text.\n%\n%    Sets the paper size to A5.\n%    \\begin{macrocode}\n  \\DeclareOption{a5paper}{}\n";
        let mut out = Vec::new();
        Ltxdoc.mine(&DocsConfig::default(), Path::new("classes.dtx"), dtx, &mut out);
        let a5 = out.iter().find(|e| e.name == "option:a5paper").and_then(|e| e.text.clone());
        assert_eq!(a5.as_deref(), Some("Sets the paper size to A5."), "{out:?}");
    }

    /// graphics writes the anchor without braces before the usage, with a command of its own for the star.
    #[test]
    fn an_anchor_without_braces_begins_the_usage() {
        let dtx = "% \\def\\star{{\\ttfamily*}}\n% \\DescribeMacro\n%     \\show\\star\\oarg{x,y}\\marg{file}\\\\\n% Show a file.\n%\n% \\DescribeMacro\\plain see \\marg{x}.\n";
        let mut out = Vec::new();
        Ltxdoc.mine(&DocsConfig::default(), Path::new("x.dtx"), dtx, &mut out);
        let get = |n: &str| out.iter().find(|e| e.name == n).expect(n);
        assert_eq!(get("show").usage.as_deref(), Some("\\show*[⟨x,y⟩]{⟨file⟩}"));
        assert_eq!(get("show").text.as_deref(), Some("Show a file."));
        assert_eq!(get("plain").usage, None);
    }

    /// enumitem and titlesec show a usage in a verbatim line of a `desc`
    /// environment: a command or a key, the prose after the environment.
    #[test]
    fn verbatim_usage_blocks_document_commands_and_keys() {
        let tex = "\\begin{desc}\n|\\titleformat{<command>}[<shape>]{<format>}|\n\\end{desc}\n\nRedefines a sectioning command.\n\n\\begin{desc}\n|label=<commands>|\n\\end{desc}\n\nSets the label.\n\n\\begin{desc}\n|Some prose, see.|\n\\end{desc}\n";
        let mut out = Vec::new();
        Ltxdoc.mine(&DocsConfig::default(), Path::new("x.tex"), tex, &mut out);
        let get = |n: &str| out.iter().find(|e| e.name == n).cloned().expect(n);
        assert_eq!(get("titleformat").usage.as_deref(), Some("\\titleformat{⟨command⟩}[⟨shape⟩]{⟨format⟩}"));
        assert_eq!(get("titleformat").text.as_deref(), Some("Redefines a sectioning command."));
        assert_eq!(get("label").usage.as_deref(), Some("label=⟨commands⟩"));
        assert_eq!(get("label").text.as_deref(), Some("Sets the label."));
        // prose in a verbatim line names nothing
        assert_eq!(out.len(), 2, "{out:?}");
    }
}
