//! Build-system configuration files around the document.

use std::path::{Path, PathBuf};

use crate::project::config::Engine;

pub const BUILD_FILES: [(&str, &str); 7] = [
    (".latexmkrc", "latexmk"),
    ("latexmkrc", "latexmk"),
    ("GNUmakefile", "make"),
    ("makefile", "make"),
    ("Makefile", "make"),
    ("Tectonic.toml", "tectonic"),
    ("tectonic.toml", "tectonic"),
];

fn source_of(tool: &str) -> crate::project::paths::Source {
    match tool {
        "latexmk" => crate::project::paths::Source::Latexmkrc,
        _ => crate::project::paths::Source::Make,
    }
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct BuildFile {
    #[serde(with = "crate::fixed::leaked")]
    pub tool: crate::fixed::Str,
    pub path: PathBuf,
    pub settings: Vec<(String, String)>,
    pub paths: Vec<(String, String)>,
}

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Project {
    pub root: PathBuf,
    pub files: Vec<BuildFile>,
    pub l3build: Option<crate::plugins::l3build::L3build>,
}

impl Project {
    pub fn discover(root: &Path) -> Project {
        Self::discover_with(root, &crate::project::config::Config::discover(root).l3build)
    }

    pub fn discover_with(root: &Path, l3build: &crate::project::config::L3buildConfig) -> Project {
        let mut files: Vec<BuildFile> = Vec::new();
        for (name, tool) in BUILD_FILES {
            let path = root.join(name);
            if !path.is_file() || files.iter().any(|file| file.tool == tool) {
                continue;
            }
            let mut settings = match tool {
                "latexmk" => latexmk_settings(&path, root),
                _ => Vec::new(),
            };
            if matches!(tool, "latexmk" | "make")
                && let Some(dir) = crate::util::read_to_string(&path).ok().as_deref().and_then(output_directory_flag)
            {
                settings.push((OUTPUT_FLAG.to_string(), dir));
            }
            let paths = match tool {
                "latexmk" => latexmkrc_paths(&path, root),
                "make" => makefile_paths(&path),
                _ => Vec::new(),
            };
            files.push(BuildFile { tool, path, settings, paths });
        }
        // The user's `~/.latexmkrc`, read after the project's: a project's `ensure_path` outranks it,
        // since [`Project::kpse_paths`] takes the first file per tool.
        if let Some(home) = crate::project::paths::home_dir() {
            let global = home.join(".latexmkrc");
            if global.is_file() && !files.iter().any(|f| f.path == global) {
                let paths = latexmkrc_paths(&global, root);
                if !paths.is_empty() {
                    files.push(BuildFile { tool: "latexmk", path: global, settings: Vec::new(), paths });
                }
            }
        }
        let l3build = crate::plugins::l3build::L3build::read(root, l3build);
        if let Some(config) = &l3build {
            files.push(BuildFile {
                tool: "l3build",
                path: config.path.clone(),
                settings: config.settings(),
                paths: Vec::new(),
            });
        }
        Project { root: root.to_path_buf(), files, l3build }
    }

    pub fn places(root: &Path, l3build: &crate::project::config::L3buildConfig) -> Vec<PathBuf> {
        let dir = std::path::absolute(root).unwrap_or_else(|_| root.to_path_buf());
        let above = dir.ancestors().flat_map(|a| l3build.files.iter().map(move |f| a.join(f)));
        let mut places: Vec<PathBuf> = above.filter(|_| l3build.enabled).collect();
        places.extend(BUILD_FILES.iter().map(|(name, _)| root.join(name)));
        places.extend(crate::project::paths::home_dir().map(|home| home.join(".latexmkrc")));
        places
    }

    /// `variable`'s value from the build files: `latexmkrc` (`ensure_path`, `$ENV{…}`) outranks the Makefile
    /// (`export`, inline `VAR=value`), as latexmk sets the environment up. `None` when neither sets it.
    pub fn kpse_paths(&self, variable: &str) -> Option<(Vec<String>, crate::project::paths::Source)> {
        for tool in ["latexmk", "make"] {
            let values: Vec<String> = self
                .files
                .iter()
                .filter(|file| file.tool == tool)
                .filter_map(|file| file.paths.iter().find(|(name, _)| name == variable).map(|(_, v)| v.clone()))
                .collect();
            if !values.is_empty() {
                return Some((values, source_of(tool)));
            }
        }
        None
    }

    pub fn output_dir(&self) -> Option<(String, crate::project::paths::Source)> {
        self.directory(&["aux_dir", "out_dir", OUTPUT_FLAG])
    }

    pub fn pdf_dir(&self) -> Option<String> {
        self.directory(&["out_dir", OUTPUT_FLAG]).map(|(dir, _)| dir)
    }

    fn directory(&self, keys: &[&str]) -> Option<(String, crate::project::paths::Source)> {
        keys.iter()
            .find_map(|key| {
                self.files.iter().find_map(|file| {
                    let (_, value) = file.settings.iter().find(|(name, _)| name == key)?;
                    (!value.is_empty()).then(|| (value.clone(), source_of(file.tool)))
                })
            })
            .filter(|(value, _)| !value.contains(['$', '(']))
    }

    pub fn search_paths(&self) -> Vec<PathBuf> {
        let mut paths = self.l3build.as_ref().map(|config| config.search_paths()).unwrap_or_default();
        let modules = crate::util::read_to_string(self.root.join(".gitmodules")).unwrap_or_default();
        paths.extend(
            modules
                .lines()
                .filter_map(|line| line.trim().strip_prefix("path")?.trim_start().strip_prefix('='))
                .map(|path| self.root.join(path.trim()))
                .filter(|dir| dir.is_dir()),
        );
        paths
    }

    pub fn batches(&self) -> Vec<PathBuf> {
        self.l3build.as_ref().map(|config| config.batches()).unwrap_or_default()
    }

    pub fn setting(&self, key: &str) -> Option<&str> {
        self.files
            .iter()
            .flat_map(|file| file.settings.iter())
            .find(|(name, _)| name == key)
            .map(|(_, value)| value.as_str())
    }

    pub fn engine(&self) -> Option<Engine> {
        let Some(mode) = self.setting("pdf_mode") else {
            let latex = self.setting("latex").and_then(Engine::from_program).filter(|engine| engine.has_ptex());
            return self.l3build.as_ref().and_then(|config| config.engine_for(None)).or(latex);
        };
        let (command, engine) = crate::project::latexmkrc::command_of(mode);
        let named = self.setting(command).filter(|_| !matches!(mode, "4" | "5")).and_then(Engine::from_program);
        Some(named.unwrap_or(engine))
    }

    pub fn describe(&self) -> Vec<String> {
        self.files
            .iter()
            .map(|file| {
                let name = file.path.file_name().and_then(|n| n.to_str()).unwrap_or_default();
                match file.settings.as_slice() {
                    [] => format!("{name} ({})", file.tool),
                    settings => format!(
                        "{name} ({}: {})",
                        file.tool,
                        settings.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join(", ")
                    ),
                }
            })
            .collect()
    }
}

const LATEXMK_KEYS: [&str; 9] =
    ["biber", "makeindex", "pdf_mode", "pdflatex", "lualatex", "xelatex", "latex", "out_dir", "aux_dir"];

fn set(out: &mut Vec<(String, String)>, name: &str, value: String) {
    match out.iter_mut().find(|(known, _)| known == name) {
        Some((_, old)) => *old = value,
        None => out.push((name.to_string(), value)),
    }
}

fn value_of<'a>(set: &'a [(String, String)], name: &str) -> &'a str {
    set.iter().find(|(known, _)| known == name).map_or("", |(_, value)| value)
}

fn latexmk_settings(path: &Path, cwd: &Path) -> Vec<(String, String)> {
    let Ok(text) = crate::util::read_to_string(path) else { return Vec::new() };
    let mut out = Vec::new();
    for (line, _) in &crate::project::latexmkrc::perl_statements(&text) {
        let Some(rest) = line.strip_prefix('$') else { continue };
        let Some((key, value)) = rest.split_once('=') else { continue };
        let key = key.trim();
        if !LATEXMK_KEYS.contains(&key) {
            continue;
        }
        let bare = || value.trim().to_string();
        set(&mut out, key, perl_string(value, cwd, ("", "")).unwrap_or_else(bare));
    }
    out
}

const OUTPUT_FLAG: &str = "output_directory";

fn uncommented(line: &str) -> &str {
    line.split('#').next().unwrap_or(line)
}

fn output_directory_flag(text: &str) -> Option<String> {
    let mut words = text.lines().flat_map(|line| uncommented(line).split_whitespace());
    while let Some(word) = words.next() {
        let Some(flag) = word.strip_prefix("--").or_else(|| word.strip_prefix('-')) else { continue };
        let (name, inline) = match flag.split_once('=') {
            Some((name, value)) => (name, Some(value)),
            None => (flag, None),
        };
        if !matches!(name, "output-directory" | "outdir" | "auxdir") {
            continue;
        }
        let value = inline.or_else(|| words.clone().next())?;
        let value = value.trim_matches(['"', '\'', ';', ')']);
        if !value.is_empty() && !value.contains('$') {
            return Some(value.to_string());
        }
    }
    None
}

/// A Perl string of literals, `getcwd()`/`cwd()` and `$ENV{variable}`, which is `old` so far, joined by `.`, with
/// `||` and `//` for a default and parentheses, as a latexmkrc spells a path. `None` for any other.
fn perl_string(text: &str, cwd: &Path, (variable, old): (&str, &str)) -> Option<String> {
    let own = ["", "'", "\""].map(|quote| format!("$ENV{{{quote}{variable}{quote}}}"));
    let mut rest = text.trim();
    perl_or(&mut rest, &cwd.display().to_string(), &own, old)
}

fn perl_or(rest: &mut &str, cwd: &str, own: &[String], old: &str) -> Option<String> {
    let mut out = String::new();
    loop {
        let value = perl_joined(rest, cwd, own, old);
        // the default is read only where nothing stands before it
        if out.is_empty() {
            out = value?;
        }
        match rest.strip_prefix("||").or_else(|| rest.strip_prefix("//")) {
            Some(after) => *rest = after.trim_start(),
            None => return Some(out),
        }
    }
}

fn perl_joined(rest: &mut &str, cwd: &str, own: &[String], old: &str) -> Option<String> {
    let mut out = String::new();
    loop {
        if let Some(after) =
            ["Cwd::getcwd()", "getcwd()", "Cwd::cwd()", "cwd()"].iter().find_map(|c| rest.strip_prefix(c))
        {
            out.push_str(cwd);
            *rest = after;
        } else if let Some(after) = own.iter().find_map(|own| rest.strip_prefix(own.as_str())) {
            out.push_str(old);
            *rest = after;
        } else if let Some(after) = rest.strip_prefix('(') {
            *rest = after.trim_start();
            out.push_str(&perl_or(rest, cwd, own, old)?);
            *rest = rest.strip_prefix(')')?;
        } else {
            let quote = rest.chars().next().filter(|c| *c == '\'' || *c == '"')?;
            let end = rest[1..].find(quote)? + 1;
            let interpolated = own.iter().filter(|_| quote == '"');
            out.push_str(&interpolated.fold(rest[1..end].to_string(), |text, own| text.replace(own.as_str(), old)));
            *rest = &rest[end + 1..];
        }
        *rest = rest.trim_start();
        match rest.strip_prefix('.') {
            Some(after) => *rest = after.trim_start(),
            None => return Some(out),
        }
    }
}

fn tracked(variable: &str) -> bool {
    crate::project::paths::VARIABLES.contains(&variable)
}

fn unquoted(text: &str) -> &str {
    text.trim().trim_matches(['\'', '"'])
}

fn latexmkrc_paths(path: &Path, cwd: &Path) -> Vec<(String, String)> {
    let Ok(text) = crate::util::read_to_string(path) else { return Vec::new() };
    let mut out: Vec<(String, String)> = Vec::new();
    for (line, _) in &crate::project::latexmkrc::perl_statements(&text) {
        if let Some(rest) = line.strip_prefix("$ENV{") {
            let Some((name, tail)) = rest.split_once('}') else { continue };
            let variable = unquoted(name);
            let (tail, old) = (tail.trim_start(), value_of(&out, variable));
            let read = |value: &str| perl_string(value, cwd, (variable, old));
            let value = match tail.strip_prefix(".=") {
                Some(more) => read(more).map(|more| format!("{old}{more}")),
                None => tail.strip_prefix('=').and_then(read),
            };
            if let Some(value) = value.filter(|value| tracked(variable) && !value.is_empty()) {
                set(&mut out, variable, value);
            }
        } else if let Some(rest) = line.strip_prefix("ensure_path") {
            let Some(inner) = rest.trim_start().strip_prefix('(').and_then(|s| s.rsplit_once(')')).map(|(s, _)| s)
            else {
                continue;
            };
            let mut arguments = inner.split(',').map(str::trim);
            let variable = arguments.next().map_or("", unquoted);
            let dirs: String = arguments
                .filter_map(|dir| perl_string(dir, cwd, ("", "")))
                .map(|dir| dir + &crate::project::paths::SEPARATOR.to_string())
                .collect();
            if tracked(variable) && !dirs.is_empty() {
                let old = value_of(&out, variable);
                let between = !old.is_empty() && !old.ends_with(crate::project::paths::SEPARATOR);
                let between = if between { crate::project::paths::SEPARATOR.to_string() } else { String::new() };
                let value = format!("{old}{between}{dirs}");
                set(&mut out, variable, value);
            }
        }
    }
    out
}

fn makefile_paths(path: &Path) -> Vec<(String, String)> {
    let Ok(text) = crate::util::read_to_string(path) else { return Vec::new() };
    let literal = |value: &str| {
        let value = value.split('$').next().unwrap_or(value);
        value.trim_matches(['"', '\'', ';']).trim_end_matches(crate::project::paths::SEPARATOR).to_string()
    };
    let (mut inline, mut assigned) = (Vec::new(), Vec::new());
    for raw in text.lines() {
        let line = uncommented(raw).trim();
        if raw.starts_with('\t') {
            for (variable, value) in line.split_whitespace().filter_map(|word| word.split_once('=')) {
                let (variable, value) = (variable.trim_start_matches(['@', '-', '+']), literal(value));
                if tracked(variable) && !value.is_empty() && value_of(&inline, variable).is_empty() {
                    set(&mut inline, variable, value);
                }
            }
            continue;
        }
        let Some((name, value)) = line.strip_prefix("export ").unwrap_or(line).split_once('=') else { continue };
        let variable = name.trim_end_matches([':', '?', '+']).trim();
        let (value, old) = (literal(value.trim()), value_of(&assigned, variable));
        if !tracked(variable) || value.is_empty() || (name.ends_with('?') && !old.is_empty()) {
            continue;
        }
        let value = if name.ends_with('+') && !old.is_empty() { format!("{old} {value}") } else { value };
        set(&mut assigned, variable, value);
    }
    inline.extend(assigned);
    inline
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn latexmkrc_selects_the_engine() {
        let dir = crate::util::TestDir::new("project-test");
        std::fs::write(dir.join("latexmkrc"), "$pdf_mode = 4;\n$lualatex = 'lualatex %O %S';\n").unwrap();
        let project = Project::discover(&dir);
        assert_eq!(project.files.len(), 1);
        assert_eq!(project.files[0].tool, "latexmk");
        assert_eq!(project.engine(), Some(Engine::LuaTeX));
    }

    #[test]
    fn a_latexmkrc_value_ends_before_its_comment() {
        let dir = crate::util::TestDir::new("latexmkrc-test");
        let rc = dir.join(".latexmkrc");
        std::fs::write(&rc, "$out_dir = 'build'; # where the PDF goes\n$pdf_mode = 1; # pdflatex\n").unwrap();
        let pairs = |v: &[(&str, &str)]| v.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect::<Vec<_>>();
        assert_eq!(latexmk_settings(&rc, &dir), pairs(&[("out_dir", "build"), ("pdf_mode", "1")]));
    }

    #[test]
    fn ensure_path_joins_the_working_directory() {
        let sep = crate::project::paths::SEPARATOR;
        let dir = crate::util::TestDir::new("ensure-path-test");
        let rc = dir.join(".latexmkrc");
        std::fs::write(&rc, "use Cwd;\nensure_path('TEXINPUTS', getcwd() . '/lib/a', 'lib/b', cwd().\"/c\");\n")
            .unwrap();
        let at = Path::new("/project");
        let want = ["/project/lib/a", "lib/b", "/project/c", ""].join(&sep.to_string());
        assert_eq!(latexmkrc_paths(&rc, at), vec![("TEXINPUTS".to_string(), want)]);
    }

    #[test]
    fn a_makefile_assignment_keeps_a_path_with_spaces() {
        let sep = crate::project::paths::SEPARATOR;
        let dir = crate::util::TestDir::new("makefile-test");
        let make = dir.join("Makefile");
        std::fs::write(
            &make,
            format!("export TEXINPUTS = C:/Program Files/tex{sep} # note\nall:\n\tBIBINPUTS=./bib{sep} pdflatex x\n"),
        )
        .unwrap();
        let paths = makefile_paths(&make);
        assert_eq!(
            paths,
            vec![
                ("BIBINPUTS".to_string(), "./bib".to_string()),
                ("TEXINPUTS".to_string(), "C:/Program Files/tex".to_string()),
            ]
        );
    }

    fn found(tag: &str, files: &[(&str, &str)]) -> Project {
        let dir = crate::util::TestDir::new(&format!("build-files-{tag}"));
        for (name, text) in files {
            std::fs::write(dir.join(name), text).unwrap();
        }
        let mut project = Project::discover_with(&dir, &crate::project::config::L3buildConfig::default());
        project.files.retain(|f| f.path.starts_with(&dir));
        project
    }

    #[test]
    fn the_settings_are_those_latexmk_runs_with() {
        let p = found("later", &[("latexmkrc", "$pdf_mode = 1;\n$pdf_mode = 4;\n")]);
        assert_eq!(p.engine(), Some(Engine::LuaTeX));
        let p = found("modifier", &[("latexmkrc", "$pdf_mode = 4;\n$pdf_mode = 1 if $^O eq 'MSWin32';\n")]);
        assert_eq!(p.engine(), Some(Engine::LuaTeX));
        let p = found("hidden", &[(".latexmkrc", "$pdf_mode = 4;\n"), ("latexmkrc", "$pdf_mode = 5;\n")]);
        assert_eq!(p.engine(), Some(Engine::LuaTeX));
    }

    #[test]
    fn an_output_folder_is_one_the_file_names() {
        for (i, (name, text, folder)) in [
            ("latexmkrc", "$out_dir = $ENV{'OUT'} || 'build';\n", None),
            ("latexmkrc", "$out_dir = 'out' . $x;\n", None),
            ("latexmkrc", "$out_dir = 'out';\n", Some("out")),
            ("Makefile", "# was: pdflatex -output-directory=old m.tex\nall:\n\tpdflatex m.tex\n", None),
            ("Makefile", "all:\n\tpdflatex -output-directory=out m.tex\n", Some("out")),
        ]
        .into_iter()
        .enumerate()
        {
            let got = found(&format!("out{i}"), &[(name, text)]).output_dir().map(|d| d.0);
            assert_eq!(got.as_deref(), folder, "{text}");
        }
    }

    #[test]
    fn a_path_variable_is_read_as_the_tool_reads_it() {
        let sep = crate::project::paths::SEPARATOR.to_string();
        for (i, (name, text, folders)) in [
            ("latexmkrc", "$ENV{'TEXINPUTS'} = './sty//:' . $ENV{'TEXINPUTS'};\n", "./sty//"),
            ("latexmkrc", "$ENV{TEXINPUTS} = \"./sty:$ENV{TEXINPUTS}\";\n", "./sty"),
            ("latexmkrc", "$ENV{TEXINPUTS} = './a:';\n$ENV{TEXINPUTS} = './b:' . $ENV{TEXINPUTS};\n", "./b ./a"),
            ("latexmkrc", "$ENV{TEXINPUTS} = './a:';\n$ENV{TEXINPUTS} = './b:';\n", "./b"),
            ("latexmkrc", "$ENV{'TEXINPUTS'} = '..:' . ($ENV{'TEXINPUTS'} || '');\n", ".."),
            (
                "latexmkrc",
                "$ENV{TEXINPUTS} = './a:';\n$ENV{TEXINPUTS} = './b:' . ($ENV{TEXINPUTS} // '');\n",
                "./b ./a",
            ),
            ("latexmkrc", "$ENV{TEXINPUTS} = $ENV{TEXINPUTS} || './c:';\n", "./c"),
            ("latexmkrc", "$ENV{TEXINPUTS} = './a:';\n$ENV{TEXINPUTS} .= './b:';\n", "./a ./b"),
            ("latexmkrc", "$pdflatex = 'pdflatex %O %S';ensure_path('TEXINPUTS', './a');\n", "./a"),
            ("latexmkrc", "ensure_path(\n  'TEXINPUTS',\n  './a', # one\n  './b'\n);\n", "./a ./b"),
            ("latexmkrc", "$ENV{TEXINPUTS} = './a:'\n  . './b:';\n", "./a ./b"),
            ("latexmkrc", "$ENV{TEXINPUTS} = './a:';\n__END__\n$ENV{TEXINPUTS} = './b:';\n", "./a"),
            ("latexmkrc", "$x = 'it;\n$ENV{TEXINPUTS} = './a:';\n", "./a"),
            ("Makefile", "export TEXINPUTS := ./sty\n", "./sty"),
            ("Makefile", "export TEXINPUTS ::= ./sty\n", "./sty"),
            ("Makefile", "TEXINPUTS += ./sty\n", "./sty"),
            ("Makefile", "export TEXINPUTS = ./old\nexport TEXINPUTS = ./new\n", "./new"),
            ("Makefile", "export TEXINPUTS = ./old\nexport TEXINPUTS ?= ./new\n", "./old"),
            ("Makefile", "all:\n\tTEXINPUTS=\"./sty\" pdflatex m\n", "./sty"),
            ("Makefile", "all:\n\texport TEXINPUTS=./sty; pdflatex m\n", "./sty"),
            ("Makefile", "all:\n\t@BIBINPUTS=./b TEXINPUTS=./sty: pdflatex m\n", "./sty"),
            (
                "Makefile",
                "export TEXINPUTS = ./old\nall:\n\tTEXINPUTS=./sty pdflatex m\nx:\n\tTEXINPUTS=./x tex x\n",
                "./sty",
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let p = found(&format!("path{i}"), &[(name, &text.replace(":'", &format!("{sep}'")))]);
            let read = p.kpse_paths("TEXINPUTS").map(|(values, _)| values.join(&sep)).unwrap_or_default();
            let read: Vec<&str> = read.split([':', ';']).filter(|e| !e.is_empty()).collect();
            assert_eq!(read, folders.split(' ').collect::<Vec<_>>(), "{text}");
        }
    }
}

#[cfg(test)]
mod broken_input {
    use super::*;

    #[test]
    fn no_build_setting_is_too_broken() {
        const OWN: [&str; 15] = [
            "$",
            "=",
            "'",
            "\"",
            "#",
            ";",
            "(",
            ")",
            "-outdir",
            "--output-directory",
            "$out_dir",
            ".",
            "/",
            "cwd",
            "~",
        ];
        for text in crate::util::broken(&OWN, 12, 10_000) {
            output_directory_flag(&text);
            perl_string(&text, Path::new("/p"), ("", ""));
            perl_string(&text, Path::new("/p"), ("out_dir", "é"));
            unquoted(&text);
            uncommented(&text);
        }
    }
}
