//! What surrounds the document: provider, platform, engine, output.
//! These are plugins: defaults detected, overridden in `satex.yaml`.

pub mod augment;
pub mod bib;
pub mod build;
pub mod depp;
pub mod discovery;
pub mod docs;
pub mod format;
pub mod l3build;
pub mod links;
pub mod lua;
pub mod magic;
pub mod memoize;
pub mod output;
pub mod packages;
pub mod pdf;
pub mod platform;
pub mod preload;
pub mod provider;
pub mod tool;
pub mod typeset;

pub use discovery::Discovery;
pub use format::Format;
pub use output::Output;
pub use platform::Platform;
pub use preload::Preload;
pub use provider::Provider;

use crate::project::build_files::Project;
use crate::project::config::{Config, Engine};

named_enum! {
    /// The kind of thing a plugin describes, for reporting: which field of
    /// [`Plugins`] it names and how [`Plugins::source`] was decided.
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

named_enum! {
    /// Which format the run starts from.  satex interprets the LaTeX2e kernel,
    /// `latex.ltx`; a ConTeXt run is only recognized, because its kernel is
    /// written for ConTeXt's own Lua layer and satex does not interpret it.
    /// ConTeXt support is therefore EXPERIMENTAL: the document is identified and
    /// its primitives are known, but nothing the ConTeXt kernel defines is.
    #[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Deserialize, serde::Serialize)]
    #[serde(rename_all = "lowercase")]
    pub enum Kernel {
        #[serde(rename = "latex2e")]
        Latex => "latex2e",
        /// `plain.tex`: Knuth's macros, which satex interprets like the LaTeX
        /// kernel because they are ordinary TeX (The TeXbook, appendix B).
        Plain => "plain",
        Context => "context",
        /// No kernel at all: the engine's primitives and nothing else.
        None => "none",
    }
}

impl Kernel {
    /// Whether satex interprets this kernel at all, or only recognizes it.
    pub fn is_experimental(self) -> bool {
        self == Kernel::Context
    }

    /// The file this kernel is interpreted from, when there is one.
    pub fn source(self) -> Option<&'static str> {
        match self {
            Kernel::Latex => Some("latex.ltx"),
            Kernel::Plain => Some("plain.tex"),
            Kernel::Context | Kernel::None => None,
        }
    }

    /// The kernel a source asks for.  ConTeXt wraps the body in
    /// `\starttext`/`\stoptext`, a project's files in pairs of their own, and loads modules with
    /// `\usemodule` (ConTeXt reference, "Document structure"). None is a LaTeX2e command, so one
    /// that opens a line settles it, unless `\documentclass` came first: that document only shows
    /// it.  A Texinfo manual starts with `\input texinfo`, which texi2dvi runs on plain TeX.
    pub fn detect(source: &str) -> Option<Kernel> {
        if Self::opening(source).is_some_and(|name| name != LATEX_OPENING) {
            return Some(Kernel::Context);
        }
        // `\bye` ends a plain TeX document and is no LaTeX2e command (The TeXbook, chapter 23);
        // `\input plain` loads the format itself. A LaTeX document says `\documentclass`.
        // Only code counts: a comment is none.
        let words = code_words(source);
        let latex = words.iter().any(|(w, _)| matches!(*w, "documentclass" | "documentstyle"));
        let loads = |rest: &str| {
            let arg = rest.trim_start().trim_start_matches('{');
            let stem = &arg[..arg.find(|c: char| !c.is_ascii_alphanumeric()).unwrap_or(arg.len())];
            matches!(stem, "plain" | "eplain" | "texinfo")
        };
        let plain = words.iter().any(|&(w, rest)| w == "bye" || w == "input" && loads(rest));
        (plain && !latex).then_some(Kernel::Plain)
    }

    /// The first command at the start of a line that only one of ConTeXt and LaTeX opens a file with.
    fn opening(source: &str) -> Option<&str> {
        source.lines().find_map(|line| {
            let name = line.trim_start().strip_prefix('\\')?;
            let name = &name[..name.find(|c: char| !c.is_ascii_alphabetic()).unwrap_or(name.len())];
            (name == LATEX_OPENING || CONTEXT_OPENINGS.contains(&name)).then_some(name)
        })
    }

    /// Whether `source` is a ConTeXt file typeset on its own: a text or a product. Components and
    /// environments are read through their product.
    pub fn is_context_document(source: &str) -> bool {
        match Self::opening(source) {
            Some("starttext" | "startproduct") => true,
            Some("usemodule") => source.contains("\\starttext"),
            _ => false,
        }
    }
}

const LATEX_OPENING: &str = "documentclass";

/// The control words of `source`'s code, each with the rest of its line: what follows a `%`
/// is a comment, a `\\verb` body shows text, and `\\bye` is a control symbol and a word.
pub(crate) fn code_words(source: &str) -> Vec<(&str, &str)> {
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
                // `\verb|\bye|` shows a command, it runs none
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

/// Everything decided about a run's surroundings before the document is
/// read: [`Provider`], [`Platform`], the [`Engine`], the [`Kernel`], the
/// [`Output`] target, and what magic comments and build files said about
/// them.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Plugins {
    pub provider: Option<Provider>,
    pub provider_version: Option<String>,
    pub platform: Platform,
    pub output: Output,
    pub engine: Engine,
    /// The format that engine is started with.
    pub kernel: Kernel,
    /// The program that drives that engine: `pdflatex` is pdfTeX started
    /// with the LaTeX format, and it is what a build system runs.
    pub program: String,
    /// The build systems configured beside the document.
    pub build: Vec<String>,
    /// Auxiliary tools the document's packages imply.
    pub tools: Vec<tool::Tool>,
    /// `% !TeX …` and `% arara:` lines in the source.
    pub magic: Vec<magic::Magic>,
    /// The format file the build starts from, when it is not the stock one.
    pub preload: Option<Preload>,
    /// The TeX Live packages the run reads from, as depp names them, and
    /// the dependency file that should list them.
    pub depp: Option<depp::Depp>,
    /// What the project directory holds, as a walk that honors `.gitignore`
    /// found it.
    pub discovery: Discovery,
    /// How each was decided: configured, detected, or the default.
    #[serde(with = "crate::fixed::leaked_pairs")]
    pub sources: Vec<(Kind, crate::fixed::Str)>,
    /// What `\write18` may do: configured, else what the build asks for.
    /// Read by [`Plugins::shell_escape`] only, which notes that it was.
    shell_escape: crate::project::config::ShellEscape,
    #[serde(skip)]
    asked: std::cell::RefCell<std::collections::BTreeSet<&'static str>>,
}

/// The name [`Plugins::shell_escape`] is asked by.
pub(crate) const SHELL_ESCAPE: &str = "shell_escape";

impl Plugins {
    /// Configuration first, then what the build system says, then what the
    /// machine has; every run therefore states which of the three decided.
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
                let cache = crate::caches::format::enabled_cache_dir(cfg);
                let version = detected.and_then(|p| p.version(cache.as_deref()));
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
                // Tectonic drives XeTeX (Tectonic documentation, "The TeX
                // engine"); everything else defaults to pdfTeX, as latexmk
                // does.
                None if provider == Some(Provider::Tectonic) => {
                    note(Kind::Engine, "provider");
                    Engine::XeTeX
                }
                None => {
                    note(Kind::Engine, "default");
                    Engine::PdfTeX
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
                // Every engine in use writes PDF by default; `tex` itself
                // writes DVI.
                None => {
                    note(Kind::Output, "engine");
                    match engine {
                        Engine::Tex => Output::Dvi,
                        _ => Output::Pdf,
                    }
                }
            },
        };

        // latexmk names the program per engine (`$pdflatex`, `$lualatex`,
        // `$xelatex`, `$latex`); its first word is the binary it runs.
        let program = project
            .setting(engine.program())
            .and_then(|command| command.split_whitespace().next())
            .unwrap_or(engine.program())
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
            engine,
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

    /// What `\write18` may do here.
    pub fn shell_escape(&self) -> crate::project::config::ShellEscape {
        self.ask(SHELL_ESCAPE);
        self.shell_escape
    }

    /// Notes that the run asked for the setting `name`.
    pub(crate) fn ask(&self, name: &'static str) {
        self.asked.borrow_mut().insert(name);
    }

    /// The settings asked for since this was last called.
    pub(crate) fn take_asked(&self) -> Vec<String> {
        self.asked.take().into_iter().map(String::from).collect()
    }

    /// The `\write18` access the build files and magic comments ask for,
    /// unless the configuration says.
    pub fn read_shell_escape(&mut self, cfg: &Config, project: &Project) {
        if cfg.shell_escape.is_none()
            && let Some(mode) = crate::linter::build::requested_shell_escape(project, &self.magic)
        {
            self.shell_escape = mode;
        }
    }

    /// The engine a run assumes before the project is read: the configured
    /// one, else what a `% !TeX program` magic comment names, else pdfTeX,
    /// the default [`Plugins::detect`] settles on.  Commands that tokenize
    /// without an analysis need it to pick the input encoding.
    pub fn sniff_engine(cfg: &Config, source: &str) -> Engine {
        if let Some(engine) = cfg.engine {
            return engine;
        }
        magic::scan_with(source, &cfg.magic)
            .iter()
            .find(|m| m.key.eq_ignore_ascii_case("TeX program"))
            .and_then(|m| Engine::from_program(&m.value))
            .unwrap_or(match Kernel::detect(source) {
                Some(Kernel::Context) => Engine::LuaTeX,
                _ => Engine::PdfTeX,
            })
    }

    /// What the source itself says: magic comments, and — since they name the
    /// program — the engine they ask for.
    pub fn read_magic(&mut self, source: &str, cfg: &magic::MagicConfig) {
        self.magic = magic::scan_with(source, cfg);
        let Some(program) =
            self.magic.iter().find(|m| m.key.eq_ignore_ascii_case("TeX program")).map(|m| m.value.clone())
        else {
            return;
        };
        if let Some(engine) = Engine::from_program(&program) {
            self.engine = engine;
            if Engine::writes_dvi(&program) && !self.sources.contains(&(Kind::Output, "configured")) {
                self.output = Output::Dvi;
                self.sources.retain(|(kind, _)| *kind != Kind::Output);
                self.sources.push((Kind::Output, "magic comment"));
            }
            self.program = program;
            self.sources.retain(|(kind, _)| *kind != Kind::Engine);
            self.sources.push((Kind::Engine, "magic comment"));
        }
    }

    /// What the build configuration says about this file in particular:
    /// l3build typesets its documents with `typesetexe` and checks
    /// everything else with `stdengine` (l3build manual, "Variables").  A
    /// configured engine wins, and a magic comment read later does too.
    pub fn read_build(&mut self, cfg: &Config, project: &Project, file: Option<&std::path::Path>) {
        if cfg.engine.is_some() || project.setting("pdf_mode").is_some() {
            return;
        }
        let Some(engine) = project.l3build.as_ref().and_then(|config| config.engine_for(file)) else {
            return;
        };
        self.engine = engine;
        self.program = engine.program().to_string();
        self.sources.retain(|(kind, _)| *kind != Kind::Engine);
        self.sources.push((Kind::Engine, "build configuration"));
    }

    /// Which format the source itself asks for.  `% !TeX program = context`
    /// names it outright, `tex` or `pdftex` names plain TeX's. Otherwise
    /// the ConTeXt commands in the body or a `\bye` do.
    /// A configured kernel wins over both.
    pub fn read_kernel(&mut self, cfg: &Config, source: &str) {
        if cfg.kernel.is_none() {
            self.sniff_kernel(source);
        }
        // `context` runs its own engine, whatever runs LaTeX here.
        if self.kernel == Kernel::Context && cfg.engine.is_none() {
            self.engine = Engine::LuaTeX;
            self.program = Kernel::Context.as_str().to_string();
            self.sources.retain(|(kind, _)| *kind != Kind::Engine);
            self.sources.push((Kind::Engine, "kernel"));
        }
    }

    fn sniff_kernel(&mut self, source: &str) {
        let named = self
            .magic
            .iter()
            .find(|m| m.key.eq_ignore_ascii_case("TeX program"))
            .map(|m| m.value.trim().to_ascii_lowercase());
        let (kernel, how) = match named.as_deref() {
            Some("context" | "contextjit" | "luametatex" | "mtxrun") => (Kernel::Context, "magic comment"),
            // An engine started under its own name loads plain TeX's format, not LaTeX's.
            Some("tex" | "etex" | "pdftex" | "luatex" | "xetex") => (Kernel::Plain, "magic comment"),
            _ => match Kernel::detect(source) {
                Some(kernel) => (kernel, "read from the source"),
                None => return,
            },
        };
        self.kernel = kernel;
        self.sources.retain(|(kind, _)| *kind != Kind::Kernel);
        self.sources.push((Kind::Kernel, how));
    }

    /// The format file this run starts from: the `%&` line in the source, or
    /// the `-fmt=` the build configuration passes to the engine.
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
        // A format dumped from this very file holds its own preamble: read whole, the file
        // gives the state the format and mylatexformat's skip of that preamble give.
        if let Some(p) = &mut self.preload
            && p.source
                .as_ref()
                .and_then(|f| crate::project::overlay::read_bytes(f).ok())
                .is_some_and(|b| crate::engine::source::decode(&b) == source)
        {
            p.source = None;
        }
    }

    /// The auxiliary tools a build runs: what the packages imply, what the
    /// build configuration names, and what the output target needs.
    /// biblatex's backend is `% !BIB program`, else `backend`.
    pub fn read_tools(&mut self, loads: &[(String, Vec<String>)], project: &Project, backend: bib::Backend) {
        let magic = self.magic.iter().find(|m| m.key.eq_ignore_ascii_case("BIB program"));
        let backend = magic
            .and_then(|m| tool::Tool::bib(&m.value))
            .or(tool::Tool::bib(backend.as_str()))
            .unwrap_or(tool::Tool::Biber);
        let add = |tool: tool::Tool, tools: &mut Vec<tool::Tool>| {
            if !tools.contains(&tool) {
                tools.push(tool);
            }
        };
        for (name, options) in loads {
            if let Some(tool) = tool::Tool::implied_by(name, options, backend) {
                add(tool, &mut self.tools);
            }
        }
        // latexmk names the programs it will run (latexmk manual, "List of
        // configuration variables").
        for file in &project.files {
            for (key, value) in &file.settings {
                for tool in tool::Tool::all() {
                    if key == tool.as_str() || value.contains(tool.as_str()) {
                        add(*tool, &mut self.tools);
                    }
                }
            }
        }
        if self.output == Output::PostScript {
            add(tool::Tool::Dvips, &mut self.tools);
            add(tool::Tool::Ps2pdf, &mut self.tools);
        }
    }

    /// How a given plugin was decided.
    pub fn source(&self, kind: Kind) -> &'static str {
        self.sources.iter().find(|(k, _)| *k == kind).map(|(_, how)| *how).unwrap_or("default")
    }

    /// One line per plugin, for `summary` and `query plugins`.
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
            (Kind::Engine, format!("{} ({} primitives)", self.program, self.engine.as_str()), source(Kind::Engine)),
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
                "implied by the packages",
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
    use super::Kernel;

    /// Intuition: the format a file needs is what its code loads or ends with, wherever that
    /// stands, and never what a comment or a `\\` before a word says. Bug pinned: `\input plain`
    /// ... `\end` was read as LaTeX (false "Missing \begin{document}"), and a `\bye` in a
    /// LaTeX fragment's comment made it plain.
    #[test]
    fn the_kernel_is_read_from_code_alone() {
        let plain =
            ["\\input plain\nHello.\n\\end\n", "\\input eplain\nHi.\\end", "\\input{plain}\nX\\end", "Hello.\n\\bye\n"];
        let latex = [
            "\\section{A}\n% end with \\bye\n",
            "Text \\\\bye and more.\n",
            "\\documentclass{article}\n\\begin{document}\\bye\\end{document}\n",
            "% \\input plain\n\\section{B}\n",
            "\\byebye\n",
        ];
        for lead in ["", "% a comment\n", "\n\n", "Grüße.\n"] {
            for s in plain {
                assert_eq!(Kernel::detect(&format!("{lead}{s}")), Some(Kernel::Plain), "{lead:?}{s:?}");
            }
            for s in latex {
                assert_eq!(Kernel::detect(&format!("{lead}{s}")), None, "{lead:?}{s:?}");
            }
        }
    }
}
