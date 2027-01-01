//! The doc classes' markup as Markdown: `\cs{x}`, `\meta{x}`, `\marg{x}`,
//! `|verbatim|` (doc.dtx, l3doc.dtx).

use crate::util::ends::class_file;
use std::path::Path;

/// The documentation lines of `text`: a `.dtx`'s `%` lines without the `%`, code lines empty,
/// a `.tex`'s without comments. A `^^A` comment joins the next line, as its line end is commented out.
pub fn lines(file: &Path, text: &str) -> Vec<String> {
    numbered(file, text).into_iter().map(|(l, _)| l).collect()
}

/// [`lines`], each with the 1-based line of `text` it starts on.
pub fn numbered(file: &Path, text: &str) -> Vec<(String, usize)> {
    let dtx = file.extension().is_some_and(|e| e == "dtx");
    let mut out: Vec<(String, usize)> = Vec::new();
    let mut join = false;
    let (marks, mut example) = (short_verbs(text), false);
    for (n, raw) in text.lines().enumerate() {
        // a commented-out line ends no paragraph, as to TeX; a bare `%` is a manual's spacer
        let shown = if dtx { raw.strip_prefix('%').filter(|l| !l.starts_with('%')) } else { Some(raw) };
        if shown.and_then(|l| l.trim_start().strip_prefix('%')).is_some_and(|c| !c.trim().is_empty()) {
            continue;
        }
        let line = match dtx {
            // a `%` in the documentation ends its line, as in any TeX source
            true => {
                crate::engine::tex::uncommented(raw.strip_prefix('%').filter(|l| !l.starts_with('%')).unwrap_or(""))
            }
            false => crate::engine::tex::uncommented(raw),
        };
        let (line, comment) = match line.find("^^A") {
            Some(i) => (&line[..i], true),
            None => (line, false),
        };
        example = (example || line.contains("\\begin{verbatim}")) && !line.contains("\\end{verbatim}");
        let line = if example || marks.is_empty() { line.into() } else { with_bars(line, &marks) };
        match out.last_mut().filter(|_| join) {
            Some((last, _)) => last.push_str(line.trim()),
            None => out.push((line.trim().to_string(), n + 1)),
        }
        join = comment;
    }
    out
}

/// The characters besides `|` that the manual makes marks of verbatim text for good (`\MakeShortVerb{\=}`).
fn short_verbs(text: &str) -> Vec<char> {
    let named = |command: &str| -> Vec<char> {
        let after = text.split(command).skip(1).map(|s| s.trim_start_matches(['*', '{', ' ']));
        after.filter_map(|s| s.strip_prefix('\\')?.chars().next()).collect()
    };
    let gone = named("\\DeleteShortVerb");
    named("\\MakeShortVerb").into_iter().filter(|c| *c != '|' && !gone.contains(c)).collect()
}

/// `line` with its verbatim text between `|`, or in a `\verb` where it has a `|` itself.
fn with_bars(line: &str, marks: &[char]) -> String {
    let (mut out, mut rest) = (String::new(), line);
    while let Some(c) = rest.chars().next() {
        let after = &rest[c.len_utf8()..];
        let verbatim = if c == '|' || marks.contains(&c) { after.split_once(c) } else { None };
        // the character after a `\` is part of a command
        let len = c.len_utf8() + if c == '\\' { after.chars().next().map_or(0, char::len_utf8) } else { 0 };
        match verbatim {
            Some((code, _)) if c != '|' && code.contains('|') => out.push_str(&format!("\\verb{c}{code}{c}")),
            Some((code, _)) => out.push_str(&format!("|{code}|")),
            None => out.push_str(&rest[..len]),
        }
        rest = verbatim.map_or(&rest[len..], |(_, after)| after);
    }
    out
}

/// The group `open`…`close` that `s` starts with after spaces: its content
/// and what follows it.
pub fn group(s: &str, open: char, close: char) -> Option<(&str, &str)> {
    let s = s.trim_start();
    let body = s.strip_prefix(open)?;
    let mut depth = 0usize;
    for (i, c) in body.char_indices() {
        if c == open {
            depth += 1;
        } else if c == close {
            if depth == 0 {
                return Some((&body[..i], &body[i + c.len_utf8()..]));
            }
            depth -= 1;
        }
    }
    None
}

/// A macro's argument as TeX reads it: a braced group, or one control
/// sequence unbraced (`\DescribeMacro\see`); then the text after it.
pub fn argument(s: &str) -> Option<(&str, &str)> {
    let t = s.trim_start();
    let Some(cs) = t.strip_prefix('\\') else { return group(s, '{', '}') };
    let len = cs.chars().take_while(|c| c.is_alphabetic() || *c == '@').map(char::len_utf8).sum::<usize>();
    let len = if len == 0 { cs.chars().next()?.len_utf8() } else { len };
    Some(t.split_at(len + 1))
}

/// The names of `\a, \b`, without backslashes.
pub fn names(list: &str) -> Vec<String> {
    list.split(',').map(|n| n.trim().trim_start_matches('\\').to_string()).filter(|n| !n.is_empty()).collect()
}

/// Commands dropped with their arguments.
fn dropped(name: &str) -> bool {
    const DROP: [&str; 11] =
        ["begin", "end", "label", "index", "changes", "footnote", "cite", "hspace", "vspace", "url", "item"];
    DROP.contains(&name) || name.starts_with("Describe") || name.starts_with("Special")
}

/// Adds a piece of code to `out`, to the piece before it where nothing stands between them.
fn push_code(out: &mut String, code: bool, piece: &str) {
    if code || piece.is_empty() {
        out.push_str(piece);
    } else if out.ends_with('`') {
        out.truncate(out.len() - 1);
        out.push_str(&format!("{piece}`"));
    } else {
        out.push_str(&format!("`{piece}`"));
    }
}

/// `s` as text: Markdown when `code` is false, the plain characters of a
/// usage line when it is true.
pub fn render(s: &str, code: bool) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(c) = rest.chars().next() {
        rest = &rest[c.len_utf8()..];
        match c {
            '|' if rest.contains('|') => {
                let (verb, after) = rest.split_once('|').unwrap_or_default();
                push_code(&mut out, code, verb);
                rest = after;
            }
            '`' | '\'' if rest.starts_with(c) => {
                out.push(if c == '`' { '“' } else { '”' });
                rest = &rest[1..];
            }
            // a "`" in the text is always one of code
            '`' if !code => out.push('‘'),
            // it closes a quotation, or is an apostrophe
            '\'' if out.rfind('‘') > out.rfind('’') && !rest.starts_with(char::is_alphanumeric) => out.push('’'),
            '\\' => rest = command(rest, code, &mut out),
            '~' => out.push(' '),
            '{' | '}' | '$' => {}
            _ => out.push(c),
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Renders the command `rest` starts with, after its backslash, into `out`;
/// what follows it.
fn command<'a>(rest: &'a str, code: bool, out: &mut String) -> &'a str {
    let len = rest.chars().take_while(char::is_ascii_alphabetic).count();
    if len == 0 {
        let Some(c) = rest.chars().next() else { return rest };
        out.push_str(match c {
            '{' | '}' | '%' | '_' | '&' | '#' | '$' => &rest[..1],
            '\\' | ' ' | ',' => " ",
            _ => "",
        });
        return &rest[c.len_utf8()..];
    }
    let (name, rest) = rest.split_at(len);
    let arg = |rest: &'a str| group(rest, '{', '}').unwrap_or(("", rest));
    let meta = |s: &str| format!("⟨{}⟩", render(s, true));
    match name {
        "cs" | "tn" | "cmd" => {
            let (a, rest) = arg(rest);
            push_code(out, code, &format!("\\{}", a.trim().trim_start_matches('\\')));
            rest
        }
        "meta" | "prm" => {
            let (a, rest) = arg(rest);
            out.push_str(&meta(a));
            rest
        }
        // oberdiek's `declcs`: `\M{x}`, `\O{x}`
        "marg" | "Arg" | "oarg" | "parg" | "sarg" | "M" | "O" => {
            let (a, rest) = arg(rest);
            let (open, close) = match name {
                "oarg" | "O" => ('[', ']'),
                "parg" => ('(', ')'),
                // beamer's guide: an overlay specification
                "sarg" => ('<', '>'),
                _ => ('{', '}'),
            };
            // source2e's `\marg{\cs{FOO}}`: a command to type, no name for the argument
            let shown = super::labels::command(a).map_or_else(|| meta(a), |cs| format!("\\{cs}"));
            out.push_str(&format!("{open}{shown}{close}"));
            rest
        }
        "texttt" | "pkg" | "env" | "cls" | "opt" | "file" | "key" | "ref" | "pageref" => {
            let (a, rest) = arg(rest);
            push_code(out, code, &render(a, true));
            rest
        }
        "emph" | "textit" | "textbf" if !code => {
            let (a, rest) = arg(rest);
            out.push_str(&format!("*{}*", render(a, false)));
            rest
        }
        "verb" => {
            let Some(d) = rest.chars().next() else { return rest };
            let (verb, after) = rest[d.len_utf8()..].split_once(d).unwrap_or((rest, ""));
            push_code(out, code, verb);
            after
        }
        _ if dropped(name) => arguments(rest).1,
        // a margin note's text is none of the sentence's; a mere mention of the command stays
        "marginpar" if rest.starts_with(['{', '[']) => arguments(rest).1,
        "LaTeXe" => {
            out.push_str("LaTeX2e");
            rest
        }
        "eTeX" => {
            out.push_str("e-TeX");
            rest
        }
        _ if name.ends_with("TeX") => {
            out.push_str(name);
            rest
        }
        "ldots" | "dots" => {
            out.push('…');
            rest
        }
        // A command the class defines (`\tikzname`, `\xcolor`) is shown, not lost from the sentence.
        // One with an argument (`\Meta{x}`) stands for it.
        _ if !code && !rest.starts_with('{') => {
            push_code(out, code, &format!("\\{name}"));
            rest
        }
        _ => rest,
    }
}

/// The bracket that closes `open`.
fn closing(open: char) -> char {
    match open {
        '{' => '}',
        '[' => ']',
        '(' => ')',
        '<' => '>',
        _ => '⟩',
    }
}

/// The `{…}` and `[…]` arguments `s` starts with, and what follows them.
fn arguments(mut s: &str) -> (Vec<&str>, &str) {
    let mut args = Vec::new();
    while let Some((arg, rest)) = group(s, '{', '}').or_else(|| group(s, '[', ']')) {
        args.push(arg);
        s = rest;
    }
    (args, s)
}

/// The usage of `\name` in `line`, rendered as code: the name and the
/// arguments right after it, when it has one.
pub fn usage(line: &str, name: &str) -> Option<String> {
    let cs = format!("\\{name}");
    let mut from = 0;
    while let Some(i) = line[from..].find(&cs).map(|i| i + from) {
        let mut rest = &line[i + cs.len()..];
        from = i + cs.len();
        if rest.starts_with(|c: char| c.is_alphanumeric() || "@_:".contains(c)) {
            continue;
        }
        let mut out = cs.clone();
        loop {
            let spaced = rest.trim_start();
            let gap = if spaced.len() < rest.len() { " " } else { "" };
            let open = match spaced.chars().next() {
                Some(open @ ('{' | '[' | '⟨' | '(' | '<')) => open,
                Some('*') => {
                    out.push_str(gap);
                    out.push('*');
                    rest = &spaced[1..];
                    continue;
                }
                _ => break,
            };
            let close = closing(open);
            let Some((body, after)) = group(spaced, open, close) else { break };
            out.push_str(&format!("{gap}{open}{body}{close}"));
            rest = after;
        }
        if out.len() > cs.len() && out.contains('⟨') {
            return Some(out);
        }
    }
    None
}

/// `code` with the commands that the manual `doc` makes for a star (`\def\star{\ttfamily*}`) as one.
pub fn with_stars(code: &str, doc: &str) -> String {
    let (mut out, mut rest) = (String::new(), code);
    while let Some(at) = rest.find('\\') {
        let Some((cs, after)) = argument(&rest[at..]) else { break };
        let star = |i: usize| {
            let body = &doc[i + cs.len()..];
            let made = body.starts_with(['{', '}']).then(|| group(body.trim_start_matches('}'), '{', '}')).flatten();
            made.is_some_and(|(body, _)| render(body, true) == "*")
        };
        out.push_str(&rest[..at]);
        out.push_str(if doc.match_indices(cs).any(|(i, _)| star(i)) { "*" } else { cs });
        rest = after;
    }
    out + rest
}

/// The first sentence of `text`, at most about three lines long.
pub fn sentence(text: &str) -> Option<String> {
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let end = chars
        .windows(3)
        .find(|w| {
            // or a parenthesis that is a sentence of its own: `. (Remember …`
            let next = w[2].1.is_uppercase()
                || "`‘".contains(w[2].1)
                || w[2].1 == '(' && text[w[2].0 + 1..].starts_with(char::is_uppercase);
            ".!?".contains(w[0].1) && w[1].1 == ' ' && next
        })
        .map_or(text.len(), |w| w[1].0);
    let s = shortened(text[..end].trim().to_string());
    (!s.is_empty()).then_some(s)
}

/// `s`, cut after a word if it is longer than about three lines.
fn shortened(mut s: String) -> String {
    const MAX: usize = 300;
    if s.len() > MAX {
        let cut = s.char_indices().take_while(|(i, _)| *i < MAX).filter(|(_, c)| *c == ' ').last();
        s.truncate(cut.map_or(s.len(), |(i, _)| i));
        s.push('…');
    }
    s
}

/// The description that follows an anchor (`\begin{macro}{\x}`,
/// `\DescribeMacro{\x}`): its first sentence, past stacked anchors and,
/// for `usage_of`, the usage lines of that name.
pub fn description(after: &str, usage_of: Option<&str>) -> Option<String> {
    let (said, rest) = opening(after, usage_of)?;
    // a colon announces what follows, and says too little alone
    match said.ends_with(':').then(|| announced(rest)).flatten() {
        Some(more) => Some(shortened(format!("{said} {more}"))),
        None => Some(said),
    }
}

/// [`description`]'s own sentence, and what follows its paragraph.
fn opening<'a>(after: &'a str, usage_of: Option<&str>) -> Option<(String, &'a str)> {
    // `\end{definition}` closes the environment an anchor stood in (datetime2's `\begin{definition}[\DescribeMacro\x]`)
    const META: [&str; 7] = ["\\changes", "\\begin{macro}", "\\Special", "\\Describe", "\\label", "\\index", "\\end{"];
    const LEAD: usize = 6;
    let meta = |line: &str| META.iter().any(|m| line.starts_with(m));
    // Past the lead: metadata with all its arguments, however many lines
    // they span (`\changes{v1}{date}{text\n text}`), and usage lines.
    let mut rest = after;
    // The names anchored below this one (`\begin{macro}{\patch@level}`): a paragraph naming one is theirs.
    let mut stacked: Vec<String> = Vec::new();
    loop {
        let start = rest.trim_start_matches([' ', '\n']);
        if after[..after.len() - start.len()].matches('\n').count() > LEAD {
            return None;
        }
        let line = start.split('\n').next().unwrap_or_default();
        if meta(line) {
            let len = start[1..].chars().take_while(char::is_ascii_alphabetic).count() + 1;
            let (args, mut tail) = arguments(&start[len..]);
            // `\DescribeMacro\emforce`: its argument unbraced
            if args.is_empty()
                && let Some((_, t)) = argument(tail).filter(|_| tail.starts_with('\\'))
            {
                tail = t;
            }
            if line.starts_with("\\begin{macro}") {
                stacked.extend(args.get(1).map(|a| names(a)).unwrap_or_default());
            }
            rest = tail;
        } else if !line.is_empty()
            && (usage_of.is_some_and(|name| {
                usage(&render(line, true), name).is_some_and(|u| !described(line, &u) && !mid_sentence(line))
            }) || placeholders_only(&render(line, true)))
        {
            // one that shows a group open goes on over the line ends a `%` takes, to its `\\` in the paragraph
            let shown = render(line, true);
            let open = shown.matches('{').count() > shown.matches('}').count();
            let paragraph = start.split("\n\n").next().unwrap_or_default();
            let ended = paragraph.find("\\\\\n").filter(|&i| open && !start[..i].contains("\n\\begin{"));
            rest = &start[ended.map_or(line.len(), |i| i + 2)..];
        } else {
            rest = start;
            break;
        }
    }
    let mut para: Vec<&str> = Vec::new();
    // Whether an empty line or `\par` ends it, and where what follows it begins.
    let (mut closed, mut end) = (false, 0);
    for line in rest.split_inclusive('\n') {
        let whole = line.ends_with('\n');
        let line = line.trim_end_matches('\n');
        let ends = ["\\begin{", "\\end{", "\\section"].iter().any(|m| line.starts_with(m));
        closed = line.is_empty() && whole;
        if line.is_empty() || meta(line) || ends {
            break;
        }
        end += line.len() + usize::from(whole);
        // `\par` ends a paragraph as an empty line does
        if let Some(last) = line.trim_end().strip_suffix("\\par") {
            para.push(last);
            closed = true;
            break;
        }
        para.push(line);
    }
    let para = para.join(" ");
    // A paragraph of prose is balanced: an unbalanced one is the tail of some argument.
    let names = |s: &String, n: &str| s.contains(&format!("`\\{n}`"));
    let theirs = |s: &String| stacked.iter().any(|n| names(s, n)) && usage_of.is_none_or(|own| !names(s, own));
    // Prose that its paragraph's end closes needs no period: a capital at its start, not a command or
    // a table's row, and more words than a title or a label has.
    // Nor one that leads into a display or code.
    let leads = || ["\\begin{", "\\[", "$$"].iter().any(|m| rest[end..].trim_start().starts_with(m));
    let open = |s: &str| {
        closed
            && !leads()
            && para.starts_with(char::is_uppercase)
            && !para.contains('&')
            && !para.contains("\\\\")
            && s.ends_with(|c: char| c.is_alphanumeric() || ")’”".contains(c))
            && s.split_whitespace().count() >= 8
    };
    let said = balanced(&para).then(|| sentence(&render(&para, false))).flatten();
    Some((said.filter(|s| (is_sentence(s) || open(s)) && !theirs(s))?, &rest[end..]))
}

/// The items of the list right after a sentence that ends in a colon. A display, table or code it
/// announces is not shown, and other prose is another thought.
fn announced(rest: &str) -> Option<String> {
    let rest = rest.trim_start_matches([' ', '\n']).strip_prefix("\\begin")?;
    let (env, inside) = group(rest, '{', '}')?;
    let (body, _) = inside.split_once(&format!("\\end{{{env}}}"))?;
    let items: Vec<&str> =
        body.split("\\item").skip(1).filter(|i| !i.starts_with(|c: char| c.is_ascii_alphabetic())).collect();
    // one whose braces or bars do not pair was not read right (`|%|` cut off as a comment): better none of them
    if !items.iter().all(|i| balanced(i) && i.matches('|').count() % 2 == 0) {
        return None;
    }
    let items: Vec<String> = items
        .into_iter()
        .map(|i| {
            let (label, text) = group(i, '[', ']').unwrap_or(("", i));
            render(&format!("{label} {text}"), false)
        })
        .filter(|i| !i.is_empty())
        .collect();
    (!items.is_empty()).then(|| items.join(" • "))
}

/// Whether `s` reads as a sentence: it starts as one (a capital, code, a
/// placeholder or emphasis) and ends as one (`.`, `!`, `?`, `:` or a cut).
/// A fragment (`in the THEN case`, `kernel`, `New macro`) does not.
pub fn is_sentence(s: &str) -> bool {
    let starts = s.chars().next().is_some_and(|c| c.is_uppercase() || "`‘⟨*\\".contains(c));
    starts && s.trim_end().ends_with(['.', '!', '?', ':', '…']) && s.split_whitespace().count() > 1
}

/// Whether prose starts on the usage line itself (`\cmd{\blindtext}\oarg{x} create a text. The`): two words follow the usage.
fn described(line: &str, usage: &str) -> bool {
    let line = render(line, true);
    let Some(after) = line.trim_start().strip_prefix(usage) else { return false };
    let word = |w: &str| w.trim_end_matches(['.', ',', ':', ';']).chars().all(char::is_alphabetic);
    let mut words = after.split_whitespace();
    after.starts_with(' ') && words.by_ref().take(2).filter(|w| word(w)).count() == 2
}

/// Whether `line` is a sentence that goes on: it starts with a word and leaves a group of its syntax open
/// (ltsect's `The |\@startsection{|\meta{name}|}{|%`).
fn mid_sentence(line: &str) -> bool {
    let line = render(line, true);
    line.trim_start().starts_with(char::is_uppercase) && line.matches('{').count() > line.matches('}').count()
}

/// A usage line without the name: `{⟨color⟩}[⟨model⟩]`, groups of placeholders only.
fn placeholders_only(line: &str) -> bool {
    let mut rest = line.trim();
    let mut any = false;
    while let Some(open @ ('{' | '[' | '(')) = rest.chars().next() {
        let close = closing(open);
        let Some((inner, after)) = group(rest, open, close) else { return false };
        any |= inner.contains('⟨');
        rest = after.trim_start();
    }
    any && rest.is_empty()
}

/// Whether every `}` of `s` closes a `{` before it and every `{` is
/// closed, outside `|verbatim|` and past escapes (`\{`).
fn balanced(s: &str) -> bool {
    let (mut depth, mut verb, mut escaped) = (0i32, false, false);
    for c in s.chars() {
        match c {
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            '|' => verb = !verb,
            '{' if !verb => depth += 1,
            '}' if !verb => depth -= 1,
            _ => {}
        }
        if depth < 0 {
            return false;
        }
    }
    depth == 0
}

/// The commands an l3doc anchor names: `[TF]` stands for the `T`, `F` and
/// `TF` forms, `[pTF]` adds the predicate `_p`, `[noTF]` the name itself
/// (l3doc.dtx, `function` environment).
pub fn variants(opts: &str, names: Vec<String>) -> Vec<String> {
    let opts: Vec<&str> = opts.split(',').map(str::trim).collect();
    let has = |o: &str| opts.contains(&o);
    if !has("TF") && !has("pTF") && !has("noTF") {
        return names;
    }
    let mut out = Vec::new();
    for n in names {
        out.extend(["TF", "T", "F"].map(|s| format!("{n}{s}")));
        if has("pTF")
            && let Some((base, spec)) = n.split_once(':')
        {
            out.push(format!("{base}_p:{spec}"));
        }
        if has("noTF") {
            out.push(n);
        }
    }
    out
}

/// The anchors `\begin{env}[opts]{names}` in `doc`: where each starts,
/// options, names and what follows.
pub fn anchors<'a>(doc: &'a str, env: &str) -> impl Iterator<Item = (usize, &'a str, &'a str, &'a str)> {
    let open = format!("\\begin{{{env}}}");
    unquoted(doc, &open).into_iter().filter_map(move |i| {
        let rest = &doc[i + open.len()..];
        let (opts, rest) = group(rest, '[', ']').unwrap_or(("", rest));
        let (list, after) = group(rest, '{', '}')?;
        Some((i, opts, list, after))
    })
}

/// Where the implementation part of a documented source begins, after doc's `\MaybeStop` or
/// `\StopEventually`: its end if it has none.
pub fn implementation(doc: &str) -> usize {
    ["\\MaybeStop", "\\StopEventually"].iter().flat_map(|stop| unquoted(doc, stop)).min().unwrap_or(doc.len())
}

/// Where `needle` stands in `doc` outside verbatim text.
pub fn unquoted(doc: &str, needle: &str) -> Vec<usize> {
    let mut quoted = Quoted::of(doc);
    doc.match_indices(needle).map(|(at, _)| at).filter(|&at| !quoted.holds(at)).collect()
}

/// The `\begin{env}…\end{env}` blocks of `doc`: where each starts, its body and what follows.
pub fn environments<'a>(doc: &'a str, env: &str) -> impl Iterator<Item = (usize, &'a str, &'a str)> {
    let (open, end) = (format!("\\begin{{{env}}}"), format!("\\end{{{env}}}"));
    unquoted(doc, &open).into_iter().filter_map(move |at| {
        let (body, after) = doc[at + open.len()..].split_once(&end)?;
        Some((at, body, after))
    })
}

/// The verbatim text of a manual (an example the prose shows, `|\DescribeMacro{\foo}|`, no anchor), asked place
/// after place: the text is read once, not from its start for each.
struct Quoted<'a> {
    doc: &'a str,
    /// What was read so far, and whether a `\begin{verbatim}` was the last of its marks.
    at: usize,
    open: bool,
}

impl<'a> Quoted<'a> {
    fn of(doc: &'a str) -> Self {
        Quoted { doc, at: 0, open: false }
    }

    /// Whether byte `at`, not before the last one asked, stands in verbatim text.
    fn holds(&mut self, at: usize) -> bool {
        const MARKS: [&str; 2] = ["\\begin{verbatim}", "\\end{verbatim}"];
        // a mark ends before `at`; one that ends after the last place asked starts at most its length before it
        let mut from = self.at.saturating_sub(MARKS[0].len());
        while !self.doc.is_char_boundary(from) {
            from -= 1;
        }
        let [open, close] = MARKS.map(|mark| self.doc[from..at].rfind(mark));
        if open.or(close).is_some() {
            self.open = open > close;
        }
        self.at = at;
        let line = self.doc[..at].rfind('\n').map_or(0, |i| i + 1);
        self.open || self.doc[line..at].matches('|').count() % 2 == 1
    }
}

/// The arguments a usage line shows, in order: the bracket each opens with (a bare `⟨x⟩` is read as a group) and the
/// placeholder in it, none where the line shows what to type.
pub fn slots(usage: &str) -> Vec<(char, Option<&str>)> {
    let mut rest = usage.strip_prefix("\\begin{").and_then(|u| u.split_once('}')).map_or(usage, |(_, rest)| rest);
    let placeholder = |text: &str| -> Option<(usize, usize)> {
        let from = text.find('⟨')? + '⟨'.len_utf8();
        Some((from, from + text[from..].find('⟩')?))
    };
    let mut slots = Vec::new();
    while let Some(c) = rest.chars().next() {
        rest = match c {
            '⟨' => {
                let Some((from, to)) = placeholder(rest) else { break };
                slots.push(('{', Some(&rest[from..to])));
                &rest[to + '⟩'.len_utf8()..]
            }
            '{' | '[' | '(' | '<' if let Some((arg, after)) = group(rest, c, closing(c)) => {
                slots.push((c, placeholder(arg).map(|(from, to)| &arg[from..to])));
                after
            }
            _ => &rest[c.len_utf8()..],
        };
    }
    slots
}

/// The arguments after an anchor's name, each as its placeholder:
/// `{command}[arguments]` gives `{⟨command⟩}[⟨arguments⟩]`.
pub fn placeholders(mut rest: &str) -> String {
    let mut out = String::new();
    while let Some(open @ ('{' | '[')) = rest.chars().next() {
        let close = closing(open);
        let Some((arg, after)) = group(rest, open, close) else { break };
        out.push_str(&format!("{open}⟨{}⟩{close}", render(arg, true)));
        rest = after;
    }
    out
}

/// The headings of the manual `file`: the commands its class (`\documentclass`,
/// then each `\LoadClass`) defines through `\@startsection` or `\secdef`,
/// the kernel's two ways to start a section. Read from the class files of
/// the installation `file` lies in, once per class text.
fn sectioning(file: &Path, text: &str) -> Vec<String> {
    use std::collections::HashMap;
    use std::sync::Mutex;
    static CLASSES: Mutex<Option<HashMap<u64, Vec<String>>>> = Mutex::new(None);
    let Some(root) = file.ancestors().find(|d| d.join("tex").is_dir()) else { return Vec::new() };
    let mut names = Vec::new();
    let mut class = loaded(text, "\\documentclass");
    for _ in 0..8 {
        let Some(path) = class.and_then(|c| super::kept::class(root, class_file(c))) else { break };
        let Some(code) = super::read(&path).ok().and_then(|bytes| String::from_utf8(bytes).ok()) else { break };
        let mut cache = crate::util::lock(&CLASSES);
        names.extend(
            cache
                .get_or_insert_with(HashMap::new)
                .entry(crate::util::digest::bytes_hash(code.as_bytes()))
                .or_insert_with(|| starts_sections(&code))
                .clone(),
        );
        class = loaded(&code, "\\LoadClass");
    }
    names
}

/// The class `\documentclass` or `\LoadClass` (`cmd`) names in `code`.
fn loaded(code: &str, cmd: &str) -> Option<String> {
    let rest = code[code.find(cmd)? + cmd.len()..].trim_start();
    let rest = group(rest, '[', ']').map_or(rest, |(_, r)| r);
    Some(group(rest.trim_start(), '{', '}')?.0.trim().to_string())
}

/// Each command `code` defines: its name and the code from its definition up to the next one.
fn definitions(code: &str) -> Vec<(String, &str)> {
    const DEFINE: [&str; 5] = ["\\newcommand", "\\renewcommand", "\\providecommand", "\\DeclareRobustCommand", "\\def"];
    let mut starts: Vec<(usize, &str)> = DEFINE.iter().flat_map(|d| code.match_indices(d)).collect();
    starts.sort();
    let mut defined = Vec::new();
    for (i, &(at, define)) in starts.iter().enumerate() {
        let end = starts.get(i + 1).map_or(code.len(), |n| n.0);
        let rest = code[at + define.len()..end].trim_start_matches(['*', ' ', '{']);
        let Some(name) = rest.strip_prefix('\\') else { continue };
        let name: String = name.chars().take_while(|c| c.is_ascii_alphabetic() || *c == '@').collect();
        if !name.is_empty() {
            defined.push((name, &code[at..end]));
        }
    }
    defined
}

/// The commands `code` defines whose definition reaches `\@startsection` or `\secdef`.
fn starts_sections(code: &str) -> Vec<String> {
    let mut names = Vec::new();
    for (name, body) in definitions(code) {
        if (body.contains("\\@startsection") || body.contains("\\secdef")) && !names.contains(&name) {
            names.push(name);
        }
    }
    names
}

/// The commands `code` defines that only set a margin note (footmisc's
/// `\newcommand\NEW[1]{\marginpar{New: #1}}`): their arguments are no part of the text around them.
fn margin_notes(code: &str) -> Vec<String> {
    let only_a_note = |(name, definition): (String, &str)| {
        // past the name and its parameters, the body
        let after = &definition[definition.find(&format!("\\{name}"))? + name.len() + 1..];
        let mut after = after.trim_start_matches('}');
        while let Some((_, rest)) = group(after, '[', ']') {
            after = rest;
        }
        let (body, _) = group(&after[after.find('{')?..], '{', '}')?;
        let note = body.contains("\\marginpar") && body.contains('#');
        (note && render(&without(body.to_string(), &["marginpar".into()]), true).is_empty()).then_some(name)
    };
    // the manual's own definitions: what the package's code defines is what the manual documents
    let manual =
        code.split("\\begin{macrocode}").enumerate().map(|(i, part)| match part.split_once("\\end{macrocode}") {
            Some((_, after)) if i > 0 => after,
            _ if i > 0 => "",
            _ => part,
        });
    manual.flat_map(definitions).filter_map(only_a_note).collect()
}

/// `line` without the calls of `commands`, arguments and all.
fn without(line: String, commands: &[String]) -> String {
    commands.iter().fold(line, |line, name| {
        let call = format!("\\{name}");
        let mut parts = line.split(&call);
        let mut out = parts.next().unwrap_or_default().to_string();
        for part in parts {
            if !part.starts_with(['{', '[']) {
                out = format!("{out}\\{name}{part}");
            } else {
                out.push_str(arguments(part).1);
            }
        }
        out
    })
}

/// The places in `file` of its [`numbered`] lines joined as `doc`: an
/// offset's line and the last heading before it (a command of the
/// manual's class that starts a section, [`sectioning`]).
pub struct Places {
    path: String,
    starts: Vec<usize>,
    numbers: Vec<usize>,
    headings: Vec<(usize, String)>,
}

impl Places {
    /// The [`lines`] of `file` joined, with their places.
    pub fn of(file: &Path, text: &str) -> (String, Places) {
        let sections = sectioning(file, text);
        let notes = margin_notes(text);
        let (lines, numbers): (Vec<String>, Vec<usize>) =
            numbered(file, text).into_iter().map(|(l, n)| (without(l, &notes), n)).unzip();
        let doc = lines.join("\n");
        let starts = std::iter::once(0).chain(doc.match_indices('\n').map(|(i, _)| i + 1)).collect();
        let mut headings: Vec<(usize, String)> = sections
            .iter()
            .flat_map(|s| {
                let cmd = format!("\\{s}");
                doc.match_indices(&cmd)
                    .filter_map(|(i, _)| {
                        let rest = doc[i + cmd.len()..].trim_start_matches('*');
                        if rest.starts_with(|c: char| c.is_ascii_alphabetic()) {
                            return None;
                        }
                        let rest = group(rest, '[', ']').map_or(rest, |(_, r)| r);
                        Some((i, render(group(rest, '{', '}')?.0, false)))
                    })
                    .collect::<Vec<_>>()
            })
            .collect();
        headings.sort();
        let places = Places { path: file.to_string_lossy().into_owned(), starts, numbers, headings };
        (doc, places)
    }

    pub fn at(&self, offset: usize) -> super::Place {
        let before = self.headings.partition_point(|(i, _)| *i <= offset);
        super::Place {
            path: self.path.clone(),
            line: self
                .numbers
                .get(self.starts.partition_point(|s| *s <= offset).saturating_sub(1))
                .copied()
                .unwrap_or(1),
            section: before.checked_sub(1).map(|i| self.headings[i].1.clone()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Bug: each place read the manual from its start, quadratic in its size.
    #[test]
    fn verbatim_text_is_known_place_after_place() {
        let doc = "\\x |\\x| é\\x\n\\begin{verbatim}\\x\n\\x\\begin{verbatim}é\\end{verbatim}\\x |\\x\n\\x\\end{verbatim}\\x\n\\begin{verbatim}\\x";
        let whole = |at: usize| {
            let line = doc[..at].rfind('\n').map_or(0, |i| i + 1);
            let open = doc[..at].rfind("\\begin{verbatim}");
            doc[line..at].matches('|').count() % 2 == 1 || open > doc[..at].rfind("\\end{verbatim}")
        };
        for needle in ["\\x", "\\", "e", "x"] {
            let slow: Vec<usize> = doc.match_indices(needle).map(|m| m.0).filter(|&at| !whole(at)).collect();
            assert_eq!(unquoted(doc, needle), slow, "{needle}");
        }
    }

    #[test]
    fn usage_lines_and_text() {
        let l3 = render("\\cs{tl_set:Nn} \\meta{tl~var} \\Arg{tokens}", true);
        assert_eq!(usage(&l3, "tl_set:Nn").as_deref(), Some("\\tl_set:Nn ⟨tl var⟩ {⟨tokens⟩}"));
        let doc = render("|\\ifthenelse{|\\meta{test}|}{|\\meta{then}|}{|\\meta{else}|}|", true);
        assert_eq!(usage(&doc, "ifthenelse").as_deref(), Some("\\ifthenelse{⟨test⟩}{⟨then⟩}{⟨else⟩}"));
        assert_eq!(usage("\\iffoo{⟨x⟩}", "if"), None);
        let beamer = render("\\cs{alt}\\sarg{overlay specification}\\marg{default text}\\marg{alternative text}", true);
        let sig = "\\alt<⟨overlay specification⟩>{⟨default text⟩}{⟨alternative text⟩}";
        assert_eq!(usage(&beamer, "alt").as_deref(), Some(sig));
        let text = render("Errors, for the \\LaTeX{} core (\\emph{cf.}~\\cs{q_nil}). More.", false);
        assert_eq!(sentence(&text).as_deref(), Some("Errors, for the LaTeX core (*cf.* `\\q_nil`)."));
    }

    #[test]
    fn a_command_to_type_names_no_argument() {
        let shown = render("\\cs{newcommand}|*|\\marg{\\cs{FOO}}\\oarg{i}\\marg{TEXT}", true);
        assert_eq!(shown, "\\newcommand*{\\FOO}[⟨i⟩]{⟨TEXT⟩}");
        assert_eq!(slots(&shown), [('{', None), ('[', Some("i")), ('{', Some("TEXT"))]);
        assert_eq!(slots("\\begin{frame}<⟨overlay⟩>[⟨key⟩=⟨value⟩]"), [('<', Some("overlay")), ('[', Some("key"))]);
        assert_eq!(slots("\\tl_set:Nn ⟨tl var⟩ {⟨tokens⟩}"), [('{', Some("tl var")), ('{', Some("tokens"))]);
    }

    /// booktabs.dtx: `=` and `"` stand for `|`, which it takes back for its tables.
    #[test]
    fn verbatim_text_stands_between_the_marks_the_manual_names() {
        let doc = "\\MakeShortVerb{\\=}\n\\MakeShortVerb{\\|}\n% a =\\toprule\\midrule= or ={|}= \\=o =\n\\DeleteShortVerb{\\|}";
        let read = |doc: &str| render(&lines(Path::new("a.dtx"), doc)[2], false);
        assert_eq!(read(doc), "a `\\toprule\\midrule` or `{|}` o =");
        assert_eq!(read(&format!("{doc}\\DeleteShortVerb{{\\=}}")), "a =`\\toprule\\midrule`= or =|= o =");
    }

    #[test]
    fn code_beside_code_is_one_piece_and_quotes_are_none() {
        assert_eq!(render("|\\a||\\b|\\c ``x'' and `y'", false), "`\\a\\b\\c` “x” and ‘y’");
        assert_eq!(render("the `writer's cut' of its authors' text", false), "the ‘writer's cut’ of its authors' text");
        assert_eq!(render("|''|", false), "`''`");
    }

    /// footmisc's `norule` ends without a period, its `splitrule` opens a sentence in parentheses.
    #[test]
    fn a_paragraphs_end_closes_prose() {
        let said = |t: &str| description(t, None);
        let norule = "This option suppresses the rule, and advances the skip a bit to compensate\n\n";
        assert_eq!(said(norule).as_deref(), Some(norule.trim()));
        let split = "It puts a rule above a split footnote.  (Remember that they are rare.)\n\n";
        assert_eq!(said(split).as_deref(), Some("It puts a rule above a split footnote."));
        for none in [
            "New macro\n\n",
            "This sentence goes on and on over lines and then\n\\begin{verbatim}",
            "This sentence goes on and on over lines and then\n\n\\begin{verbatim}",
            "\\subsection{All the things that are new in this version}\n\n",
            "Name & what the option of this name does here\n\n",
            "This option suppresses the rule, and then it goes on with,\n\n",
        ] {
            assert_eq!(said(none), None, "{none}");
        }
    }

    #[test]
    fn a_colon_takes_what_it_announces() {
        let said = |t: &str| description(t, None).unwrap_or_default();
        let list =
            "It has two forms:\n\\begin{itemize}\n\\item The short one.\n\\item[long] With more.\n\\end{itemize}\n";
        assert_eq!(said(list), "It has two forms: The short one. • long With more.");
        assert_eq!(said("It works so:\n\nEach note is set apart.\n"), "It works so:");
        let table = "It gives three commands:\n\\begin{center}\n\\begin{tabular}{l}\nx\n\\end{tabular}\n\\end{center}\nBy default, they are rules.\n";
        assert_eq!(said(table), "It gives three commands:");
        for alone in
            ["Use it so:\n\\begin{verbatim}\nx\n\\end{verbatim}\n", "Use it so:\n\n\\subsection{Next}\nMore.\n"]
        {
            assert_eq!(said(alone), "Use it so:", "{alone}");
        }
    }

    /// ltsect.dtx's `\secdef`: its syntax line goes over a line end, and an item of its list is cut at `|%|`.
    #[test]
    fn a_syntax_line_and_a_cut_item_are_no_text() {
        let doc = "|\\f{|\\meta{a}|}{|\n\\meta{b}|}|\\\\\nUse it as follows:\n\\begin{enumerate}\n\\item |\\def| and\n|\n\\end{enumerate}\n";
        assert_eq!(description(doc, Some("f")).as_deref(), Some("Use it as follows:"));
    }

    /// ltsect.dtx's `\@startsection`: the sentence begins with its syntax, which goes over lines.
    #[test]
    fn a_sentence_that_starts_with_syntax_is_whole() {
        let doc = "The |\\f{|\\meta{a}|}{|\n\\meta{b}|}| command is the mother.\n";
        assert_eq!(description(doc, Some("f")).as_deref(), Some("The `\\f{`⟨a⟩`}{` ⟨b⟩`}` command is the mother."));
    }

    #[test]
    fn a_margin_note_is_no_part_of_the_text() {
        let dtx = "% \\newcommand\\NEW[1]{\\marginpar{\\mbox{}\\fbox{New: #1}}}\n% \\newcommand\\pkg[1]{\\texttt{#1}\\marginpar{#1}}\n% These\\NEW{2022-02}\n% two of \\pkg{x} and \\NEWS{y}.\n";
        let (doc, _) = Places::of(Path::new("a.dtx"), dtx);
        assert!(doc.ends_with("These\ntwo of \\pkg{x} and \\NEWS{y}."), "{doc}");
    }

    #[test]
    fn a_line_comment_joins_the_next_line() {
        let lines = lines(Path::new("a.dtx"), "% |\\x{|^^A\n%  \\meta{y}|}|\n\\code\n%% meta\n");
        assert_eq!(lines, vec!["|\\x{|\\meta{y}|}|", "", ""]);
        let commented = super::lines(Path::new("a.dtx"), "% from\n% % \\pkg{x}\n% them.\n");
        assert_eq!(commented, ["from", "them."]);
    }
}

#[cfg(test)]
mod broken_input {
    use super::*;

    /// Every reader of documentation markup takes any text, closed or not.
    #[test]
    fn no_markup_is_too_broken() {
        const OWN: [&str; 18] = [
            "(",
            ")",
            "|",
            "`",
            "'",
            "<",
            ">",
            "#",
            "\\cs",
            "\\marg",
            "\\meta",
            "\\begin{",
            "\\end{",
            "\\DescribeMacro",
            "\\section",
            ",",
            "=",
            "*",
        ];
        let file = std::path::Path::new("a.dtx");
        for text in crate::util::broken(&OWN, 12, 8000) {
            lines(file, &text);
            numbered(file, &text);
            group(&text, '{', '}');
            argument(&text);
            names(&text);
            render(&text, false);
            render(&text, true);
            arguments(&text);
            sentence(&text);
            description(&text, None);
            description(&text, Some(&text));
            described(&text, &text);
            variants(&text, vec![text.clone()]);
            environments(&text, "macro").count();
            anchors(&text, "macro").count();
            placeholders(&text);
            sectioning(file, &text);
        }
    }
}
