//! Build-system configuration files around the document.

use std::path::{Path, PathBuf};

use crate::project::config::Engine;

pub const BUILD_FILES: [(&str, &str); 7] = [
    ("latexmkrc", "latexmk"),
    (".latexmkrc", "latexmk"),
    ("GNUmakefile", "make"),
    ("makefile", "make"),
    ("Makefile", "make"),
    ("Tectonic.toml", "tectonic"),
    ("tectonic.toml", "tectonic"),
];

/// One build-configuration file found beside the document (a `latexmkrc`, a
/// `Makefile`), with the settings [`Project::discover`] could read from it.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct BuildFile {
    #[serde(with = "crate::fixed::leaked")]
    pub tool: crate::fixed::Str,
    pub path: PathBuf,
    pub settings: Vec<(String, String)>,
    /// kpathsea path variables this file sets (`latexmkrc`'s `ensure_path`
    /// and `$ENV{…}`, a Makefile's `export` and inline `VAR=value engine`),
    /// each with the raw value read; see [`crate::project::paths`].
    pub paths: Vec<(String, String)>,
}

/// The build files found around the document ([`BuildFile`]s), which is where
/// satex learns the engine and output format a `latexmk`-driven build would
/// actually use.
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
        let mut files = Vec::new();
        for (name, tool) in BUILD_FILES {
            let path = root.join(name);
            if !path.is_file() {
                continue;
            }
            let mut settings = match tool {
                "latexmk" => latexmk_settings(&path),
                _ => Vec::new(),
            };
            if matches!(tool, "latexmk" | "make")
                && let Some(dir) = std::fs::read_to_string(&path).ok().as_deref().and_then(output_directory_flag)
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
        // The user's own `~/.latexmkrc` (latexmk manual, "Configuration/initialization
        // (rc) files"), read after the project's: a project-level `ensure_path`
        // outranks it, since [`Project::kpse_paths`] takes the first file per tool.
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

    /// `variable`'s value from the project's build files: `latexmkrc`
    /// (`ensure_path`, `$ENV{…}`) outranks the Makefile (`export`, inline
    /// `VAR=value engine`) — the order latexmk itself would set the
    /// environment up in before running the engine command.  `None` when
    /// neither sets it, so the caller falls back to `satex.yaml`.
    pub fn kpse_paths(&self, variable: &str) -> Option<(Vec<String>, crate::project::paths::Source)> {
        for (tool, source) in
            [("latexmk", crate::project::paths::Source::Latexmkrc), ("make", crate::project::paths::Source::Make)]
        {
            let values: Vec<String> = self
                .files
                .iter()
                .filter(|file| file.tool == tool)
                .filter_map(|file| file.paths.iter().find(|(name, _)| name == variable).map(|(_, v)| v.clone()))
                .collect();
            if !values.is_empty() {
                return Some((values, source));
            }
        }
        None
    }

    /// The directory the build writes its output to, as the build files spell it
    /// and where it was read: latexmk's `$aux_dir`, then `$out_dir`, then an
    /// `-output-directory=` flag in a latexmkrc or Makefile.  `$aux_dir` is first
    /// because TeX Live's latexmk passes it as `-output-directory` when set.
    pub fn output_dir(&self) -> Option<(String, crate::project::paths::Source)> {
        self.directory(&["aux_dir", "out_dir", OUTPUT_FLAG])
    }

    /// The directory the build leaves its PDF in, as the build files spell it: latexmk moves the
    /// PDF from `$aux_dir` to `$out_dir`.
    pub fn pdf_dir(&self) -> Option<String> {
        self.directory(&["out_dir", OUTPUT_FLAG]).map(|(dir, _)| dir)
    }

    /// The first of the settings `keys` that names a directory, and where it was read.
    fn directory(&self, keys: &[&str]) -> Option<(String, crate::project::paths::Source)> {
        keys.iter().find_map(|key| {
            self.files.iter().find_map(|file| {
                let (_, value) = file.settings.iter().find(|(name, _)| name == key)?;
                let source = if file.tool == "latexmk" {
                    crate::project::paths::Source::Latexmkrc
                } else {
                    crate::project::paths::Source::Make
                };
                (!value.is_empty()).then(|| (value.clone(), source))
            })
        })
    }

    /// Where a build finds the files the project itself provides, beyond the
    /// document's own directory: l3build's, then each git submodule's
    /// directory (`.gitmodules`), which holds packages the project builds with.
    pub fn search_paths(&self) -> Vec<PathBuf> {
        let mut paths = self.l3build.as_ref().map(|config| config.search_paths()).unwrap_or_default();
        let modules = std::fs::read_to_string(self.root.join(".gitmodules")).unwrap_or_default();
        paths.extend(
            modules
                .lines()
                .filter_map(|line| line.trim().strip_prefix("path")?.trim_start().strip_prefix('='))
                .map(|path| self.root.join(path.trim()))
                .filter(|dir| dir.is_dir()),
        );
        paths
    }

    /// The files a build generates from literate sources before TeX runs,
    /// each with the `.dtx` and docstrip guards it is extracted with.
    pub fn unpacked(&self) -> std::collections::BTreeMap<String, (PathBuf, Vec<String>)> {
        self.l3build.as_ref().map(|config| config.unpacked()).unwrap_or_default()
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
            return self.l3build.as_ref().and_then(|config| config.engine_for(None));
        };
        match mode {
            "4" => Some(Engine::LuaTeX),
            "5" => Some(Engine::XeTeX),
            _ => Some(Engine::PdfTeX),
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

/// latexmk rc is Perl; only plain `$key = value;` can be read without running it.
fn latexmk_settings(path: &Path) -> Vec<(String, String)> {
    let Ok(text) = std::fs::read_to_string(path) else { return Vec::new() };
    let mut out = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        let Some(rest) = line.strip_prefix('$') else { continue };
        let Some((key, value)) = rest.split_once('=') else { continue };
        let key = key.trim();
        if !LATEXMK_KEYS.contains(&key) {
            continue;
        }
        // a literal ends at its quote, a bare value at the statement's `;` or a `#` comment
        let bare = || value.split([';', '#']).next().unwrap_or_default().trim().to_string();
        out.push((key.to_string(), quoted_literal(value).unwrap_or_else(bare)));
    }
    out
}

/// Settings key for an output-directory flag found in a build file's text.
const OUTPUT_FLAG: &str = "output_directory";

/// The value of an `-output-directory=dir`, `--output-directory dir`,
/// `-outdir=dir` or `-auxdir=dir` flag in `text`, quotes stripped.  A value
/// built from a variable (`$(OUT)`) cannot be read without running the build.
fn output_directory_flag(text: &str) -> Option<String> {
    let mut words = text.split_whitespace();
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

/// A `'…'`/`"…"` literal's contents, unquoted; `None` when `text` does not
/// start with a quote.  Perl string concatenation (`'a' . $ENV{…}`) is not
/// evaluated — only the leading literal is read, the same restriction as
/// [`latexmk_settings`].
fn quoted_literal(text: &str) -> Option<String> {
    let text = text.trim();
    let quote = text.chars().next().filter(|c| *c == '\'' || *c == '"')?;
    let rest = &text[1..];
    let end = rest.find(quote)?;
    Some(rest[..end].to_string())
}

/// A Perl string of literals and `getcwd()`/`cwd()` joined by `.`, as a latexmkrc spells a path.
fn perl_string(text: &str, cwd: &Path) -> Option<String> {
    let mut out = String::new();
    let mut rest = text.trim();
    loop {
        if let Some(after) =
            ["Cwd::getcwd()", "getcwd()", "Cwd::cwd()", "cwd()"].iter().find_map(|c| rest.strip_prefix(c))
        {
            out.push_str(&cwd.display().to_string());
            rest = after;
        } else {
            let quote = rest.chars().next().filter(|c| *c == '\'' || *c == '"')?;
            let end = rest[1..].find(quote)? + 1;
            out.push_str(&rest[1..end]);
            rest = &rest[end + 1..];
        }
        match rest.trim_start().strip_prefix('.') {
            Some(after) => rest = after.trim_start(),
            None => return Some(out),
        }
    }
}

fn add_kpse_path(out: &mut Vec<(String, String)>, variable: &str, value: String) {
    if !crate::project::paths::VARIABLES.contains(&variable) || value.is_empty() {
        return;
    }
    match out.iter_mut().find(|(name, _)| name == variable) {
        Some((_, existing)) => {
            existing.push(crate::project::paths::SEPARATOR);
            existing.push_str(&value);
        }
        None => out.push((variable.to_string(), value)),
    }
}

/// The kpathsea path variables a `latexmkrc` sets: `ensure_path('VAR', dir,
/// …)` adds directories to it (latexmk manual, "ensure_path"), and
/// `$ENV{'VAR'} = '…'` sets it outright.  Only a call or assignment on one
/// line is read, the same restriction as [`latexmk_settings`]; its values are
/// literals joined by Perl's `.`, where `getcwd()` is `cwd`, the project
/// directory latexmk runs in.
fn latexmkrc_paths(path: &Path, cwd: &Path) -> Vec<(String, String)> {
    let quoted_literal = |text: &str| perl_string(text, cwd);
    let Ok(text) = std::fs::read_to_string(path) else { return Vec::new() };
    let mut out: Vec<(String, String)> = Vec::new();
    for raw in text.lines() {
        let line = raw.trim();
        if let Some(rest) = line.strip_prefix("$ENV{") {
            let Some((name, tail)) = rest.split_once('}') else { continue };
            let variable = quoted_literal(name).unwrap_or_else(|| name.trim().to_string());
            if let Some(value) = tail.trim_start().strip_prefix('=').and_then(quoted_literal) {
                add_kpse_path(&mut out, &variable, value);
            }
        } else if let Some(rest) = line.strip_prefix("ensure_path") {
            let Some(inner) = rest.trim_start().strip_prefix('(').and_then(|s| s.rsplit_once(')')).map(|(s, _)| s)
            else {
                continue;
            };
            let mut arguments = inner.split(',').map(str::trim);
            let Some(variable) = arguments.next().and_then(quoted_literal) else { continue };
            let dirs: Vec<String> = arguments.filter_map(quoted_literal).collect();
            if !dirs.is_empty() {
                add_kpse_path(&mut out, &variable, dirs.join(&crate::project::paths::SEPARATOR.to_string()));
            }
        }
    }
    out
}

/// The kpathsea path variables a Makefile sets: `export VAR=value`, or the
/// inline `VAR=value pdflatex …` form a recipe line passes to its shell (GNU
/// make manual, "Target-specific Variable Values").  A `$VAR`/`$(VAR)`
/// reference to the variable's own previous value is what the real
/// environment already carries, so only the literal part before it is read.
fn makefile_paths(path: &Path) -> Vec<(String, String)> {
    let Ok(text) = std::fs::read_to_string(path) else { return Vec::new() };
    let mut out = Vec::new();
    for raw in text.lines() {
        // A recipe line starts with a tab; its value ends at the command that follows it,
        // while an assignment's runs to the end of the line and may hold spaces.
        let recipe = raw.starts_with('\t');
        let line = raw.trim();
        let assignment = line.strip_prefix("export ").unwrap_or(line);
        let Some((variable, rest)) = assignment.split_once('=') else { continue };
        let variable = variable.trim();
        if !crate::project::paths::VARIABLES.contains(&variable) {
            continue;
        }
        // `#` opens a comment anywhere on a line (GNU make manual, "Makefile Contents").
        let rest = rest.split('#').next().unwrap_or(rest);
        let value = if recipe { rest.split_whitespace().next().unwrap_or_default() } else { rest.trim() };
        let value =
            value.split('$').next().unwrap_or(value).trim_end_matches(crate::project::paths::SEPARATOR).to_string();
        if !value.is_empty() {
            out.push((variable.to_string(), value));
        }
    }
    out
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

    /// Intuition: Perl ends a statement at `;` and a comment runs to the line's end. Pins a
    /// `$out_dir = 'build'; # comment` read as the directory `build'; # comment`.
    #[test]
    fn a_latexmkrc_value_ends_before_its_comment() {
        let dir = std::env::temp_dir().join(format!("satex-latexmkrc-test-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let rc = dir.join(".latexmkrc");
        std::fs::write(&rc, "$out_dir = 'build'; # where the PDF goes\n$pdf_mode = 1; # pdflatex\n").unwrap();
        let pairs = |v: &[(&str, &str)]| v.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect::<Vec<_>>();
        assert_eq!(latexmk_settings(&rc), pairs(&[("out_dir", "build"), ("pdf_mode", "1")]));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Intuition: a latexmkrc names its bundled packages relative to where latexmk runs,
    /// `getcwd() . '/lib/pkg'`. Pins such a package reported as not installed.
    #[test]
    fn ensure_path_joins_the_working_directory() {
        let sep = crate::project::paths::SEPARATOR;
        let dir = std::env::temp_dir().join(format!("satex-ensure-path-test-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let rc = dir.join(".latexmkrc");
        std::fs::write(&rc, "use Cwd;\nensure_path('TEXINPUTS', getcwd() . '/lib/a', 'lib/b', cwd().\"/c\");\n")
            .unwrap();
        let at = Path::new("/project");
        let want = ["/project/lib/a", "lib/b", "/project/c"].join(&sep.to_string());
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
                ("TEXINPUTS".to_string(), "C:/Program Files/tex".to_string()),
                ("BIBINPUTS".to_string(), "./bib".to_string()),
            ]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
