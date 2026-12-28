//! TeX Live's package list: blocks of `key value` lines split by blank lines. A file list (`runfiles`, `docfiles`, ...)
//! is followed by its files, each on a line of its own that starts with a space.

use super::packages::{File, FileKind, Installed, Package, Role};

/// Where an installation and the network archive keep it. It lies outside the TeX trees, so kpathsea has no format
/// for it.
pub const LIST: &str = "tlpkg/texlive.tlpdb";
/// The main TeX tree below an installation (`$RelocTree` of `tlpkg/TeXLive/TLConfig.pm`).
const TREE: &str = "texmf-dist/";
/// What stands for [`TREE`] in the lists of a package that is `relocated` (`$RelocPrefix`).
const MOVED: &str = "RELOC/";

pub fn parse(text: &str) -> impl Iterator<Item = Package> {
    blocks(text).filter_map(|block| package(&block))
}

/// `text` without the blocks of one machine: the same for every installation of a release.
pub fn of_every_machine(text: &str) -> String {
    let kept = |block: &Vec<&str>| package(block).is_some_and(|package| package.role != Role::Machine);
    blocks(text).filter(kept).map(|block| block.join("\n")).collect::<Vec<_>>().join("\n\n") + "\n"
}

fn blocks(text: &str) -> impl Iterator<Item = Vec<&str>> {
    let blank = |line: &&str| line.trim().is_empty();
    let mut lines = text.lines();
    std::iter::from_fn(move || {
        let block: Vec<&str> = lines.by_ref().skip_while(blank).take_while(|line| !blank(line)).collect();
        Some(block).filter(|block| !block.is_empty())
    })
}

/// By its name: `00texlive.installation`, `a2ping.x86_64-linux`, `asymptote.windows`.
fn role_of(name: &str) -> Role {
    let system = |name: &str| name.contains('-') || matches!(name, "windows" | "win32");
    match name.rsplit_once('.') {
        Some(("00texlive", "installation")) => Role::Machine,
        Some(("00texlive", _)) => Role::Release,
        Some((_, last)) if system(last) => Role::Machine,
        _ => Role::Package,
    }
}

fn installed(listed: &str, relocated: bool) -> Installed {
    let moved = listed.strip_prefix(MOVED).filter(|_| relocated);
    match moved.or_else(|| listed.strip_prefix(TREE)) {
        Some(inside) => Installed::in_main_tree(TREE, inside),
        None => Installed::elsewhere(listed),
    }
}

fn package(block: &[&str]) -> Option<Package> {
    let relocated = block.contains(&"relocated 1");
    let mut out = Package::default();
    let mut list = None;
    for line in block {
        if let Some(file) = line.strip_prefix(' ') {
            let (path, rest) = file.split_once(' ').unwrap_or((file, ""));
            let details = rest.split_once("details=\"").and_then(|(_, said)| said.split_once('"'));
            let details = details.map(|(said, _)| said.to_string());
            out.files.extend(list.map(|kind| File { kind, path: installed(path, relocated), details }));
            continue;
        }
        let (key, value) = line.split_once(' ').unwrap_or((line, ""));
        let value = value.trim();
        list = match key {
            "runfiles" => Some(FileKind::Run),
            "docfiles" => Some(FileKind::Doc),
            "srcfiles" => Some(FileKind::Src),
            "binfiles" => Some(FileKind::Bin),
            _ => None,
        };
        if let Some(kind) = list {
            let size = value.split(' ').find_map(|part| part.strip_prefix("size=")?.parse().ok());
            out.blocks.insert(kind, size.unwrap_or_default());
        }
        match key {
            "name" => (out.name, out.role) = (value.to_string(), role_of(value)),
            "category" => out.category = value.to_string(),
            "revision" => out.revision = value.parse().unwrap_or(0),
            "shortdesc" => out.shortdesc = value.to_string(),
            "longdesc" => out.longdesc.push(value.to_string()),
            // stands for the package of the system it is installed on
            "depend" if value.ends_with(".ARCH") => out.programs = true,
            "depend" => out.needs.push(value.to_string()),
            "containersize" => out.size = value.parse().ok(),
            "doccontainersize" => out.doc_size = value.parse().ok(),
            "containerchecksum" => out.sha512 = Some(value.to_string()),
            "catalogue" => out.catalogue = Some(value.to_string()),
            _ => {
                let said = key.strip_prefix("catalogue-").map(|of| (of.to_string(), value.to_string()));
                out.catalogued.extend(said);
            }
        }
    }
    (!out.name.is_empty()).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// File lists end at the next key, not only at a blank line: a `longdesc`
    /// or `docfiles` after `runfiles` must not count as run files, and a
    /// second block starts its own package.
    #[test]
    fn blocks_and_file_lists() {
        let text = "name a\nrevision 12\nshortdesc A thing\nrunfiles size=1\n texmf-dist/tex/latex/a/a.sty\n texmf-dist/tex/latex/a/a.cfg details=\"x\"\ndocfiles size=2\n texmf-dist/doc/latex/a/a.pdf\ncatalogue-version 1.2\n\nname b\nbinfiles arch=x86_64-linux size=1\n bin/x86_64-linux/b\n";
        let p: Vec<Package> = parse(text).collect();
        assert_eq!(p.len(), 2);
        assert_eq!(
            (p[0].revision, p[0].shortdesc.as_str(), p[0].catalogued["version"].as_str()),
            (12, "A thing", "1.2")
        );
        let runs = p[0].files.iter().filter(|f| f.kind == FileKind::Run);
        let runs: Vec<_> = runs.map(|f| (f.path.as_str(), f.details.as_deref())).collect();
        assert_eq!(runs, [("texmf-dist/tex/latex/a/a.sty", None), ("texmf-dist/tex/latex/a/a.cfg", Some("x"))]);
        let bin = &p[1].files[0];
        assert_eq!((bin.kind, bin.path.as_str(), bin.path.in_tree()), (FileKind::Bin, "bin/x86_64-linux/b", None));
    }

    /// The network's list and an installation's name a file by one path, wherever `relocated` stands. Without that
    /// field a folder of that name is one.
    #[test]
    fn a_relocated_package_has_installed_paths() {
        let path = |text: &str| parse(text).next().unwrap().files[0].path.as_str().to_string();
        let installed = "texmf-dist/tex/latex/a/a.sty";
        assert_eq!(path("name a\nrelocated 1\nrunfiles size=1\n RELOC/tex/latex/a/a.sty\n"), installed);
        assert_eq!(path("name a\nrunfiles size=1\n RELOC/tex/latex/a/a.sty\nrelocated 1\n"), installed);
        assert_eq!(path(&format!("name a\nrelocated 1\nrunfiles size=1\n {installed}\n")), installed);
        assert_eq!(path("name a\nrunfiles size=1\n RELOC/a.sty\n"), "RELOC/a.sty");
    }

    #[test]
    fn two_installations_of_a_release_give_one_list() {
        let release =
            "name 00texlive.config\ndepend release/2026\n\nname a\nrevision 1\nrunfiles size=1\n texmf-dist/tex/a.sty";
        let installation = |system: &str, from: &str| {
            format!(
                "name 00texlive.installation\ndepend opt_location:{from}\n\n{release}\n\n\
                 name a.{system}\nbinfiles arch={system} size=1\n bin/{system}/a\n"
            )
        };
        for list in [installation("x86_64-linux", "/home/me/tlnet"), installation("windows", "https://ctan.org")] {
            assert_eq!(of_every_machine(&list), format!("{release}\n"));
        }
    }
}

#[cfg(test)]
mod broken_input {
    use super::*;

    /// A cut or garbled `texlive.tlpdb` gives the packages it can, and ends nothing.
    #[test]
    fn no_package_database_is_too_broken() {
        const OWN: [&str; 13] = [
            "name ",
            "revision ",
            "runfiles ",
            "docfiles",
            "shortdesc ",
            "catalogue-version ",
            "\n",
            "\n ",
            "\n\n",
            "relocated 1\n",
            "RELOC/",
            "/",
            " details=\"",
        ];
        for text in crate::util::broken(&OWN, 20, 8000) {
            parse(&text).for_each(drop);
        }
    }
}
