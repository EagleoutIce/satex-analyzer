//! Provider, platform, engine and output: plugins, detected by default and overridden in `satex.yaml`.

pub mod bib;
pub mod build;
pub mod class;
pub mod depp;
pub mod discovery;
pub mod docs;
pub mod l3build;
pub mod links;
pub mod lua;
pub mod magic;
pub mod memoize;
pub mod output;
pub mod pdf;
pub mod platform;
pub mod preload;
pub mod provider;
pub mod tool;

pub const AUGMENTED: &[&str] = &["siunitx"];

pub use crate::engine::Kernel;
pub use discovery::Discovery;
pub use output::Output;
pub use platform::Platform;
pub use preload::Preload;
pub use provider::Provider;

use crate::project::build_files::Project;
use crate::project::config::{Config, Engine};

named_enum! {
    #[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
    pub enum Kind {
        Provider => "provider",
        Platform => "platform",
        Engine => "engine",
        Kernel => "kernel",
        Output => "output",
        BuildSystem => "build system",
        Tool => "tools",
        Magic => "magic comments",
        Format => "output format",
        Preload => "preloaded format",
        Depp => "TeX Live packages",
    }
}

impl Kernel {
    pub fn is_experimental(self) -> bool {
        self == Kernel::Context
    }

    pub fn source(self) -> Option<&'static str> {
        match self {
            Kernel::Latex => Some("latex.ltx"),
            Kernel::Plain => Some("plain.tex"),
            Kernel::Amstex => Some("amstex.ini"),
            Kernel::Context | Kernel::None => None,
        }
    }

    pub fn driver(self, engine: Engine) -> Option<&'static str> {
        match self {
            Kernel::Latex => engine.props().format.latex_ini,
            Kernel::Plain => engine.props().format.plain_ini,
            Kernel::Amstex | Kernel::Context | Kernel::None => None,
        }
    }

    pub fn is_plain_family(self) -> bool {
        matches!(self, Kernel::Plain | Kernel::Amstex)
    }

    pub fn detect(source: &str) -> Option<Kernel> {
        if Self::opening(source).is_some_and(|name| name != LATEX_OPENING) {
            return Some(Kernel::Context);
        }
        // AMS-TeX is loaded by `\input amstex`, also in a file that opens with `\documentstyle{amsppt}`, which no LaTeX does.
        if code_words(source)
            .iter()
            .any(|&(w, rest)| w == "input" && input_name(rest).trim_end_matches(".tex") == "amstex")
        {
            return Some(Kernel::Amstex);
        }
        let words = code_words(source);
        if words.iter().any(|(w, rest)| {
            // a package or class says so itself, whatever its code calls: article.cls uses `\end` without a brace
            matches!(*w, "documentclass" | "documentstyle" | "ProvidesPackage" | "ProvidesClass")
                || *w == "NeedsTeXFormat" && rest.trim_start().starts_with("{LaTeX")
                || *w == "begin" && rest.trim_start().starts_with("{document}")
        }) {
            return Some(Kernel::Latex);
        }
        let plain = words.iter().any(|&(w, rest)| match w {
            "bye" => true,
            "end" => !rest.trim_start().starts_with('{'),
            "input" => matches!(input_name(rest).trim_end_matches(".tex"), "plain" | "eplain" | "texinfo"),
            _ => false,
        });
        plain.then_some(Kernel::Plain)
    }

    pub fn detect_job(source: &str, base: &std::path::Path) -> Option<Kernel> {
        Self::look_up_job(source, base).0
    }

    pub fn look_up_job(source: &str, base: &std::path::Path) -> (Option<Kernel>, bool) {
        const FILES: usize = 32;
        let mut seen = std::collections::HashSet::new();
        let mut todo = vec![source.to_string()];
        let mut built = false;
        while let Some(text) = todo.pop() {
            if let Some(kernel) = Self::detect(&text) {
                return (Some(kernel), built);
            }
            let words = code_words(&text);
            built |= words.iter().any(|&(w, rest)| w == "csname" || w == "input" && input_name(rest).is_empty());
            let named = words.into_iter().filter(|(w, _)| *w == "input").map(|(_, rest)| input_name(rest));
            for name in named.filter(|n| !n.is_empty()).collect::<Vec<_>>().into_iter().rev() {
                let path = base.join(name);
                let there = crate::project::overlay::is_file;
                let path = if there(&path) { path } else { path.with_extension("tex") };
                if seen.len() < FILES && there(&path) && seen.insert(path.clone()) {
                    todo.extend(crate::project::overlay::read_to_string(&path).ok());
                }
            }
        }
        (None, built)
    }

    fn opening(source: &str) -> Option<&str> {
        source.lines().find_map(|line| {
            let name = line.trim_start().strip_prefix('\\')?;
            let name = &name[..name.find(|c: char| !c.is_ascii_alphabetic()).unwrap_or(name.len())];
            (name == LATEX_OPENING || CONTEXT_OPENINGS.contains(&name)).then_some(name)
        })
    }

    pub fn is_context_document(source: &str) -> bool {
        match Self::opening(source) {
            Some("starttext" | "startproduct") => true,
            Some("usemodule") => source.contains("\\starttext"),
            _ => false,
        }
    }
}

const LATEX_OPENING: &str = "documentclass";

fn input_name(rest: &str) -> &str {
    let arg = rest.trim_start().trim_start_matches('{');
    &arg[..arg.find(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '/'))).unwrap_or(arg.len())]
}

pub const BY_COMMANDS: &str = "the commands it uses";

pub fn code_words(source: &str) -> Vec<(&str, &str)> {
    let mut out = Vec::new();
    for line in source.lines() {
        let mut at = 0;
        while let Some(k) = line[at..].find(['\\', '%']).map(|k| at + k) {
            if line.as_bytes()[k] == b'%' {
                break;
            }
            let rest = &line[k + 1..];
            let n = rest.find(|c: char| !c.is_ascii_alphabetic()).unwrap_or(rest.len());
            at = k + 1 + n.max(rest.chars().next().map_or(0, char::len_utf8));
            if &rest[..n] == "verb" {
                let body = rest[n..].strip_prefix('*').unwrap_or(&rest[n..]);
                let Some(delim) = body.chars().next() else { break };
                let Some(end) = body[delim.len_utf8()..].find(delim) else { break };
                at = line.len() - body.len() + 2 * delim.len_utf8() + end;
            } else if n > 0 {
                out.push((&rest[..n], &rest[n..]));
            }
        }
    }
    out
}
const CONTEXT_OPENINGS: [&str; 6] =
    ["starttext", "startproduct", "startproject", "startcomponent", "startenvironment", "usemodule"];

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Plugins {
    pub provider: Option<Provider>,
    pub provider_version: Option<String>,
    pub platform: Platform,
    pub output: Output,
    pub engine: Engine,
    named: Engine,
    made: Option<Engine>,
    pub kernel: Kernel,
    pub program: String,
    pub build: Vec<String>,
    pub tools: Vec<tool::Tool>,
    pub magic: Vec<magic::Magic>,
    pub preload: Option<Preload>,
    pub depp: Option<depp::Depp>,
    pub discovery: Discovery,
    #[serde(with = "crate::fixed::leaked_pairs")]
    pub sources: Vec<(Kind, crate::fixed::Str)>,
    shell_escape: crate::project::config::ShellEscape,
    #[serde(skip)]
    asked: std::cell::RefCell<std::collections::BTreeSet<&'static str>>,
}

pub const SHELL_ESCAPE: &str = "shell_escape";

impl Plugins {
    pub fn resolve(cfg: &Config, project: &Project) -> Plugins {
        let mut sources = Vec::new();
        let mut note = |kind, how| sources.push((kind, how));

        let (provider, provider_version) = match cfg.provider {
            Some(provider) => {
                note(Kind::Provider, "configured");
                (Some(provider), None)
            }
            None => {
                let detected = cfg.texmf.kpsewhich.then(Provider::detect).flatten();
                note(Kind::Provider, if detected.is_some() { "detected" } else { "none found" });
                let version = detected.and_then(|p| p.version(cfg));
                (detected, version)
            }
        };

        let platform = match cfg.platform {
            Some(platform) => {
                note(Kind::Platform, "configured");
                platform
            }
            None => {
                note(Kind::Platform, "this machine");
                Platform::current()
            }
        };

        let engine = match cfg.engine {
            Some(engine) => {
                note(Kind::Engine, "configured");
                engine
            }
            None => match project.engine() {
                Some(engine) => {
                    note(Kind::Engine, "build configuration");
                    engine
                }
                None if provider == Some(Provider::Tectonic) => {
                    note(Kind::Engine, "provider");
                    Engine::XeTeX
                }
                None => {
                    note(Kind::Engine, "default");
                    Engine::DEFAULT
                }
            },
        };

        let output = match cfg.output {
            Some(output) => {
                note(Kind::Output, "configured");
                output
            }
            None => match project.setting("pdf_mode").and_then(Output::from_pdf_mode) {
                Some(output) => {
                    note(Kind::Output, "build configuration");
                    output
                }
                None => {
                    note(Kind::Output, "engine");
                    if engine.props().dvi { Output::Dvi } else { Output::Pdf }
                }
            },
        };

        let command = match engine.has_ptex() {
            true => crate::project::latexmkrc::command_of(project.setting("pdf_mode").unwrap_or_default()).0,
            false => engine.program(),
        };
        let program = project
            .setting(command)
            .and_then(Engine::named)
            .map_or(engine.program(), |(program, _)| program)
            .to_string();
        let build = project.describe();
        if !build.is_empty() {
            note(Kind::BuildSystem, "found beside the document");
        }
        let kernel = match cfg.kernel {
            Some(kernel) => {
                note(Kind::Kernel, "configured");
                kernel
            }
            None => {
                note(Kind::Kernel, "default");
                Kernel::Latex
            }
        };
        Plugins {
            provider,
            provider_version,
            platform,
            output,
            engine: engine.family(),
            named: engine,
            made: None,
            kernel,
            program,
            build,
            tools: Vec::new(),
            magic: Vec::new(),
            preload: None,
            depp: None,
            discovery: Discovery::default(),
            sources,
            shell_escape: cfg.shell_escape.unwrap_or_default(),
            asked: Default::default(),
        }
    }

    pub fn shell_escape(&self) -> crate::project::config::ShellEscape {
        self.ask(SHELL_ESCAPE);
        self.shell_escape
    }

    pub fn ask(&self, name: &'static str) {
        self.asked.borrow_mut().insert(name);
    }

    pub fn take_asked(&self) -> Vec<String> {
        self.asked.take().into_iter().map(String::from).collect()
    }

    pub fn read_shell_escape(&mut self, cfg: &Config, project: &Project) {
        if cfg.shell_escape.is_none()
            && let Some(mode) = crate::project::latexmkrc::requested_shell_escape(project, &self.magic)
        {
            self.shell_escape = mode;
        }
    }

    pub fn sniff_engine(cfg: &Config, source: &str) -> Engine {
        if let Some(engine) = cfg.engine {
            return engine;
        }
        magic::value(&magic::scan_with(source, &cfg.magic), "TeX program").and_then(Engine::from_program).unwrap_or(
            match Kernel::detect(source) {
                Some(Kernel::Context) => Engine::LuaTeX,
                _ => Engine::DEFAULT,
            },
        )
    }

    fn decide(&mut self, kind: Kind, how: &'static str) {
        self.sources.retain(|(k, _)| *k != kind);
        self.sources.push((kind, how));
    }

    pub fn read_magic(&mut self, source: &str, cfg: &magic::MagicConfig) {
        self.magic = magic::scan_with(source, cfg);
        let Some(program) = magic::value(&self.magic, "TeX program").map(str::to_string) else { return };
        if self.sources.contains(&(Kind::Engine, "configured")) {
            return;
        }
        // the name satex knows, never the text: `./pdftex` would name a program of the project
        if let Some((program, engine)) = Engine::named(&program) {
            self.set_engine(engine);
            if Engine::writes_dvi(program) && !self.sources.contains(&(Kind::Output, "configured")) {
                self.output = Output::Dvi;
                self.decide(Kind::Output, "magic comment");
            }
            self.program = program.to_string();
            self.decide(Kind::Engine, "magic comment");
        }
    }

    pub fn read_build(&mut self, cfg: &Config, project: &Project, file: Option<&std::path::Path>) {
        if cfg.engine.is_some() || project.setting("pdf_mode").is_some() {
            return;
        }
        let Some(engine) = project.l3build.as_ref().and_then(|config| config.engine_for(file)) else {
            return;
        };
        self.set_engine(engine);
        self.program = engine.program().to_string();
        self.decide(Kind::Engine, "build configuration");
    }

    pub fn read_kernel(&mut self, cfg: &Config, source: &str, base: &std::path::Path) {
        if cfg.kernel.is_none() {
            self.sniff_kernel(source, base);
        }
        if self.kernel == Kernel::Context && cfg.engine.is_none() {
            self.set_engine(Engine::LuaTeX);
            self.program = Kernel::Context.as_str().to_string();
            self.decide(Kind::Engine, "kernel");
        }
    }

    pub fn read_class(&mut self, source: &str, file: impl FnOnce(&str) -> Option<(std::path::PathBuf, String)>) {
        if self.kernel != Kernel::Latex || self.source(Kind::Engine) != "default" {
            return;
        }
        let Some((name, options)) = class::named(source) else { return };
        let Some((path, text)) = file(&name) else { return };
        let Some((program, engine)) = class::program(&options, &path, &text) else { return };
        self.run_with(program, engine, "document class");
    }

    /// The engine found by running the document under several.
    pub fn take_engine(&mut self, engine: Engine) {
        self.run_with(engine.program(), engine, "found by running the document");
    }

    fn run_with(&mut self, program: &str, engine: Engine, how: &'static str) {
        self.set_engine(engine);
        self.program = program.to_string();
        self.decide(Kind::Engine, how);
        if Engine::writes_dvi(program) && !matches!(self.source(Kind::Output), "configured" | "build configuration") {
            self.output = Output::Dvi;
            self.decide(Kind::Output, how);
        }
    }

    fn set_engine(&mut self, engine: Engine) {
        (self.engine, self.named) = (engine.family(), engine);
    }

    pub fn read_made(&mut self, installation: &crate::caches::distribution::Distribution) {
        self.made = if self.engine.props().format.picks_build {
            crate::caches::programs::format_engine(installation, &self.program)
        } else {
            None
        };
    }

    pub fn build_of_engine(&self) -> Option<Engine> {
        match self.kernel {
            _ if !self.named.props().format.picks_build => Some(self.named),
            Kernel::Latex => self.made,
            Kernel::Context => None,
            _ => Some(self.named),
        }
    }

    pub fn runs_luajit(&self) -> bool {
        self.build_of_engine().is_some_and(|engine| engine.props().lua.as_ref().is_some_and(|lua| lua.jit))
    }

    pub fn format_engine(&self) -> &'static str {
        self.build_of_engine().map_or(self.engine.program(), Engine::as_str)
    }

    fn sniff_kernel(&mut self, source: &str, base: &std::path::Path) {
        let named = magic::value(&self.magic, "TeX program").map(crate::project::config::program_name);
        let started = named.as_deref().and_then(Engine::program_named).map(|program| program.format);
        let (kernel, how) = match started {
            Some(kernel) if kernel != Kernel::Latex => (kernel, "magic comment"),
            _ => match Kernel::detect_job(source, base) {
                Some(kernel) => (kernel, "read from the source"),
                None => return,
            },
        };
        self.kernel = kernel;
        self.decide(Kind::Kernel, how);
    }

    pub fn kernel_assumed(&self) -> bool {
        self.source(Kind::Kernel) == "default"
            && self.preload.is_none()
            && magic::value(&self.magic, "TeX program").is_none()
    }

    pub fn use_plain(&mut self) {
        self.kernel = Kernel::Plain;
        self.decide(Kind::Kernel, BY_COMMANDS);
    }

    pub fn read_preload(
        &mut self,
        source: &str,
        project: &Project,
        base: &std::path::Path,
        configured: Option<&std::path::Path>,
    ) {
        if let Some(path) = configured {
            let name = path.file_stem().and_then(|s| s.to_str()).unwrap_or("format");
            self.preload =
                Some(Preload { name: name.to_string(), how: "configured", source: Some(path.to_path_buf()) });
            return;
        }
        let command = project.setting(self.engine.program()).map(str::to_string);
        self.preload = Preload::detect(source, command.as_deref(), base, &self.discovery);
        // A format dumped from this file holds its preamble: read the file whole, as the format and mylatexformat's skip do.
        if let Some(p) = &mut self.preload
            && p.source
                .as_ref()
                .and_then(|f| crate::project::overlay::read_bytes(f).ok())
                .is_some_and(|b| crate::engine::source::decode(&b) == source)
        {
            p.source = None;
        }
    }

    pub fn read_tools(
        &mut self,
        unread: &[&str],
        written: &[&str],
        asked: &[&str],
        project: &Project,
        cfg: &crate::project::config::Config,
    ) {
        let add = |tool: tool::Tool, tools: &mut Vec<tool::Tool>| {
            if !tools.contains(&tool) {
                tools.push(tool);
            }
        };
        tool::Tool::of_files(written, asked, &mut self.tools);
        for name in unread {
            let backend = || {
                let magic = magic::value(&self.magic, "BIB program").and_then(tool::Tool::bib);
                (*name == "biblatex").then(|| magic.or(tool::Tool::bib(cfg.bib.backend.as_str()))).flatten()
            };
            if let Some(tool) = cfg.load.tools.get(*name).copied().or_else(backend) {
                add(tool, &mut self.tools);
            }
        }
        for file in &project.files {
            for (key, value) in &file.settings {
                for tool in tool::Tool::all() {
                    if key == tool.as_str() || value.contains(tool.as_str()) {
                        add(tool, &mut self.tools);
                    }
                }
            }
        }
        if self.output == Output::PostScript {
            add(tool::Tool::Dvips, &mut self.tools);
            add(tool::Tool::Ps2pdf, &mut self.tools);
        }
    }

    pub fn source(&self, kind: Kind) -> &'static str {
        self.sources.iter().find(|(k, _)| *k == kind).map(|(_, how)| *how).unwrap_or("default")
    }

    pub fn rows(&self) -> Vec<(Kind, String, &'static str)> {
        let source = |kind: Kind| self.source(kind);
        let provider = match (&self.provider, &self.provider_version) {
            (Some(provider), Some(version)) => format!("{} ({version})", provider.as_str()),
            (Some(provider), None) => provider.as_str().to_string(),
            (None, _) => "none".to_string(),
        };
        let mut rows = vec![
            (Kind::Provider, provider, source(Kind::Provider)),
            (Kind::Platform, self.platform.as_str().to_string(), source(Kind::Platform)),
            (Kind::Engine, format!("{} ({} primitives)", self.program, self.format_engine()), source(Kind::Engine)),
            (
                Kind::Kernel,
                match self.kernel.is_experimental() {
                    true => format!("{} (experimental)", self.kernel.as_str()),
                    false => self.kernel.as_str().to_string(),
                },
                source(Kind::Kernel),
            ),
            (Kind::Output, self.output.as_str().to_string(), source(Kind::Output)),
            (
                Kind::BuildSystem,
                if self.build.is_empty() { "none".into() } else { self.build.join(", ") },
                source(Kind::BuildSystem),
            ),
            (
                Kind::Tool,
                if self.tools.is_empty() {
                    "none".into()
                } else {
                    self.tools.iter().map(|t| t.as_str()).collect::<Vec<_>>().join(", ")
                },
                "the files the document writes and asks for",
            ),
            (
                Kind::Preload,
                match &self.preload {
                    Some(preload) => match &preload.source {
                        Some(path) => format!("{} ({})", preload.name, path.display()),
                        None => format!("{} (no source found)", preload.name),
                    },
                    None => "none".into(),
                },
                self.preload.as_ref().map_or("default", |preload| preload.how),
            ),
            (
                Kind::Magic,
                if self.magic.is_empty() {
                    "none".into()
                } else {
                    self.magic.iter().map(|m| format!("{} = {}", m.key, m.value)).collect::<Vec<_>>().join(", ")
                },
                "read from the source",
            ),
        ];
        if let Some(found) = &self.depp {
            let how = if found.loaded.is_some() { "depp is loaded" } else { "dependency file" };
            rows.push((Kind::Depp, found.describe(), how));
        }
        rows
    }
}

#[cfg(test)]
mod kernel_tests {
    use super::{Kernel, Plugins, Project};
    use crate::project::config::{Config, Engine};

    #[test]
    fn a_named_program_starts_its_format() {
        for &(name, _) in &Engine::PROGRAMS {
            let expected = match name {
                "amstex" => Kernel::Amstex,
                "context" | "contextjit" | "luametatex" | "mtxrun" => Kernel::Context,
                _ if name.contains("latex") => Kernel::Latex,
                _ => Kernel::Plain,
            };
            let mut plugins = Plugins::resolve(&Config::default(), &Project::default());
            plugins.read_magic(&format!("% !TeX program = {name}\n"), &Default::default());
            plugins.read_kernel(&Config::default(), "", std::path::Path::new("."));
            assert_eq!(plugins.kernel, expected, "{name}");
        }
    }

    #[test]
    fn the_kernel_is_read_from_code_alone() {
        let plain = [
            "\\input plain\nHello.\n\\end\n",
            "\\input eplain\nHi.\\end",
            "\\input{plain}\nX\\end",
            "Hello.\n\\bye\n",
            "\\input ifpdf.sty\nHello.\n\\end\n",
            "\\global\\let\\byebye = \\end\n",
            "\\input plain.tex\n",
        ];
        let amstex =
            ["\\input amstex\n\\documentstyle{amsppt}\n\\document\n\\enddocument\n", "\\input amstex.tex\n\\end"];
        let latex = [
            "\\documentclass{article}\n\\begin{document}\\bye\\end{document}\n",
            "\\begin {document}\\end\n",
            "\\NeedsTeXFormat{LaTeX2e}\n\\def\\x{\\par\\end}\n",
            "\\ProvidesPackage{a}\n\\let\\old\\end\n",
        ];
        let none = [
            "\\section{A}\n% end with \\bye\n",
            "Text \\\\bye and more.\n",
            "% \\input plain\n\\section{B}\n",
            "\\byebye\n",
            "\\begin{itemize}\\item A\\end {itemize}\n",
        ];
        for lead in ["", "% a comment\n", "\n\n", "Grüße.\n"] {
            for (texts, kernel) in [
                (&plain[..], Some(Kernel::Plain)),
                (&amstex, Some(Kernel::Amstex)),
                (&latex, Some(Kernel::Latex)),
                (&none, None),
            ] {
                for s in texts {
                    assert_eq!(Kernel::detect(&format!("{lead}{s}")), kernel, "{lead:?}{s:?}");
                }
            }
        }
    }
}
