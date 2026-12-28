pub mod packages;
pub mod texlive;

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use packages::Package;

named_enum! {
    /// A TeX distribution provider: the package manager and locator program.
    /// [`Provider::locator`] is what [`crate::caches::distribution::Request`] asks for
    /// the installation's roots.
    #[derive(Clone, Copy, PartialEq, Eq, Debug, Deserialize, Serialize)]
    #[serde(rename_all = "lowercase")]
    pub enum Provider {
        TexLive => "texlive",
        MikTeX => "miktex",
        Tectonic => "tectonic",
    }
}

impl Provider {
    /// The program that locates files in the distribution.
    pub fn locator(self) -> &'static str {
        match self {
            Provider::TexLive => "kpsewhich",
            Provider::MikTeX => "miktex-kpsewhich",
            Provider::Tectonic => "tectonic",
        }
    }

    /// The distribution's kpathsea program, for lookups made outside
    /// [`crate::caches::distribution`]. Tectonic has none: it resolves from its own bundle.
    pub fn kpsewhich(self) -> Option<&'static str> {
        match self {
            Provider::TexLive | Provider::MikTeX => Some(self.locator()),
            Provider::Tectonic => None,
        }
    }

    /// The kpathsea program of `provider`, falling back to whichever
    /// distribution is installed when the run configured none.
    pub fn kpsewhich_of(provider: Option<Provider>) -> Option<&'static str> {
        provider.or_else(Provider::detect)?.kpsewhich()
    }

    /// The distribution's package manager, if any (TeX Live manual, `tlmgr`; MiKTeX
    /// manual, `miktex packages`). Tectonic has none: it takes what a document needs from its bundle.
    pub fn manager(self) -> Option<&'static str> {
        match self {
            Provider::TexLive => Some("tlmgr"),
            Provider::MikTeX => Some("miktex"),
            Provider::Tectonic => None,
        }
    }

    /// Where the installation `root` keeps its package list, `None` where satex reads none.
    pub fn package_list(self, root: &Path) -> Option<PathBuf> {
        match self {
            Provider::TexLive => Some(root.join(texlive::LIST)),
            Provider::MikTeX | Provider::Tectonic => None,
        }
    }

    /// The packages of `text`, a package list of an installation or a download. `None` where it is no list of this
    /// distribution, or satex reads none.
    pub fn packages(self, text: &str) -> Option<Vec<Package>> {
        match self {
            Provider::TexLive => Some(texlive::parse(text).collect()).filter(|found: &Vec<_>| !found.is_empty()),
            Provider::MikTeX | Provider::Tectonic => None,
        }
    }

    /// `text`, a package list, without what tells of one installation. `None` as in [`Provider::packages`].
    pub fn list_of_every_machine(self, text: &str) -> Option<String> {
        self.packages(text)?;
        match self {
            Provider::TexLive => Some(texlive::of_every_machine(text)),
            Provider::MikTeX | Provider::Tectonic => None,
        }
    }

    /// Detect the installed provider by checking which locator is available.
    pub fn detect() -> Option<Provider> {
        Provider::ALL.iter().copied().find(|provider| crate::project::paths::which(provider.locator()).is_ok())
    }

    /// The installed version, asked once per installation and cached against the
    /// program's own stamp, since starting the engine costs more than the rest of a warm run.
    pub fn version(self, cfg: &crate::project::config::Config) -> Option<String> {
        let program = match self {
            Provider::TexLive => "tex",
            Provider::MikTeX => "miktex",
            Provider::Tectonic => "tectonic",
        };
        let program = crate::caches::programs::program(cfg, program)?.to_string_lossy().into_owned();
        let cache = crate::caches::format::enabled_cache_dir(cfg);
        let answer = crate::caches::distribution::probed(&program, "version", cache.as_deref(), || {
            let Ok(output) = std::process::Command::new(&program).arg("--version").output() else {
                return Vec::new();
            };
            let Ok(text) = String::from_utf8(output.stdout) else { return Vec::new() };
            text.lines().next().map(|line| line.trim().to_string()).into_iter().collect()
        });
        answer.into_iter().next()
    }
}
