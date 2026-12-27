//! What satex reads from a `latexmkrc` without running Perl, and the `% arara:` directives of a document.

use std::path::{Path, PathBuf};

use super::config::Engine;

/// One `$name = value;` of a latexmkrc, where it stands.
pub struct Setting {
    pub line: u32,
    pub key: String,
    pub value: String,
}

/// One `add_cus_dep(from, to, must, sub)`.
pub struct CustomDependency {
    pub line: u32,
    pub from: String,
    pub to: String,
}

/// What satex reads from a latexmkrc without running Perl: plain assignments, `set_tex_cmds(…)`
/// and `add_cus_dep(…)`.
pub struct Latexmkrc {
    pub path: PathBuf,
    pub settings: Vec<Setting>,
    /// `set_tex_cmds('…')`: the options every engine command gets.
    pub tex_cmds: Option<Setting>,
    pub dependencies: Vec<CustomDependency>,
}

/// The engine command variables latexmk knows (latexmk(1)), each with the engine it runs.
pub const COMMANDS: [(&str, Engine); 4] =
    [("pdflatex", Engine::PdfTeX), ("lualatex", Engine::LuaTeX), ("xelatex", Engine::XeTeX), ("latex", Engine::PdfTeX)];

/// The variable `$pdf_mode = mode` runs (latexmk(1)), with its engine: DVI modes run `$latex`.
pub fn command_of(mode: &str) -> (&'static str, Engine) {
    let [pdf, lua, xe, dvi] = COMMANDS;
    match mode {
        "1" => pdf,
        "4" => lua,
        "5" => xe,
        _ => dvi,
    }
}

/// The options that let `\write18` through (pdftex(1), `-shell-escape`,
/// `-enable-write18`).
pub const SHELL_ESCAPE: [&str; 4] = ["-shell-escape", "--shell-escape", "-enable-write18", "--enable-write18"];

impl Latexmkrc {
    pub fn read(path: &Path) -> Option<Latexmkrc> {
        let text = crate::project::overlay::read_to_string(path).ok()?;
        let mut rc =
            Latexmkrc { path: path.to_path_buf(), settings: Vec::new(), tex_cmds: None, dependencies: Vec::new() };
        let mut pod = false;
        let lines = text.lines().zip(1u32..).filter(|(line, _)| {
            // `=pod` to `=cut` is documentation (perlpod)
            let mark = line.strip_prefix('=').filter(|l| l.starts_with(|c: char| c.is_ascii_alphabetic()));
            let inside = pod || mark.is_some();
            pod = inside && !mark.is_some_and(|m| m.starts_with("cut"));
            !inside
        });
        for (code, line) in lines.flat_map(|(raw, line)| statements(perl_code(raw)).into_iter().map(move |s| (s, line)))
        {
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

    /// The engine command variable `$pdf_mode` selects, and its engine. `None` when
    /// `$pdf_mode` is not set here, leaving the choice to latexmk's command line.
    pub fn selected(&self) -> Option<(&'static str, Engine)> {
        let mode = self.setting("pdf_mode")?;
        Some(command_of(&mode.value))
    }

    /// The command lines in force for the engines this build may run: the selected one, or
    /// every one the file sets when none is selected.
    pub fn commands(&self) -> Vec<(&'static str, Option<&Setting>)> {
        match self.selected() {
            Some((name, _)) => vec![(name, self.setting(name))],
            None => COMMANDS.iter().map(|(name, _)| (*name, self.setting(name))).collect(),
        }
    }

    /// Whether the command for `name` lets `\write18` through.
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

/// A Perl line without its comment.  A `#` inside a quoted string is text.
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
            // `$#list` is the last index of a list
            (None, '#') if before != '$' => return &line[..at],
            _ => {}
        }
        before = c;
    }
    line
}

/// The statements of a Perl line, without the blocks around them: `if (1) { $x = 0; }` holds `$x = 0`.
pub fn statements(line: &str) -> Vec<&str> {
    let (mut quote, mut escaped) = (None, false);
    // each open brace, whether it is a block's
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
                // `if (…) {`, `else {`, `sub x {`, not `$ENV{` nor `$x = {`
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

/// A file extension as `add_cus_dep` takes it: latexmk drops a leading dot.
pub fn extension(written: &str) -> String {
    written.trim_start_matches('.').to_string()
}

/// The right-hand side of an assignment, without its quotes and `;`.
pub fn perl_value(value: &str) -> String {
    let value = value.trim().trim_end_matches(';').trim();
    value.trim_matches(['"', '\'']).trim().to_string()
}

/// The arguments of `name(…)` on one line, unquoted.
pub fn call(code: &str, name: &str) -> Option<Vec<String>> {
    let rest = code.strip_prefix(name)?.trim_start();
    let inner = rest.strip_prefix('(')?;
    let inner = &inner[..inner.rfind(')')?];
    Some(inner.split(',').map(perl_value).collect())
}

pub fn read_all(project: &super::build_files::Project) -> impl Iterator<Item = Latexmkrc> + '_ {
    project.files.iter().filter(|file| file.tool == "latexmk").filter_map(|file| Latexmkrc::read(&file.path))
}

/// One `% arara:` directive: the rule it runs and its options.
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
    /// The engine an arara rule runs, when it is one of the engine rules (arara manual:
    /// `pdflatex`, `lualatex`, `xelatex`, `latex`).
    pub fn engine(&self) -> Option<Engine> {
        // arara has a rule by the name of each program
        Engine::PROGRAMS.iter().find(|(name, _)| *name == self.rule).map(|(_, engine)| engine.family())
    }

    /// `shell: yes` (or `true`, `on`), as arara's YAML reads it.
    pub fn shell_escape(&self) -> bool {
        let options = self.options.replace(' ', "");
        ["shell:yes", "shell:true", "shell:on"].iter().any(|o| options.contains(o))
    }
}

/// The `\write18` access the build asks for: a latexmkrc engine command with `-shell-escape`,
/// or an arara engine directive with `shell: yes`. `None` when neither says, leaving the default.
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

    /// A latexmkrc is any Perl: what no setting can be read from is passed over.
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
