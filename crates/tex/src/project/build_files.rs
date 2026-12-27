//! Build-system configuration files around the document.

use std::path::{Path, PathBuf};

use crate::project::config::Engine;

/// In the order each tool looks for its own: it reads the first that is there.
pub const BUILD_FILES: [(&str, &str); 7] = [
    (".latexmkrc", "latexmk"),
    ("latexmkrc", "latexmk"),
    ("GNUmakefile", "make"),
    ("makefile", "make"),
    ("Makefile", "make"),
    ("Tectonic.toml", "tectonic"),
    ("tectonic.toml", "tectonic"),
];

/// Which source a setting of the build tool `tool` comes from.
fn source_of(tool: &str) -> crate::project::paths::Source {
    match tool {
        "latexmk" => crate::project::paths::Source::Latexmkrc,
        _ => crate::project::paths::Source::Make,
    }
}

/// A build file beside the document (`latexmkrc`, `Makefile`), with the settings [`Project::discover`] could read.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct BuildFile {
    #[serde(with = "crate::fixed::leaked")]
    pub tool: crate::fixed::Str,
    pub path: PathBuf,
    pub settings: Vec<(String, String)>,
    /// kpathsea path variables this file sets (`ensure_path`, `$ENV{…}`, a Makefile's `export` or inline `VAR=value`),
    /// with the raw value read; see [`crate::project::paths`].
    pub paths: Vec<(String, String)>,
}

/// The build files around the document, where satex learns the engine and output format a `latexmk` build uses.
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Project {
    pub root: PathBuf,
    pub files: Vec<BuildFile>,
    /// The `build.lua` of an l3build bundle, evaluated.
    pub l3build: Option<crate::plugins::l3build::L3build>,
}

impl Project {
    pub fn discover(root: &Path) -> Project {
        Self::discover_with(root, &crate::project::config::Config::discover(root).l3build)
    }

    /// [`Self::discover`] under the run's own `l3build` settings.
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

    /// Every file [`Self::discover_with`] may read for `root`, there or not.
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

    /// The directory the build writes its output to, as the build files spell it: latexmk's `$aux_dir`,
    /// then `$out_dir`, then an `-output-directory=` flag. `$aux_dir` is first because TeX Live's latexmk
    /// passes it as `-output-directory` when set.
    pub fn output_dir(&self) -> Option<(String, crate::project::paths::Source)> {
        self.directory(&["aux_dir", "out_dir", OUTPUT_FLAG])
    }

    /// The directory the build leaves its PDF in: latexmk moves it from `$aux_dir` to `$out_dir`.
    pub fn pdf_dir(&self) -> Option<String> {
        self.directory(&["out_dir", OUTPUT_FLAG]).map(|(dir, _)| dir)
    }

    /// The first of the settings `keys` that is set, and where it was read. A folder built from a variable
    /// (`$ENV{'OUT'}`) or a call needs the build run.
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

    /// Where a build finds files the project provides beyond the document's directory: l3build's, then each git submodule's (`.gitmodules`).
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

    /// The batch files a build runs before TeX does: what they write is there to read.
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
            // latexmk's default runs `$latex`, which a Japanese project sets to `platex` or `uplatex`.
            let latex = self.setting("latex").and_then(Engine::from_program).filter(|engine| engine.has_ptex());
            return self.l3build.as_ref().and_then(|config| config.engine_for(None)).or(latex);
        };
        match mode {
            "4" => Some(Engine::LuaTeX),
            "5" => Some(Engine::XeTeX),
            mode => {
                let named = self.setting(Self::latexmk_command(mode)).and_then(Engine::from_program);
                Some(named.unwrap_or(Engine::PdfTeX))
            }
        }
    }

    /// The variable that holds the command `$pdf_mode = mode` runs (latexmk(1)): DVI modes run `$latex`.
    pub fn latexmk_command(mode: &str) -> &'static str {
        match mode {
            "1" => "pdflatex",
            "4" => "lualatex",
            "5" => "xelatex",
            _ => "latex",
        }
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

/// The latexmk settings that change what the run is: the engine selector and
/// the programs it names (latexmk manual, "List of configuration variables").
const LATEXMK_KEYS: [&str; 8] = ["biber", "pdf_mode", "pdflatex", "lualatex", "xelatex", "latex", "out_dir", "aux_dir"];

/// Sets `name` in `out`, in place of an earlier value.
fn set(out: &mut Vec<(String, String)>, name: &str, value: String) {
    match out.iter_mut().find(|(known, _)| known == name) {
        Some((_, old)) => *old = value,
        None => out.push((name.to_string(), value)),
    }
}

/// The value `name` has in `set`, empty for none.
fn value_of<'a>(set: &'a [(String, String)], name: &str) -> &'a str {
    set.iter().find(|(known, _)| known == name).map_or("", |(_, value)| value)
}

/// latexmk rc is Perl; only plain `$key = value;` can be read without running it. A value that is no string of
/// literals ([`perl_string`]) stays as it is written.
fn latexmk_settings(path: &Path, cwd: &Path) -> Vec<(String, String)> {
    let Ok(text) = crate::util::read_to_string(path) else { return Vec::new() };
    let mut out = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        let Some(rest) = line.strip_prefix('$') else { continue };
        let Some((key, value)) = rest.split_once('=') else { continue };
        let key = key.trim();
        if !LATEXMK_KEYS.contains(&key) {
            continue;
        }
        // a bare value ends at the statement's `;` or a `#` comment
        let bare = || value.split([';', '#']).next().unwrap_or_default().trim().to_string();
        set(&mut out, key, perl_string(value, cwd, ("", "")).unwrap_or_else(bare));
    }
    out
}

/// Settings key for an output-directory flag found in a build file's text.
const OUTPUT_FLAG: &str = "output_directory";

/// `line` without its comment, which `#` opens in a Makefile (GNU make manual, "Makefile Contents") as in Perl.
fn uncommented(line: &str) -> &str {
    line.split('#').next().unwrap_or(line)
}

/// The value of an `-output-directory=dir`, `--output-directory dir`, `-outdir=dir` or `-auxdir=dir` flag
/// in `text`, quotes stripped. A value built from a variable (`$(OUT)`) needs the build run.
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

/// A Perl string of literals, `getcwd()`/`cwd()` and `$ENV{variable}`, which is `old` so far, joined by `.`, as a
/// latexmkrc spells a path. `None` for any other.
fn perl_string(text: &str, cwd: &Path, (variable, old): (&str, &str)) -> Option<String> {
    let own = ["", "'", "\""].map(|quote| format!("$ENV{{{quote}{variable}{quote}}}"));
    let mut out = String::new();
    let mut rest = text.trim();
    loop {
        if let Some(after) =
            ["Cwd::getcwd()", "getcwd()", "Cwd::cwd()", "cwd()"].iter().find_map(|c| rest.strip_prefix(c))
        {
            out.push_str(&cwd.display().to_string());
            rest = after;
        } else if let Some(after) = own.iter().find_map(|own| rest.strip_prefix(own.as_str())) {
            out.push_str(old);
            rest = after;
        } else {
            let quote = rest.chars().next().filter(|c| *c == '\'' || *c == '"')?;
            let end = rest[1..].find(quote)? + 1;
            let interpolated = own.iter().filter(|_| quote == '"');
            out.push_str(&interpolated.fold(rest[1..end].to_string(), |text, own| text.replace(own.as_str(), old)));
            rest = &rest[end + 1..];
        }
        match rest.trim_start().strip_prefix('.') {
            Some(after) => rest = after.trim_start(),
            None => return Some(out),
        }
    }
}

/// Whether `variable` is a kpathsea path satex follows.
fn tracked(variable: &str) -> bool {
    crate::project::paths::VARIABLES.contains(&variable)
}

fn unquoted(text: &str) -> &str {
    text.trim().trim_matches(['\'', '"'])
}

/// The kpathsea path variables a `latexmkrc` sets: `ensure_path('VAR', dir, …)` adds directories,
/// and `$ENV{'VAR'} = '…'` sets it outright. Only a call or assignment on one line is read, as in [`latexmk_settings`].
/// Values are literals joined by Perl's `.`; `getcwd()` and `cwd()` name the project directory latexmk runs in.
fn latexmkrc_paths(path: &Path, cwd: &Path) -> Vec<(String, String)> {
    let Ok(text) = crate::util::read_to_string(path) else { return Vec::new() };
    let mut out: Vec<(String, String)> = Vec::new();
    for raw in text.lines() {
        let line = raw.trim();
        if let Some(rest) = line.strip_prefix("$ENV{") {
            let Some((name, tail)) = rest.split_once('}') else { continue };
            let variable = unquoted(name);
            let value = tail.trim_start().strip_prefix('=');
            let value = value.and_then(|value| perl_string(value, cwd, (variable, value_of(&out, variable))));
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
            // each before what is there, as latexmk joins them: TeX's own folders stay in the path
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

/// The kpathsea path variables a Makefile sets: `export VAR=value`, the last one, or the inline
/// `VAR=value pdflatex …` a recipe line passes to its shell, which comes first and of which the first recipe's
/// counts. A `$VAR`/`$(VAR)` reference to the variable's own previous value is already in the real environment, so
/// only the literal part before it is read.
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
                // make takes `@`, `-` and `+` before a command for itself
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
        let dir = std::env::temp_dir().join(format!("satex-project-test-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        std::fs::write(dir.join("latexmkrc"), "$pdf_mode = 4;\n$lualatex = 'lualatex %O %S';\n").unwrap();
        let project = Project::discover(&dir);
        assert_eq!(project.files.len(), 1);
        assert_eq!(project.files[0].tool, "latexmk");
        assert_eq!(project.engine(), Some(Engine::LuaTeX));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Perl ends a statement at `;`, and a comment runs to the line's end.
    /// Pins `$out_dir = 'build'; # comment` read as the directory `build'; # comment`.
    #[test]
    fn a_latexmkrc_value_ends_before_its_comment() {
        let dir = std::env::temp_dir().join(format!("satex-latexmkrc-test-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let rc = dir.join(".latexmkrc");
        std::fs::write(&rc, "$out_dir = 'build'; # where the PDF goes\n$pdf_mode = 1; # pdflatex\n").unwrap();
        let pairs = |v: &[(&str, &str)]| v.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect::<Vec<_>>();
        assert_eq!(latexmk_settings(&rc, &dir), pairs(&[("out_dir", "build"), ("pdf_mode", "1")]));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A latexmkrc names its bundled packages relative to where latexmk runs (`getcwd() . '/lib/pkg'`).
    /// Pins such a package reported as not installed, and a build that found it but no longer the document: the folders
    /// took the place of TeX's own.
    #[test]
    fn ensure_path_joins_the_working_directory() {
        let sep = crate::project::paths::SEPARATOR;
        let dir = std::env::temp_dir().join(format!("satex-ensure-path-test-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let rc = dir.join(".latexmkrc");
        std::fs::write(&rc, "use Cwd;\nensure_path('TEXINPUTS', getcwd() . '/lib/a', 'lib/b', cwd().\"/c\");\n")
            .unwrap();
        let at = Path::new("/project");
        let want = ["/project/lib/a", "lib/b", "/project/c", ""].join(&sep.to_string());
        assert_eq!(latexmkrc_paths(&rc, at), vec![("TEXINPUTS".to_string(), want)]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_makefile_assignment_keeps_a_path_with_spaces() {
        let sep = crate::project::paths::SEPARATOR;
        let dir = std::env::temp_dir().join(format!("satex-makefile-test-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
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
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The project found in a fresh folder holding `files`, without the user's own `~/.latexmkrc`.
    fn found(tag: &str, files: &[(&str, &str)]) -> Project {
        let dir = std::env::temp_dir().join(format!("satex-build-files-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for (name, text) in files {
            std::fs::write(dir.join(name), text).unwrap();
        }
        let mut project = Project::discover_with(&dir, &crate::project::config::L3buildConfig::default());
        project.files.retain(|f| f.path.starts_with(&dir));
        let _ = std::fs::remove_dir_all(&dir);
        project
    }

    /// Pins the first of two assignments taken for the one in force, and a file latexmk passes over read.
    #[test]
    fn the_settings_are_those_latexmk_runs_with() {
        let p = found("later", &[("latexmkrc", "$pdf_mode = 1;\n$pdf_mode = 4;\n")]);
        assert_eq!(p.engine(), Some(Engine::LuaTeX));
        let p = found("hidden", &[(".latexmkrc", "$pdf_mode = 4;\n"), ("latexmkrc", "$pdf_mode = 5;\n")]);
        assert_eq!(p.engine(), Some(Engine::LuaTeX));
    }

    /// Pins a folder named `$ENV{'OUT'} || 'build'`, and one from a flag in a comment.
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

    /// A path variable is read as Perl, make and the shell assign it. Pins `'./sty//:' . $ENV{'TEXINPUTS'}`, `:=`,
    /// a quoted value and `export …;` in a recipe, whose packages were reported as not installed.
    #[test]
    fn a_path_variable_is_read_as_the_tool_reads_it() {
        let sep = crate::project::paths::SEPARATOR.to_string();
        for (i, (name, text, folders)) in [
            ("latexmkrc", "$ENV{'TEXINPUTS'} = './sty//:' . $ENV{'TEXINPUTS'};\n", "./sty//"),
            ("latexmkrc", "$ENV{TEXINPUTS} = \"./sty:$ENV{TEXINPUTS}\";\n", "./sty"),
            ("latexmkrc", "$ENV{TEXINPUTS} = './a:';\n$ENV{TEXINPUTS} = './b:' . $ENV{TEXINPUTS};\n", "./b ./a"),
            ("latexmkrc", "$ENV{TEXINPUTS} = './a:';\n$ENV{TEXINPUTS} = './b:';\n", "./b"),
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

    /// A Makefile or latexmkrc line of any shape names a folder or nothing.
    #[test]
    fn no_build_setting_is_too_broken() {
        const OWN: [&str; 18] = [
            "$",
            "=",
            "'",
            "\"",
            "\\",
            "#",
            ";",
            "(",
            ")",
            "{",
            "}",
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
