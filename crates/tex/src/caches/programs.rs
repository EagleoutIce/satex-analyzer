//! The programs of the installation a run reads its files from: engines and kpathsea's tools come from that
//! installation's `bin/`, from `PATH` where it has none, so no engine of another release answers for its trees.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use crate::caches::distribution::{Discovery, Distribution, Mark};
use crate::project::config::Engine;

/// The folder of the programs beside `roots`: TeX Live's `<release>/bin/<arch>` beside `texmf-dist`, MiKTeX's
/// `miktex/bin/<arch>` inside its tree. `None` where `PATH`'s `kpsewhich` named the trees, whose programs `PATH` has.
pub fn bin(roots: &[PathBuf], discovery: Discovery) -> Option<PathBuf> {
    if discovery == Discovery::Kpsewhich {
        return None;
    }
    roots.iter().find_map(|root| {
        let beside = root.file_name().is_some_and(|n| n == "texmf-dist").then(|| root.parent()).flatten();
        let dirs = [beside.map(|d| d.join("bin")), Some(root.join("miktex").join("bin"))];
        dirs.into_iter().flatten().find_map(|dir| {
            let mut arches: Vec<PathBuf> = std::fs::read_dir(dir)
                .ok()?
                .filter_map(|entry| Some(entry.ok()?.path()))
                .filter(|arch| crate::project::paths::which(arch.join("kpsewhich")).is_ok())
                .collect();
            // Several platforms' programs may be unpacked side by side.
            arches.sort_by_key(|arch| {
                let name = arch.file_name().unwrap_or_default().to_string_lossy().into_owned();
                let here = name.contains(std::env::consts::ARCH) && name.contains(std::env::consts::OS);
                (!here, !name.contains(std::env::consts::ARCH), name)
            });
            arches.into_iter().next()
        })
    })
}

/// The program `name` of `bin`, else of `PATH`.
fn program_in(bin: Option<&Path>, name: &str) -> Option<PathBuf> {
    let own = bin.and_then(|bin| crate::project::paths::which(bin.join(name)).ok());
    own.or_else(|| crate::project::paths::which(name).ok())
}

impl Distribution {
    /// The program `name` of this installation, else of `PATH`.
    pub fn program(&self, name: &str) -> Option<PathBuf> {
        program_in(self.bin.as_deref(), name)
    }
}

/// [`Distribution::program`] of the installation `cfg` names, for those with no files to index.
pub fn program(cfg: &crate::project::config::Config, name: &str) -> Option<PathBuf> {
    let (roots, discovery) = crate::caches::distribution::locate(&cfg.distribution_request());
    program_in(bin(&roots, discovery).as_deref(), name)
}

/// The engine TeX Live's `fmtutil.cnf` makes the format of `program` with: `luahbtex` for `lualatex` since 2020.
pub fn format_engine(roots: &[PathBuf], program: &str) -> Option<Engine> {
    let text =
        roots.iter().find_map(|root| crate::project::overlay::read_to_string(&root.join("web2c/fmtutil.cnf")).ok())?;
    let made =
        text.lines().find_map(|line| line.strip_prefix(program)?.strip_prefix([' ', '\t'])?.split_whitespace().next());
    Engine::parse(made?)
}

/// What an engine says about its release.
#[derive(Debug)]
pub struct Release {
    /// `\pdftexversion`, `\XeTeXversion` or `\luatexversion`.
    pub version: i64,
    /// `\pdftexrevision`, `\XeTeXrevision` or `\luatexrevision`.
    pub revision: String,
    /// `\pdftexbanner` or `\luatexbanner`.
    pub banner: Option<String>,
}

/// The release of the `engine` on `PATH`, for those with no configured installation.
pub fn on_path(engine: Engine) -> Option<Arc<Release>> {
    release(engine, &crate::project::paths::which(engine.as_str()).ok()?, None)
}

/// `engine`'s release as `binary` states it in an INITEX run: every distribution's engine answers its own
/// primitives, while `--version` is worded by each of them. Asked once and kept with the caches.
pub fn release(engine: Engine, binary: &Path, cache: Option<&Path>) -> Option<Arc<Release>> {
    type Asked = (PathBuf, Mark, Option<Arc<Release>>);
    static ASKED: Mutex<Vec<Asked>> = Mutex::new(Vec::new());
    let mut asked = crate::util::lock(&ASKED);
    if let Some((_, _, release)) = asked.iter().find(|(known, mark, _)| known == binary && mark.stands(binary)) {
        return release.clone();
    }
    let mark = Mark::of(binary);
    let release = ask(engine, binary, cache).map(Arc::new);
    asked.retain(|(known, ..)| known != binary);
    asked.push((binary.to_path_buf(), mark, release.clone()));
    release
}

fn ask(engine: Engine, binary: &Path, cache: Option<&Path>) -> Option<Release> {
    let (version, revision, banner) = match engine.family() {
        Engine::Tex => return None,
        Engine::PdfTeX => ("pdftexversion", "pdftexrevision", "\\pdftexbanner"),
        Engine::XeTeX => ("XeTeXversion", "XeTeXrevision", ""),
        Engine::LuaTeX | Engine::LuaHBTeX | Engine::LuaJitTeX | Engine::LuaJitHBTeX => {
            ("luatexversion", "luatexrevision", "\\luatexbanner")
        }
        // Its other numbers stand where the others have a banner.
        Engine::PTeX | Engine::EPTeX | Engine::UpTeX | Engine::EUpTeX => (
            "ptexversion",
            "ptexrevision",
            "\\the\\ptexminorversion|\\the\\uptexversion|\\uptexrevision|\\the\\epTeXversion",
        ),
    };
    let write = |text: &str| format!("\\immediate\\write0{{{text}}}\n");
    let body = [format!("\\the\\{version}"), format!("\\{revision}"), banner.to_string()].map(|t| write(&t)).concat();
    let probe = crate::engine::builtins::probe_run(engine, &body);
    let topic = format!("release-{:016x}", crate::caches::format::digest(probe.as_bytes()));
    let lines = crate::caches::distribution::probed(&binary.to_string_lossy(), &topic, cache, || {
        crate::engine::builtins::ask_engine(engine, binary, &probe).unwrap_or_default()
    });
    let [version, revision, banner @ .., _done] = lines.as_slice() else { return None };
    // A long line is broken where the engine's line length says.
    let banner = banner.concat();
    Some(Release {
        version: version.trim().parse().ok()?,
        revision: revision.trim().to_string(),
        banner: (!banner.is_empty()).then_some(banner),
    })
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    /// The programs beside the trees are the installation's, whatever `PATH` has.
    #[test]
    fn bin_is_found_beside_the_trees() {
        use std::os::unix::fs::PermissionsExt;
        let dir = crate::util::fresh_dir(&std::env::temp_dir().join("satex-programs")).unwrap();
        for (tree, bin) in [("2019/texmf-dist", "2019/bin/some-arch"), ("mik", "mik/miktex/bin/x64")] {
            let (tree, bin) = (dir.join(tree), dir.join(bin));
            std::fs::create_dir_all(&tree).unwrap();
            std::fs::create_dir_all(&bin).unwrap();
            let program = bin.join("kpsewhich");
            std::fs::write(&program, "").unwrap();
            std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
            let roots = [tree];
            assert_eq!(super::bin(&roots, Discovery::Configured), Some(bin));
            assert_eq!(super::bin(&roots, Discovery::Kpsewhich), None);
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    /// The engine's own primitives are its release, however its `--version` is worded.
    #[test]
    fn a_release_is_what_the_engine_writes() {
        use std::os::unix::fs::PermissionsExt;
        let dir = crate::util::fresh_dir(&std::env::temp_dir().join("satex-release")).unwrap();
        let engine = dir.join("pdftex");
        // a banner longer than a line, broken as TeX breaks it
        std::fs::write(
            &engine,
            "#!/bin/sh\nprintf '140\\n19\\nThis is MiKTeX-pdfTeX, Ver\\nsion 1.40.19\\ndone\\n' >probe.out\n",
        )
        .unwrap();
        std::fs::set_permissions(&engine, std::fs::Permissions::from_mode(0o755)).unwrap();
        let release = release(Engine::PdfTeX, &engine, None).unwrap();
        assert_eq!((release.version, release.revision.as_str()), (140, "19"));
        assert_eq!(release.banner.as_deref(), Some("This is MiKTeX-pdfTeX, Version 1.40.19"));
        let _ = std::fs::remove_dir_all(dir);
    }
}
