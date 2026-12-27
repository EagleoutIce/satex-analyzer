//! What the document hands the PDF writer, read the way a PDF reader reads
//! it: content-stream operators from literals, names from objects (PDF 32000,
//! § 7.2 lexical conventions, § 8.4.2 graphics state operators, § 14.6
//! marked content, § 8.11 optional content).

/// What a payload is, by the primitive that carried it and, for a `\special`, by
/// the `pdf:` command it starts with (dvipdfmx manual, "PDF specials").
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Payload<'a> {
    /// Operators placed in the page's content stream.
    Content(&'a str),
    /// An object, a dictionary entry or page resources.
    Object(&'a str),
    Other,
}

pub fn classify<'a>(detail: &str, text: &'a str) -> Payload<'a> {
    match detail {
        "literal" => Payload::Content(text),
        "object" | "resources" => Payload::Object(text),
        "special" => {
            let Some(command) = text.trim_start().strip_prefix("pdf:") else { return Payload::Other };
            let command = command.trim_start();
            let keyword_len = command.find(|c: char| !c.is_ascii_alphabetic()).unwrap_or(command.len());
            let (keyword, rest) = command.split_at(keyword_len);
            match keyword {
                "content" | "literal" | "code" => {
                    let rest = rest.trim_start();
                    let rest = rest.strip_prefix("direct").unwrap_or(rest);
                    Payload::Content(rest)
                }
                "obj" | "put" | "stream" | "pageresources" => Payload::Object(rest),
                _ => Payload::Other,
            }
        }
        _ => Payload::Other,
    }
}

/// An operator that opens or closes a nesting in a content stream.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Operator {
    /// `BMC`, or `BDC` with the property it names: `/OC /name BDC` refers to
    /// an optional content group through the page's `/Properties`.
    BeginMarked { operator: &'static str, optional_content: Option<String> },
    /// `EMC`.
    EndMarked,
    /// `q`.
    Save,
    /// `Q`.
    Restore,
}

impl Operator {
    pub fn name(&self) -> &'static str {
        match self {
            Operator::BeginMarked { operator, .. } => operator,
            Operator::EndMarked => "EMC",
            Operator::Save => "q",
            Operator::Restore => "Q",
        }
    }

    pub fn opens(&self) -> bool {
        matches!(self, Operator::BeginMarked { .. } | Operator::Save)
    }

    /// The operator that closes what this one opens.
    pub fn closer(&self) -> &'static str {
        match self {
            Operator::BeginMarked { .. } | Operator::EndMarked => "EMC",
            Operator::Save | Operator::Restore => "Q",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Lexeme {
    Name(String),
    Word(String),
    /// A string, `(…)` or `<…>`, as text.
    Text(String),
    Other,
    DictOpen,
    DictClose,
    ArrayOpen,
    ArrayClose,
}

fn is_delimiter(c: char) -> bool {
    c.is_whitespace() || "()<>[]{}/%".contains(c)
}

fn hex(c: char) -> Option<u8> {
    c.to_digit(16).map(|d| d as u8)
}

fn push(bytes: &mut Vec<u8>, c: char) {
    bytes.extend_from_slice(c.encode_utf8(&mut [0; 4]).as_bytes());
}

/// The text of a string's bytes: UTF-16 after its mark (§ 7.9.2.2), else as they are.
fn string(bytes: &[u8]) -> String {
    match bytes.strip_prefix(b"\xFE\xFF") {
        Some(wide) => {
            let units: Vec<u16> = wide.as_chunks().0.iter().map(|&b| u16::from_be_bytes(b)).collect();
            String::from_utf16_lossy(&units)
        }
        None => String::from_utf8_lossy(bytes).into_owned(),
    }
}

fn lex(text: &str) -> Vec<Lexeme> {
    let mut out = Vec::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            c if c.is_whitespace() => {}
            '%' => {
                for c in chars.by_ref() {
                    if c == '\n' || c == '\r' {
                        break;
                    }
                }
            }
            '(' => {
                let (mut depth, mut bytes) = (1, Vec::new());
                while let Some(c) = chars.next() {
                    match c {
                        '\\' => match chars.next() {
                            Some(d @ '0'..='7') => {
                                let mut code = d as u32 - 48;
                                for _ in 0..2 {
                                    let Some(d) = chars.next_if(|c| ('0'..='7').contains(c)) else { break };
                                    code = code * 8 + (d as u32 - 48);
                                }
                                bytes.push(code as u8);
                            }
                            Some(c) => push(&mut bytes, c),
                            None => {}
                        },
                        '(' => {
                            depth += 1;
                            push(&mut bytes, c);
                        }
                        ')' => {
                            depth -= 1;
                            if depth == 0 {
                                break;
                            }
                            push(&mut bytes, c);
                        }
                        c => push(&mut bytes, c),
                    }
                }
                out.push(Lexeme::Text(string(&bytes)));
            }
            '<' if chars.peek() == Some(&'<') => {
                chars.next();
                out.push(Lexeme::DictOpen);
            }
            '<' => {
                let digits: Vec<u8> = chars.by_ref().take_while(|c| *c != '>').filter_map(hex).collect();
                let bytes: Vec<u8> = digits.chunks(2).map(|d| d[0] << 4 | d.get(1).copied().unwrap_or(0)).collect();
                out.push(Lexeme::Text(string(&bytes)));
            }
            '>' if chars.peek() == Some(&'>') => {
                chars.next();
                out.push(Lexeme::DictClose);
            }
            '[' => out.push(Lexeme::ArrayOpen),
            ']' => out.push(Lexeme::ArrayClose),
            '/' => {
                let mut name = String::new();
                while let Some(&c) = chars.peek() {
                    if is_delimiter(c) {
                        break;
                    }
                    chars.next();
                    // `#6A` is `j` (§ 7.3.5)
                    let mut code = chars.clone();
                    match (c, code.next().and_then(hex), code.next().and_then(hex)) {
                        ('#', Some(high), Some(low)) => {
                            name.push(char::from(high << 4 | low));
                            chars = code;
                        }
                        _ => name.push(c),
                    }
                }
                out.push(Lexeme::Name(name));
            }
            c if is_delimiter(c) => out.push(Lexeme::Other),
            c => {
                let mut word = c.to_string();
                while let Some(&c) = chars.peek() {
                    if is_delimiter(c) {
                        break;
                    }
                    word.push(c);
                    chars.next();
                }
                out.push(Lexeme::Word(word));
            }
        }
    }
    out
}

/// What a PDF does beyond showing pages, jumping in itself and opening web pages (PDF 32000, § 12.6.4).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    /// Starts a program or opens a file with its program.
    Launch(String),
    JavaScript,
    /// Sends form fields to an address.
    Submit(String),
    /// Reads form fields from a file.
    Import(String),
    /// Opens a file of the reader's machine, or one on another machine by its path.
    Open(String),
    /// Holds a file, by its name.
    Embeds(String),
}

/// What the dictionary around `at` holds, all of `lexemes` where none is.
fn dictionary(lexemes: &[Lexeme], at: usize) -> &[Lexeme] {
    let edge = |from: Vec<usize>, outer: Lexeme, inner: Lexeme| {
        let mut depth = 0usize;
        from.into_iter().find(|&i| {
            let found = lexemes[i] == outer && depth == 0;
            if lexemes[i] == inner {
                depth += 1;
            } else if lexemes[i] == outer {
                depth = depth.saturating_sub(1);
            }
            found
        })
    };
    let start = edge((0..at).rev().collect(), Lexeme::DictOpen, Lexeme::DictClose).unwrap_or(0);
    let end = edge((at..lexemes.len()).collect(), Lexeme::DictClose, Lexeme::DictOpen).unwrap_or(lexemes.len());
    &lexemes[start..end]
}

/// The actions in the PDF object, annotation or pdfmark `object`, in order.
pub fn actions(object: &str) -> Vec<Action> {
    let lexemes = lex(object);
    // the text of one of `keys` in the dictionary around `at`, a file specification in it included
    let text_of = |at: usize, keys: &[&str]| {
        let pairs = dictionary(&lexemes, at).windows(2).find_map(|pair| match pair {
            [Lexeme::Name(key), Lexeme::Text(text)] if keys.contains(&key.as_str()) => Some(text.clone()),
            _ => None,
        });
        pairs.unwrap_or_default()
    };
    // a path from the root, a share, a `file:` address
    let local = |target: &str| {
        let start = target.trim_start().to_ascii_lowercase();
        start.starts_with("file:") || start.starts_with("\\\\")
    };
    let mut out = Vec::new();
    for (at, pair) in lexemes.windows(2).enumerate() {
        let [Lexeme::Name(key), Lexeme::Name(kind)] = pair else { continue };
        let action = match (key.as_str(), kind.as_str()) {
            ("Type", "Filespec") if lexemes.iter().any(|l| matches!(l, Lexeme::Name(n) if n == "EF")) => {
                Action::Embeds(text_of(at, &["F", "UF"]))
            }
            ("S" | "Subtype" | "Action", "Launch") => Action::Launch(text_of(at, &["F", "UF", "File", "Unix"])),
            ("S" | "Subtype" | "Action", "JavaScript") => Action::JavaScript,
            ("S" | "Subtype" | "Action", "SubmitForm") => Action::Submit(text_of(at, &["F", "UF", "URL"])),
            ("S" | "Subtype" | "Action", "ImportData") => Action::Import(text_of(at, &["F", "UF"])),
            ("S" | "Subtype" | "Action", "URI") => match text_of(at, &["URI"]) {
                target if local(&target) => Action::Open(target),
                _ => continue,
            },
            ("S" | "Subtype" | "Action", "GoToR" | "GoToE") => match text_of(at, &["F", "UF", "File"]) {
                target if local(&target) || target.starts_with('/') => Action::Open(target),
                _ => continue,
            },
            _ => continue,
        };
        out.push(action);
    }
    out
}

/// The nesting operators of a content stream, in order.  An operator stands
/// after its operands; a word inside a dictionary or array is an operand.
pub fn operators(content: &str) -> Vec<Operator> {
    let mut out = Vec::new();
    let mut depth = 0usize;
    let mut operands: Vec<Lexeme> = Vec::new();
    for lexeme in lex(content) {
        match &lexeme {
            Lexeme::DictOpen | Lexeme::ArrayOpen => depth += 1,
            Lexeme::DictClose | Lexeme::ArrayClose => depth = depth.saturating_sub(1),
            Lexeme::Word(word) if depth == 0 && !is_number(word) => {
                let operator = match word.as_str() {
                    "BMC" => Some(Operator::BeginMarked { operator: "BMC", optional_content: None }),
                    "BDC" => {
                        Some(Operator::BeginMarked { operator: "BDC", optional_content: optional_content(&operands) })
                    }
                    "EMC" => Some(Operator::EndMarked),
                    "q" => Some(Operator::Save),
                    "Q" => Some(Operator::Restore),
                    _ => None,
                };
                out.extend(operator);
                operands.clear();
                continue;
            }
            _ => {}
        }
        operands.push(lexeme);
    }
    out
}

fn is_number(word: &str) -> bool {
    word.parse::<f64>().is_ok() || matches!(word, "true" | "false" | "null" | "R")
}

/// `/OC /name BDC`: the tag and the property are the two operands.
fn optional_content(operands: &[Lexeme]) -> Option<String> {
    match operands {
        [.., Lexeme::Name(tag), Lexeme::Name(property)] if tag == "OC" => Some(property.clone()),
        _ => None,
    }
}

/// Every name an object mentions: a `/Properties` entry among them.
pub fn names(object: &str) -> Vec<String> {
    lex(object)
        .into_iter()
        .filter_map(|lexeme| match lexeme {
            Lexeme::Name(name) => Some(name),
            _ => None,
        })
        .collect()
}

/// Whether `object` is a structure element that shows a figure and says nothing of it: neither `/Alt` nor `/ActualText`
/// (ISO 32000-2 § 14.9.3).
pub fn silent_figure(object: &str) -> bool {
    let names = names(object);
    let holds = |key: &str, value: &str| names.windows(2).any(|pair| pair[0] == key && pair[1] == value);
    holds("Type", "StructElem")
        && holds("S", "Figure")
        && !names.iter().any(|name| matches!(name.as_str(), "Alt" | "ActualText"))
}

#[cfg(test)]
mod broken_input {
    use super::*;

    /// PDF text a document writes itself is lexed to its end, however its strings are nested.
    #[test]
    fn no_pdf_text_is_too_broken() {
        const OWN: [&str; 22] = [
            "(", ")", "<", ">", "<<", ">>", "[", "]", "{", "}", "/", "\\", "%", "#", "feff", "FEFF", "pdf:", "obj",
            "BDC", "EMC", "/S /URI", "\\0",
        ];
        for text in crate::util::broken(&OWN, 14, 10_000) {
            lex(&text);
            actions(&text);
            operators(&text);
            names(&text);
            for detail in ["literal", "object", "special"] {
                classify(detail, &text);
            }
        }
    }
}
