//! What satex reads from a `latexmkrc` without running Perl, and the `% arara:` directives of a document.

use std::path::{Path, PathBuf};

use super::config::Engine;

pub struct Setting {
    pub line: u32,
    pub key: String,
    pub value: String,
}

pub struct CustomDependency {
    pub line: u32,
    pub from: String,
    pub to: String,
}

pub struct Latexmkrc {
    pub path: PathBuf,
    pub settings: Vec<Setting>,
    pub tex_cmds: Option<Setting>,
    pub dependencies: Vec<CustomDependency>,
}

pub const COMMANDS: [(&str, Engine); 4] =
    [("pdflatex", Engine::PdfTeX), ("lualatex", Engine::LuaTeX), ("xelatex", Engine::XeTeX), ("latex", Engine::PdfTeX)];

pub fn command_of(mode: &str) -> (&'static str, Engine) {
    let [pdf, lua, xe, dvi] = COMMANDS;
    match mode {
        "1" => pdf,
        "4" => lua,
        "5" => xe,
        _ => dvi,
    }
}

pub const SHELL_ESCAPE: [&str; 4] = ["-shell-escape", "--shell-escape", "-enable-write18", "--enable-write18"];

impl Latexmkrc {
    pub fn read(path: &Path) -> Option<Latexmkrc> {
        let text = crate::project::overlay::read_to_string(path).ok()?;
        let mut rc =
            Latexmkrc { path: path.to_path_buf(), settings: Vec::new(), tex_cmds: None, dependencies: Vec::new() };
        for (code, line) in &perl_statements(&text) {
            let line = *line;
            if let Some(rest) = code.strip_prefix('$')
                && let Some((key, value)) = rest.split_once('=')
                && !key.ends_with(['.', '!', '=', '<', '>'])
            {
                let key = key.trim().to_string();
                rc.settings.push(Setting { line, key, value: perl_value(value) });
            } else if let Some(arguments) = call(code, "set_tex_cmds") {
                let value = arguments.first().cloned().unwrap_or_default();
                rc.tex_cmds = Some(Setting { line, key: "set_tex_cmds".into(), value });
            } else if let Some(arguments) = call(code, "add_cus_dep")
                && let [from, to, ..] = arguments.as_slice()
            {
                rc.dependencies.push(CustomDependency { line, from: extension(from), to: extension(to) });
            }
        }
        Some(rc)
    }

    pub fn setting(&self, key: &str) -> Option<&Setting> {
        self.settings.iter().rev().find(|s| s.key == key)
    }

    pub fn selected(&self) -> Option<(&'static str, Engine)> {
        let mode = self.setting("pdf_mode")?;
        Some(command_of(&mode.value))
    }

    pub fn commands(&self) -> Vec<(&'static str, Option<&Setting>)> {
        match self.selected() {
            Some((name, _)) => vec![(name, self.setting(name))],
            None => COMMANDS.iter().map(|(name, _)| (*name, self.setting(name))).collect(),
        }
    }

    pub fn shell_escape(&self, name: &str) -> Option<u32> {
        let allows = |setting: &Setting| setting.value.split_whitespace().any(|word| SHELL_ESCAPE.contains(&word));
        if let Some(setting) = self.setting(name).filter(|s| allows(s)) {
            return Some(setting.line);
        }
        self.tex_cmds.as_ref().filter(|s| allows(s)).map(|s| s.line)
    }

    pub fn place(&self) -> (&Path, u32) {
        (&self.path, 1)
    }
}

/// The statements of a Perl file with their first lines: one may run over several lines, and what `if` or `unless`
/// behind it decides is left out, as nothing here asks the machine it runs on.
pub fn perl_statements(text: &str) -> Vec<(String, u32)> {
    let (mut out, mut pod) = (Vec::new(), false);
    let (mut open, mut first) = (String::new(), 1);
    for (raw, line) in text.lines().zip(1u32..).take_while(|(l, _)| !matches!(l.trim_end(), "__END__" | "__DATA__")) {
        let mark = raw.strip_prefix('=').filter(|l| l.starts_with(|c: char| c.is_ascii_alphabetic()));
        let inside = pod || mark.is_some();
        pod = inside && !mark.is_some_and(|m| m.starts_with("cut"));
        let code = if inside { "" } else { perl_code(raw).trim() };
        if open.is_empty() {
            first = line;
        } else if !code.is_empty() {
            open.push(' ');
        }
        open.push_str(code);
        // a quote left open is more than this reader knows: its line stands alone
        let odd = ['\'', '"'].iter().any(|q| code.matches(*q).count() % 2 == 1);
        if odd || open.ends_with([';', '{', '}']) || open.len() > MOST_OF_A_STATEMENT {
            out.extend(statements(&std::mem::take(&mut open)).into_iter().map(|s| (s.to_string(), first)));
        }
    }
    out.extend(statements(&open).into_iter().map(|s| (s.to_string(), first)));
    out.retain(|(s, _)| !decided_later(s));
    out
}

const MOST_OF_A_STATEMENT: usize = 1 << 14;

fn decided_later(statement: &str) -> bool {
    let mut quote = None;
    statement.char_indices().any(|(at, c)| {
        match quote {
            Some(open) => quote = (c != open).then_some(open),
            None if c == '\'' || c == '"' => quote = Some(c),
            None => {
                return at > 0 && c == ' ' && [" if ", " unless "].iter().any(|word| statement[at..].starts_with(word));
            }
        }
        false
    })
}

pub fn perl_code(line: &str) -> &str {
    let mut quote: Option<char> = None;
    let mut before = ' ';
    for (at, c) in line.char_indices() {
        match (quote, c) {
            (Some(_), _) if before == '\\' => {
                before = ' ';
                continue;
            }
            (None, '\'' | '"') => quote = Some(c),
            (Some(open), _) if c == open => quote = None,
            (None, '#') if before != '$' => return &line[..at],
            _ => {}
        }
        before = c;
    }
    line
}

pub fn statements(line: &str) -> Vec<&str> {
    let (mut quote, mut escaped) = (None, false);
    let (mut open, mut start, mut out) = (Vec::new(), 0, Vec::new());
    for (at, c) in line.char_indices() {
        let before = &line[start..at];
        let ends = match (quote, c) {
            _ if std::mem::take(&mut escaped) => false,
            (_, '\\') => {
                escaped = true;
                false
            }
            (None, '\'' | '"') => {
                quote = Some(c);
                false
            }
            (Some(q), _) => {
                quote = (c != q).then_some(q);
                false
            }
            (None, '{') => {
                let word = |b: &str| b.ends_with(' ') && b.trim_end().ends_with(|c: char| c.is_alphanumeric());
                let block = before.trim_end().ends_with(')') || word(before) || before.trim().is_empty();
                open.push(block);
                block
            }
            (None, '}') => open.pop().unwrap_or(true),
            (None, _) => c == ';',
        };
        if ends {
            out.push(before.trim());
            start = at + c.len_utf8();
        }
    }
    out.push(line[start..].trim());
    out.retain(|s| !s.is_empty());
    out
}

pub fn extension(written: &str) -> String {
    written.trim_start_matches('.').to_string()
}

pub fn perl_value(value: &str) -> String {
    let value = value.trim().trim_end_matches(';').trim();
    value.trim_matches(['"', '\'']).trim().to_string()
}

pub fn call(code: &str, name: &str) -> Option<Vec<String>> {
    let rest = code.strip_prefix(name)?.trim_start();
    let inner = rest.strip_prefix('(')?;
    let inner = &inner[..inner.rfind(')')?];
    Some(inner.split(',').map(perl_value).collect())
}

pub fn read_all(project: &super::build_files::Project) -> impl Iterator<Item = Latexmkrc> + '_ {
    project.files.iter().filter(|file| file.tool == "latexmk").filter_map(|file| Latexmkrc::read(&file.path))
}

pub struct Directive {
    pub line: u32,
    pub rule: String,
    pub options: String,
}

pub fn directives_of(magic: &[crate::plugins::magic::Magic]) -> Vec<Directive> {
    magic
        .iter()
        .filter(|m| m.key == "arara")
        .map(|m| {
            let text = m.value.trim();
            let (rule, options) = match text.split_once(':') {
                Some((rule, options)) => (rule.trim(), options.trim()),
                None => (text, ""),
            };
            Directive { line: m.line as u32, rule: rule.to_string(), options: options.to_string() }
        })
        .collect()
}

impl Directive {
    pub fn engine(&self) -> Option<Engine> {
        Engine::PROGRAMS.iter().find(|(name, _)| *name == self.rule).map(|(_, engine)| engine.family())
    }

    pub fn shell_escape(&self) -> bool {
        let options = self.options.replace(' ', "");
        ["shell:yes", "shell:true", "shell:on"].iter().any(|o| options.contains(o))
    }
}

pub fn requested_shell_escape(
    project: &super::build_files::Project,
    magic: &[crate::plugins::magic::Magic],
) -> Option<crate::project::config::ShellEscape> {
    let latexmk = read_all(project).any(|rc| rc.commands().iter().any(|(name, _)| rc.shell_escape(name).is_some()));
    let arara = directives_of(magic).iter().any(|d| d.engine().is_some() && d.shell_escape());
    (latexmk || arara).then_some(crate::project::config::ShellEscape::Full)
}

#[cfg(test)]
mod broken_input {
    use super::*;

    #[test]
    fn no_build_file_line_is_too_broken() {
        const OWN: [&str; 15] =
            ["$", "=", "'", "\"", "#", ";", "(", ")", "q{", "qw(", ",", ".=", "pdflatex", "out_dir", "%O %S"];
        for text in crate::util::broken(&OWN, 12, 10_000) {
            perl_code(&text);
            statements(&text);
            extension(&text);
            perl_value(&text);
            call(&text, "a");
            call(&text, "");
        }
    }
}
