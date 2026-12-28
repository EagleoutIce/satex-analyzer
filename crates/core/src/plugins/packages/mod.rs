//! Whether the distribution could install a missing file, and by which command. `tlmgr info` and `search --global`
//! reach the network, so nothing runs unless `plugins.packages` is on or an install was asked for.

use crate::util::ends::Ends as _;
use std::path::{Path, PathBuf};

use crate::analysis::facts::LoadStatus;
use crate::analysis::machine::Analysis;
use crate::engine::builtins::{LoadKind, OccKind};
use crate::engine::tex::Span;
use crate::plugins::{Platform, Provider};
use crate::project::config::Config;

/// [`crate::caches::distribution::probed`] keeps no empty answer, so a "no" is cached as this.
const NOTHING: &str = "-";

named_enum! {
    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    pub enum Unasked {
        Disabled => "plugins.packages is off",
        NoManager => "no package manager on this machine",
        Bundled => "this distribution bundles every package",
        NoFileSearch => "MiKTeX cannot be asked which package ships a file",
    }
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Provided {
    By(String),
    Nothing,
    Unasked(Unasked),
}

impl Provided {
    pub fn package(&self) -> Option<&str> {
        match self {
            Provided::By(name) => Some(name),
            _ => None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Installed {
    pub command: Vec<String>,
    pub ok: bool,
    pub status: Option<i32>,
    pub message: String,
}

#[derive(Clone, Debug)]
pub struct Manager {
    pub provider: Provider,
    program: &'static str,
    cache: Option<PathBuf>,
}

impl Manager {
    pub fn enabled(cfg: &Config, provider: Option<Provider>) -> Result<Manager, Unasked> {
        if !cfg.plugins.packages {
            return Err(Unasked::Disabled);
        }
        Manager::requested(cfg, provider)
    }

    pub fn requested(cfg: &Config, provider: Option<Provider>) -> Result<Manager, Unasked> {
        let provider = provider.ok_or(Unasked::NoManager)?;
        if provider == Provider::Tectonic {
            return Err(Unasked::Bundled);
        }
        let program = provider.manager().ok_or(Unasked::NoManager)?;
        if crate::project::paths::which(program).is_err() {
            return Err(Unasked::NoManager);
        }
        let cache = crate::caches::format::enabled_cache_dir(cfg);
        Ok(Manager { provider, program, cache })
    }

    pub fn program(&self) -> &'static str {
        self.program
    }

    pub fn knows(&self, name: &str) -> bool {
        match self.provider {
            Provider::TexLive => {
                let lines = self.ask(&format!("info-{}", slug(name)), &["info".into(), name.into()]);
                lines.iter().any(|line| line.strip_prefix("package:").is_some_and(|rest| rest.trim() == name))
            }
            Provider::MikTeX => {
                let lines = self.ask("list", &["packages".into(), "list".into()]);
                lines.iter().any(|line| line.split_whitespace().any(|field| field == name))
            }
            Provider::Tectonic => false,
        }
    }

    pub fn provides(&self, file: &str) -> Provided {
        match self.provider {
            Provider::TexLive => {
                let pattern = format!("/{file}");
                let lines = self.ask(
                    &format!("provides-{}", slug(file)),
                    &["search".into(), "--global".into(), "--file".into(), pattern],
                );
                match search_result(&lines, file) {
                    Some(package) => Provided::By(package),
                    None => Provided::Nothing,
                }
            }
            Provider::MikTeX => {
                let stem = Path::new(file).file_stem().and_then(|s| s.to_str()).unwrap_or(file);
                if self.knows(stem) { Provided::By(stem.to_string()) } else { Provided::Unasked(Unasked::NoFileSearch) }
            }
            Provider::Tectonic => Provided::Unasked(Unasked::Bundled),
        }
    }

    pub fn install_command(&self, packages: &[String], usermode: bool) -> Vec<String> {
        let mut command = vec![self.program.to_string()];
        match self.provider {
            Provider::TexLive => {
                if usermode {
                    command.push("--usermode".into());
                }
                command.push("install".into());
            }
            Provider::MikTeX => {
                command.push("packages".into());
                command.push("install".into());
            }
            Provider::Tectonic => {}
        }
        command.extend(packages.iter().cloned());
        command
    }

    pub fn elevated(&self, packages: &[String], platform: Platform) -> String {
        let command = shell(&self.install_command(packages, false));
        match platform {
            Platform::Windows => format!("{command} (in a Command Prompt started as administrator)"),
            _ => format!("sudo {command}"),
        }
    }

    pub fn install(&self, packages: &[String], usermode: bool) -> Installed {
        let command = self.install_command(packages, usermode);
        let output = std::process::Command::new(&command[0]).args(&command[1..]).output();
        match output {
            Ok(output) => {
                let mut message = String::from_utf8_lossy(&output.stdout).into_owned();
                message.push_str(&String::from_utf8_lossy(&output.stderr));
                Installed {
                    ok: output.status.success(),
                    status: output.status.code(),
                    message: message.trim().to_string(),
                    command,
                }
            }
            Err(error) => Installed { ok: false, status: None, message: error.to_string(), command },
        }
    }

    fn ask(&self, topic: &str, args: &[String]) -> Vec<String> {
        let program = self.program;
        let answer = crate::caches::distribution::probed(program, topic, self.cache.as_deref(), || {
            let Ok(output) = std::process::Command::new(program).args(args).output() else {
                return Vec::new();
            };
            let Ok(text) = String::from_utf8(output.stdout) else { return Vec::new() };
            let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
            if lines.is_empty() {
                lines.push(NOTHING.to_string());
            }
            lines
        });
        answer.into_iter().filter(|line| line != NOTHING).collect()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Missing {
    pub file: String,
    pub name: String,
    pub span: Span,
}

pub fn file_of(name: &str, kind: LoadKind) -> Option<String> {
    let name = name.trim();
    let file = kind.file(name).filter(|_| !name.is_empty())?;
    Some(if name.is_load_file() { name.to_string() } else { file })
}

fn missing_file_error(text: &str) -> Option<String> {
    const MARKER: &str = "LaTeX Error: File `";
    let rest = &text[text.find(MARKER)? + MARKER.len()..];
    Some(rest[..rest.find("' not found")?].to_string())
}

pub fn unresolved(analysis: &Analysis) -> Vec<Missing> {
    let mut out: Vec<Missing> = Vec::new();
    let mut add = |file: String, name: String, span: Span| {
        if !out.iter().any(|m| m.file == file) {
            out.push(Missing { file, name, span });
        }
    };
    for load in &analysis.facts.loads {
        if load.status != LoadStatus::NotFound {
            continue;
        }
        if let Some(file) = file_of(&load.name, load.kind) {
            add(file, load.name.clone(), load.span);
        }
    }
    for occurrence in analysis.facts.occurrences.iter().filter(|o| o.kind == OccKind::Message) {
        let Some(file) = missing_file_error(&occurrence.key) else { continue };
        let name = file.load_stem().to_string();
        add(file, name, occurrence.span);
    }
    out
}

pub fn lacking(analysis: &Analysis) -> Vec<String> {
    unresolved(analysis).into_iter().map(|missing| missing.file).filter(|file| file.is_load_file()).collect()
}

pub fn installable(analysis: &Analysis, file: &str) -> Option<String> {
    if analysis.distribution.indexed == 0 {
        return None;
    }
    let manager = Manager::enabled(&analysis.settings, analysis.plugins.provider).ok()?;
    manager.provides(file).package().map(str::to_string)
}

pub fn installable_load(analysis: &Analysis, load: &crate::analysis::facts::Load) -> bool {
    load.status == LoadStatus::NotFound
        && file_of(&load.name, load.kind).is_some_and(|file| installable(analysis, &file).is_some())
}

fn slug(name: &str) -> String {
    name.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '.' { c } else { '_' }).collect()
}

/// tex.web § 3.1
fn search_result(lines: &[String], file: &str) -> Option<String> {
    let wanted = format!("/{file}");
    let mut package: Option<&str> = None;
    for line in lines {
        match line.strip_suffix(':') {
            Some(name) if !line.starts_with(char::is_whitespace) && !line.starts_with("tlmgr") => {
                package = Some(name.trim());
            }
            _ => {
                let mut folders = line.trim().split('/').skip(1);
                if line.trim_end().ends_with(&wanted)
                    && !folders.next().is_some_and(|top| top == "doc" || top == "source")
                    && let Some(name) = package
                    && !name.is_empty()
                {
                    return Some(name.to_string());
                }
            }
        }
    }
    None
}

pub fn tree_writable(roots: &[PathBuf]) -> Option<bool> {
    let tree = main_tree(roots)?;
    let probe = tree.join(format!(".satex-write-probe-{}", std::process::id()));
    match std::fs::OpenOptions::new().write(true).create_new(true).open(&probe) {
        Ok(_) => {
            let _ = std::fs::remove_file(&probe);
            Some(true)
        }
        Err(_) => Some(false),
    }
}

fn main_tree(roots: &[PathBuf]) -> Option<&PathBuf> {
    roots
        .iter()
        .find(|root| root.file_name().is_some_and(|name| name == "texmf-dist"))
        .or_else(|| roots.iter().find(|root| root.is_dir()))
}

pub fn shell(command: &[String]) -> String {
    let plain = |c: char| c.is_alphanumeric() || "-_./=:,+@%".contains(c);
    let part = |part: &String| match part.chars().all(plain) && !part.is_empty() {
        true => part.clone(),
        false => {
            let escaped: String =
                part.chars().flat_map(|c| "\"\\$`".contains(c).then_some('\\').into_iter().chain([c])).collect();
            format!("\"{escaped}\"")
        }
    };
    command.iter().map(part).collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_package_out_of_a_search() {
        let lines: Vec<String> = [
            "tlmgr: package repository https://example.org/tlnet (verified)",
            "caption:",
            "\ttexmf-dist/tex/latex/caption/subcaption.sty",
        ]
        .iter()
        .map(|l| l.to_string())
        .collect();
        assert_eq!(search_result(&lines, "subcaption.sty").as_deref(), Some("caption"));
        assert_eq!(search_result(&lines, "caption.sty"), None);
    }

    #[test]
    fn a_file_in_the_documentation_is_not_provided() {
        let lines = |found: &[&str]| found.iter().map(|l| l.to_string()).collect::<Vec<_>>();
        let doc = ["guide:", "\ttexmf-dist/doc/latex/guide/quote.sty", "\ttexmf-dist/source/latex/guide/quote.sty"];
        assert_eq!(search_result(&lines(&doc), "quote.sty"), None);
        let both = [&doc[..], &["quote:", "\ttexmf-dist/tex/latex/quote/quote.sty"]].concat();
        assert_eq!(search_result(&lines(&both), "quote.sty").as_deref(), Some("quote"));
    }

    #[test]
    fn a_shown_command_reaches_the_program_as_meant() {
        let shown = |parts: &[&str]| shell(&parts.iter().map(|p| p.to_string()).collect::<Vec<_>>());
        assert_eq!(shown(&["tlmgr", "install", "caption"]), "tlmgr install caption");
        assert_eq!(shown(&["pdftex", "-jobname=fig 1", "&pdflatex"]), "pdftex \"-jobname=fig 1\" \"&pdflatex\"");
        assert_eq!(shown(&["\"fig 1.tex\"", "a$b"]), "\"\\\"fig 1.tex\\\"\" \"a\\$b\"");
    }

    #[test]
    fn a_leading_component_is_required() {
        let lines: Vec<String> =
            ["mytikz:", "\ttexmf-dist/tex/latex/mytikz/mytikz.sty"].iter().map(|l| l.to_string()).collect();
        assert_eq!(search_result(&lines, "tikz.sty"), None);
    }

    #[test]
    fn names_the_file_each_kind_looks_for() {
        assert_eq!(file_of("subcaption", LoadKind::Package).as_deref(), Some("subcaption.sty"));
        assert_eq!(file_of("scrartcl", LoadKind::Class).as_deref(), Some("scrartcl.cls"));
        assert_eq!(file_of("brandstyler-ru-nl.sty", LoadKind::Package).as_deref(), Some("brandstyler-ru-nl.sty"));
        assert_eq!(file_of("", LoadKind::Package), None);
        assert_eq!(file_of("data", LoadKind::Input), None);
    }

    #[test]
    fn reads_the_name_out_of_the_kernels_error() {
        let text = "LaTeX Error: File `atomicreactions.sty' not found.";
        assert_eq!(missing_file_error(text).as_deref(), Some("atomicreactions.sty"));
        assert_eq!(missing_file_error("Undefined control sequence"), None);
    }

    #[test]
    fn builds_the_install_command() {
        let manager = Manager { provider: Provider::TexLive, program: "tlmgr", cache: None };
        let packages = vec!["caption".to_string()];
        assert_eq!(manager.install_command(&packages, false), ["tlmgr", "install", "caption"]);
        assert_eq!(manager.install_command(&packages, true), ["tlmgr", "--usermode", "install", "caption"]);
        assert_eq!(manager.elevated(&packages, Platform::Linux), "sudo tlmgr install caption");
        let miktex = Manager { provider: Provider::MikTeX, program: "miktex", cache: None };
        assert_eq!(miktex.install_command(&packages, true), ["miktex", "packages", "install", "caption"]);
    }

    #[test]
    fn tectonic_installs_nothing() {
        let mut cfg = Config::default();
        cfg.plugins.packages = true;
        assert_eq!(Manager::requested(&cfg, Some(Provider::Tectonic)).err(), Some(Unasked::Bundled));
        assert_eq!(Manager::requested(&cfg, None).err(), Some(Unasked::NoManager));
    }

    #[test]
    fn nothing_is_asked_while_the_switch_is_off() {
        let cfg = Config::default();
        assert!(!cfg.plugins.packages);
        assert_eq!(Manager::enabled(&cfg, Some(Provider::TexLive)).err(), Some(Unasked::Disabled));
    }

    #[test]
    fn the_installation_tree_is_the_one_an_install_writes_to() {
        let roots = vec![PathBuf::from("/home/me/texmf"), PathBuf::from("/usr/local/texlive/2026/texmf-dist")];
        assert_eq!(main_tree(&roots), Some(&PathBuf::from("/usr/local/texlive/2026/texmf-dist")));
        assert_eq!(main_tree(&[]), None);
    }
}
