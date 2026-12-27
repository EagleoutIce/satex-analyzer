/// A single magic comment found in a source file, such as `% !TeX program =
/// lualatex`. Collected into [`crate::plugins::Plugins::magic`].
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Magic {
    pub key: String,
    pub value: String,
    pub line: usize,
}

/// Scan a source file's leading comment block (before its first line of code) for magic comments.
///
/// Recognizes:
/// - TeXworks/TeXShop: `% !TeX program = <engine>`, `% !TeX root = <file>`,
///   `% !TeX encoding = <encoding>`, `% !TeX spellcheck = <language>`
/// - BibTeX selection: `% !BIB program = <tool>`
/// - Arara directives: `% arara: <rule> { <options> }`
///
/// Returns them in order. No execution.
pub fn scan(source: &str) -> Vec<Magic> {
    scan_with(source, &MagicConfig::default())
}

/// `magic:` in `satex.yaml`: which comments are magic.
#[derive(Clone, Debug, serde::Deserialize, serde::Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct MagicConfig {
    /// Read `% arara:` directives as the build's steps.
    pub arara: bool,
    /// The heads of `key = value` comments, matched ignoring case: `!TeX`
    /// gives `% !TeX program = lualatex` the key `TeX program`.
    pub prefixes: Vec<String>,
}

impl Default for MagicConfig {
    fn default() -> MagicConfig {
        MagicConfig { arara: true, prefixes: vec!["!TeX".into(), "!BIB".into()] }
    }
}

/// The value of the first comment with `key`, in any case.
pub fn value<'a>(magic: &'a [Magic], key: &str) -> Option<&'a str> {
    magic.iter().find(|m| m.key.eq_ignore_ascii_case(key)).map(|m| m.value.as_str())
}

/// [`scan`] with the comments `cfg` makes magic.
pub fn scan_with(source: &str, cfg: &MagicConfig) -> Vec<Magic> {
    // the leading block ends at the first line with code
    let first_code = source
        .lines()
        .position(|l| !l[..crate::engine::tex::comment_start(l).unwrap_or(l.len())].trim().is_empty())
        .map_or(usize::MAX, |i| i + 1);
    // the leading block has no code, so nothing in it is verbatim
    crate::engine::tex::real_comments(source, |_, _| false)
        .into_iter()
        .take_while(|(line, ..)| *line < first_code)
        .filter_map(|(line, at, text)| {
            let (key, value) = parse_magic_comment(text[at + 1..].trim_start(), cfg)?;
            text[..at].trim().is_empty().then_some(Magic { key, value, line })
        })
        .collect()
}

/// The keys editors read after a head (`% !TeX program = …`), TeXShop's `TS-program` among them.
pub const KEYS: [&str; 5] = ["program", "root", "encoding", "spellcheck", "TS-program"];

/// A comment line's head and key, `("!TeX", "program")` for `% !TeX program = lualatex`, known or
/// not: what a check for a misspelled magic comment compares.
pub fn head_and_key(line: &str) -> Option<(&str, &str)> {
    let rest = line.trim_start().strip_prefix('%')?.trim_start();
    let (head, tail) = rest.split_once(char::is_whitespace)?;
    let key = tail.split_once('=')?.0.trim();
    (head.starts_with('!') && !key.is_empty() && !key.contains(char::is_whitespace)).then_some((head, key))
}

/// `content` after `prefix`, ignoring case: editors write `!TeX`, `!TEX` and
/// `!tex` alike.
fn directive<'a>(content: &'a str, prefix: &str) -> Option<&'a str> {
    let head = content.get(..prefix.len())?;
    head.eq_ignore_ascii_case(prefix).then(|| &content[prefix.len()..])
}

/// A magic comment's key and value, if `content` is one `cfg` knows.
fn parse_magic_comment(content: &str, cfg: &MagicConfig) -> Option<(String, String)> {
    for prefix in &cfg.prefixes {
        if let Some(rest) = directive(content, &format!("{prefix} "))
            && let Some((key, value)) = rest.split_once('=')
        {
            // TeXShop's `TS-program` is TeXworks' `program`.
            let key = key.trim();
            let key = if key.eq_ignore_ascii_case("TS-program") { "program" } else { key };
            return Some((format!("{} {key}", prefix.trim_start_matches('!')), value.trim().to_string()));
        }
    }
    let directive = content.strip_prefix("arara:").filter(|_| cfg.arara)?;
    Some(("arara".to_string(), directive.trim().to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scans_tex_program() {
        let source = "% !TeX program = lualatex\n\\documentclass{article}\n";
        let magics = scan(source);
        assert_eq!(magics.len(), 1);
        assert_eq!(magics[0].key, "TeX program");
        assert_eq!(magics[0].value, "lualatex");
    }

    #[test]
    fn scans_tex_root() {
        let source = "% !TeX root = main.tex\n\\input{other.tex}\n";
        let magics = scan(source);
        assert_eq!(magics.len(), 1);
        assert_eq!(magics[0].key, "TeX root");
        assert_eq!(magics[0].value, "main.tex");
    }

    #[test]
    fn scans_any_case_and_texshop_program() {
        for source in ["% !TEX program = xelatex\n", "% !tex TS-program = xelatex\n"] {
            let magics = scan(source);
            assert_eq!(magics.len(), 1, "{source}");
            assert!(magics[0].key.eq_ignore_ascii_case("TeX program"), "{source}");
            assert_eq!(magics[0].value, "xelatex");
        }
    }

    #[test]
    fn scans_bib_program() {
        let source = "% !BIB program = biber\n\\usepackage{biblatex}\n";
        let magics = scan(source);
        assert_eq!(magics.len(), 1);
        assert_eq!(magics[0].key, "BIB program");
        assert_eq!(magics[0].value, "biber");
    }

    #[test]
    fn scans_arara_directive() {
        let source = "% arara: pdflatex\n\\documentclass{article}\n";
        let magics = scan(source);
        assert_eq!(magics.len(), 1);
        assert_eq!(magics[0].key, "arara");
        assert_eq!(magics[0].value, "pdflatex");
    }

    #[test]
    fn finds_every_magic_comment_of_the_leading_block() {
        let source =
            "% !TeX program = lualatex\n% !TeX root = main.tex\n\\documentclass{article}\n% !TeX encoding = utf8\n";
        let magics = scan(source);
        assert_eq!(magics.len(), 2);
        assert_eq!(magics[0].key, "TeX program");
        assert_eq!(magics[1].key, "TeX root");
    }

    #[test]
    fn arara_off_keeps_tex_program() {
        let cfg = serde_yaml_ng::from_str::<crate::project::config::Config>("magic: {arara: false}").unwrap().magic;
        let magics = scan_with("% arara: pdflatex\n% !TeX program = lualatex\n", &cfg);
        assert_eq!(magics.len(), 1);
        assert_eq!(magics[0].key, "TeX program");
    }
}

#[cfg(test)]
mod broken_input {
    use super::*;

    /// Magic comments and `%` lines of any spelling are read without ending the run.
    #[test]
    fn no_magic_comment_is_too_broken() {
        const OWN: [&str; 16] = [
            "%",
            "\\",
            "!TeX ",
            "!TEX",
            "!BIB ",
            "arara:",
            "program",
            "TS-program",
            "=",
            " = ",
            "{",
            "}",
            ",",
            "\\verb",
            "|",
            "[[",
        ];
        let cfg = MagicConfig { arara: true, prefixes: vec!["!TeX".into(), String::new(), "é".into()] };
        for text in crate::util::broken(&OWN, 10, 8000) {
            scan(&text);
            scan_with(&text, &cfg);
            head_and_key(&text);
            crate::engine::tex::comment_start(&text);
            crate::engine::tex::uncommented_text(&text);
            crate::engine::tex::brace_group(&text);
            crate::engine::tex::comma_split(&text);
            crate::plugins::input_name(&text);
            crate::plugins::code_words(&text);
            crate::plugins::preload::requested(&text);
            crate::plugins::preload::from_command(&text);
            crate::plugins::preload::dumped_part(&text);
            crate::plugins::discovery::is_document(&text);
            crate::plugins::discovery::declared_root(std::path::Path::new("a.tex"), &text);
            crate::analysis::roles::environment(&text, "a");
        }
    }
}
