//! memoize (<https://ctan.org/pkg/memoize>): a picture is typeset once as an extra page of the
//! document, its extern. Later runs include that page from the PDF instead of running the picture's code.
//! The analysis needs nothing of its own: memoize finds a memo only by the md5 sum of the code
//! (memoize.sty `\mmz@cmemo@path`), so an edited picture is compiled again.
//!
//! The build extracts the externs (`compile.memoize`) with memoize's own TeX method
//! (`\mmz@tex@extraction@systemcall`) run between passes. So no shell escape or Perl or Python
//! module is needed, and memoize is told not to extract.

use std::path::Path;

/// TeX code read before the document: memoize leaves extraction to the build (`extract/no`).
/// A document's own `extract=` option comes later and wins.
pub const PRETEX: &str = r"\PassOptionsToPackage{extract=no}{memoize}";

/// Loads memoize before the class, for a document that does not ([`auto`]). Its memos and externs
/// go where memoize puts them by default (`JOB.memo.dir/`, `JOB.mmz`), since TeX may not write
/// into a hidden directory such as `.satex-build` (`openout_any = p`).
pub const LOAD: &str = r"\RequirePackage{memoize}";

/// What makes a picture's extern differ from the picture typeset in place: a position on the page or
/// an overlay class, in a picture a reference, a counter, the date, or a file.
const PLACED: [&str; 5] = ["remember picture", "overlay", "current page", "\\tikzexternalize", "{beamer}"];
const INSIDE: [&str; 10] =
    ["\\label", "\\ref", "\\pageref", "\\cite", "\\the", "\\value", "\\arabic", "\\today", "\\input", "\\pgfmark"];

/// The labels the last pass's `.aux` files (those `fls` names) define. A picture naming one reads it by
/// whatever macro it uses (`\cref`, `\autoref`, `\nameref`), which memoize, watching only `\ref` and
/// `\pageref`, would not see change.
fn labels(fls: &str, dir: &Path) -> std::collections::HashSet<String> {
    let aux = fls.lines().filter_map(|l| l.strip_prefix("INPUT ")).filter(|n| n.ends_with(".aux"));
    let mut names = std::collections::HashSet::new();
    for text in aux.filter_map(|n| crate::util::read_to_string(dir.join(n)).ok()) {
        let keys = text.split("\\newlabel{").skip(1).filter_map(|r| r.split_once('}'));
        names.extend(keys.map(|(key, _)| key.to_string()));
    }
    names
}

/// Names the document defines (`\newcommand{\x}`, `\def\x`): a picture using one may read what its code does not show.
fn defined(text: &str) -> Vec<String> {
    let mut names = Vec::new();
    for at in [
        "\\newcommand",
        "\\renewcommand",
        "\\providecommand",
        "\\def",
        "\\gdef",
        "\\edef",
        "\\xdef",
        "\\let",
        "\\NewDocumentCommand",
        "\\DeclareRobustCommand",
    ] {
        for (i, _) in text.match_indices(at) {
            let rest = text[i + at.len()..].trim_start_matches(['*', '{', ' ']);
            let name: String = rest
                .strip_prefix('\\')
                .map(|r| r.chars().take_while(char::is_ascii_alphabetic).collect())
                .unwrap_or_default();
            if !name.is_empty() {
                names.push(format!("\\{name}"));
            }
        }
    }
    names
}

/// The TikZ pictures of a document that does not load memoize itself, when there are at least `least`
/// (0: never) and memoize gives each the output it gives typeset in place. That needs no [`PLACED`]
/// construct, no [`INSIDE`] one, label of the document or document-defined name in a picture, no `\tikz` command (only
/// environments are judged), and an installed memoize. Files are the main one (`source`, at `main`)
/// and each other `.tex` file of `dir` that the last pass read (`fls`). With no last pass, None.
pub fn auto(source: &str, main: &Path, fls: &Path, dir: &Path, least: usize) -> Option<usize> {
    let read = crate::util::read_to_string(fls).ok()?;
    let root = dir.canonicalize().ok()?;
    let mut paths: Vec<std::path::PathBuf> = read
        .lines()
        .filter_map(|l| l.strip_prefix("INPUT "))
        .filter(|n| n.ends_with(".tex"))
        .filter_map(|n| dir.join(n).canonicalize().ok())
        .filter(|p| p.starts_with(&root) && main.canonicalize().ok().as_ref() != Some(p))
        .collect();
    paths.sort_unstable();
    paths.dedup();
    let mut texts = vec![source.to_string()];
    texts.extend(paths.iter().map(|p| crate::util::read_to_string(p).unwrap_or_default()));
    let all = texts.concat();
    let bodies: Vec<&str> =
        all.split("\\begin{tikzpicture}").skip(1).map(|b| b.split("\\end{tikzpicture}").next().unwrap_or(b)).collect();
    let command =
        all.match_indices("\\tikz").any(|(i, m)| !all[i + m.len()..].starts_with(|c: char| c.is_ascii_alphabetic()));
    let names = defined(&all);
    let labels = labels(&read, dir);
    let inside = |b: &&str| {
        let mut groups = b.split('{').skip(1).filter_map(|g| g.split_once('}'));
        INSIDE.iter().any(|p| b.contains(p))
            || groups.any(|(group, _)| group.split(',').any(|key| labels.contains(key.trim())))
            || names.iter().any(|n| {
                b.match_indices(n.as_str())
                    .any(|(i, _)| !b[i + n.len()..].starts_with(|c: char| c.is_ascii_alphabetic()))
            })
    };
    let fits = least > 0 && bodies.len() >= least && !command && !all.contains("memoize");
    let installed =
        || std::process::Command::new("kpsewhich").arg("memoize.sty").output().is_ok_and(|o| !o.stdout.is_empty());
    (fits && !PLACED.iter().any(|p| all.contains(p)) && !bodies.iter().any(inside) && installed())
        .then_some(bodies.len())
}

/// Whether the document may load memoize: its source names it, or the last pass opened `memoize.sty` in its `log`.
/// Not the `.fls`: TikZ looks for `memoize.sty` without loading it. [`PRETEX`] is harmless where memoize is not loaded, so a guess suffices.
pub fn may_load(source: &str, log: &Path) -> bool {
    let sty = b"/memoize.sty";
    source.contains("memoize") || crate::util::read(log).is_ok_and(|l| l.windows(sty.len()).any(|w| w == sty))
}

/// The externs `.mmz` lists as new (`\mmzNewExtern{path}{page}{width}{height}`): path, page, width, height. `None` for
/// an entry that is not as memoize writes them. Each becomes a file name and TeX text of a run, and a project may bring a
/// `.mmz`: only a plain path below `at`, a number and two lengths are taken.
fn listed<'a>(mmz: &'a str, at: &'a Path) -> impl Iterator<Item = Option<[String; 4]>> + 'a {
    let args = |mut rest: &str| -> Option<[String; 4]> {
        let mut arg = || {
            let (value, after) = rest.trim_start().strip_prefix('{')?.split_once('}')?;
            rest = after;
            Some(value.trim().to_string())
        };
        Some([arg()?, arg()?, arg()?, arg()?])
    };
    let known = move |[path, page, width, height]: &[String; 4]| {
        let length = |l: &String| l.strip_suffix("pt").is_some_and(|n| n.parse::<f64>().is_ok_and(f64::is_finite));
        let absolute = std::path::absolute(at).unwrap_or_else(|_| at.to_path_buf()).join(path);
        plain(path)
            && Path::new(path).is_relative()
            && crate::project::trust::inside(at, &absolute).is_some()
            && !page.is_empty()
            && page.bytes().all(|b| b.is_ascii_digit())
            && length(width)
            && length(height)
    };
    let entries = mmz.lines().filter_map(|line| line.trim().strip_prefix(r"\mmzNewExtern"));
    entries.map(move |entry| args(entry).filter(&known))
}

/// The [`listed`] externs whose file is missing.
fn wanted(mmz: &str, at: &Path) -> Vec<[String; 4]> {
    listed(mmz, at).flatten().filter(|[path, ..]| !at.join(path).is_file()).collect()
}

/// The first line of `mmz`, a `.mmz` in the folder `at`, that is no extern as memoize writes one.
pub fn odd(mmz: &str, at: &Path) -> Option<u32> {
    let lines = mmz.lines().zip(1..).filter(|(line, _)| line.trim().starts_with(r"\mmzNewExtern"));
    lines.zip(listed(mmz, at)).find(|(_, extern_)| extern_.is_none()).map(|((_, n), _)| n)
}

/// Whether TeX reads the file name `name` as its characters: letters, digits and what names join them with.
fn plain(name: &str) -> bool {
    name.chars().all(|c| c.is_alphanumeric() || "._-+/, ()".contains(c))
}

/// The pdfTeX runs extracting each extern `<job>.mmz` asks for from `<job>.pdf`, as memoize's TeX method
/// does (memoize-extract-one.tex: the page at its recorded size, checked within 0.01pt): each run's
/// arguments, first line, and the extern it makes.
pub fn extractions(job: &str, at: &Path) -> Vec<([String; 4], String, String)> {
    if !plain(job) {
        return Vec::new();
    }
    let mmz = crate::util::read_to_string(at.join(format!("{job}.mmz"))).unwrap_or_default();
    let run = |[path, page, width, height]: [String; 4]| {
        let base = path.strip_suffix(".pdf")?.to_string();
        let script = format!(
            r"\def\fromdocument{{{job}.pdf}}\def\pagenumber{{{page}}}\def\expectedwidth{{{width}}}\def\expectedheight{{{height}}}\input memoize-extract-one"
        );
        Some((
            [
                "-halt-on-error".into(),
                "-interaction=batchmode".into(),
                "-no-shell-escape".into(),
                format!("-jobname={base}"),
            ],
            script,
            path,
        ))
    };
    wanted(&mmz, at).into_iter().filter_map(run).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The build loads memoize only where every picture's extern equals the picture: enough pictures,
    /// TikZ read by the last pass, and no reference, counter, page position or document name in one.
    /// Pins an extern that freezes a `\ref` or a `remember picture`.
    #[test]
    fn memoize_is_loaded_only_where_externs_equal_the_pictures() {
        if std::process::Command::new("kpsewhich").arg("memoize.sty").output().map_or(true, |o| o.stdout.is_empty()) {
            return;
        }
        let dir = std::env::temp_dir().join(format!("satex-memo-auto-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let fls = dir.join("doc.fls");
        std::fs::write(&fls, "INPUT /usr/share/texmf/tex/latex/pgf/frontendlayer/tikz.sty\n").unwrap();
        let picture = |body: &str| format!("\\begin{{tikzpicture}}{body}\\end{{tikzpicture}}\n");
        let doc = |body: &str, n: usize| {
            let pictures: String = (0..n).map(|i| picture(&body.replace('N', &i.to_string()))).collect();
            format!(
                "\\documentclass{{article}}\n\\usepackage{{tikz}}\n\\newcommand\\mine{{x}}\n\\begin{{document}}\n{pictures}\\end{{document}}\n"
            )
        };
        let least = 3;
        let auto_in = |text: &str, fls: &Path, dir: &Path, least| auto(text, &dir.join("doc.tex"), fls, dir, least);
        assert_eq!(auto_in(&doc("\\node{N};", least), &fls, &dir, least), Some(least));
        assert_eq!(auto_in(&doc("\\node{N};", least - 1), &fls, &dir, least), None, "too few to gain");
        assert_eq!(auto_in(&doc("\\node{N};", least), &fls, &dir, 0), None, "switched off");
        for body in ["\\node{\\ref{a}};", "\\node{\\thepage};", "\\node{\\mine};", "\\node[remember picture]{N};"] {
            assert_eq!(auto_in(&doc(body, least), &fls, &dir, least), None, "{body}");
        }
        assert_eq!(auto_in(&doc("\\node{N};", least), &dir.join("none.fls"), &dir, least), None, "no last pass");
        // a label of the last pass, read by macros memoize does not watch
        std::fs::write(dir.join("doc.aux"), "\\newlabel{fig:a}{{1}{1}}\n").unwrap();
        std::fs::write(&fls, "INPUT ./doc.aux\n").unwrap();
        for body in ["\\node{\\cref{fig:a}};", "\\node{\\autoref*{fig:a}};", "\\node{\\nameref{fig:a}};"] {
            assert_eq!(auto_in(&doc(body, least), &fls, &dir, least), None, "{body}");
        }
        assert_eq!(auto_in(&doc("\\node{N};", least), &fls, &dir, least), Some(least), "labels no picture names");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod broken_input {
    use super::*;

    /// The `.fls`, `.aux` and `.mmz` of an earlier build may be cut anywhere.
    #[test]
    fn no_memoize_record_is_too_broken() {
        const OWN: [&str; 16] = [
            "INPUT ",
            "OUTPUT ",
            "PWD ",
            "/",
            ".aux",
            "\\newlabel",
            "\\mmzNewExtern",
            "{",
            "}",
            "pt",
            "..",
            ".pdf",
            "\n",
            "\\",
            "%",
            "=",
        ];
        for text in crate::util::broken(&OWN, 14, 3000) {
            labels(&text, Path::new("/nowhere"));
            defined(&text);
            odd(&text, Path::new("/nowhere"));
            wanted(&text, Path::new("/nowhere"));
        }
    }
}
