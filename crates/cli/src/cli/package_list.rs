//! `satex query package-list -f LIST`: the packages a distribution's list names, for the scripts of the site's database.

use std::collections::{BTreeMap, HashSet};
use std::io::Read;
use std::path::Path;

use serde_json::{Value, json};

use crate::plugins::Provider;
use crate::plugins::provider::packages::{FileKind, Package, Role};
use crate::project::archive;
use crate::queries::query::Record;

/// One row per package of `text`, a package list.
pub fn rows(text: &str) -> Result<Vec<Record>, String> {
    let packages = Provider::ALL.iter().find_map(|provider| provider.packages(text)).ok_or(UNKNOWN)?;
    Ok(packages.iter().filter(|p| p.role == Role::Package).map(row).collect())
}

/// `text` itself, without what tells of one installation.
pub fn text(text: &str) -> Result<String, String> {
    let list = Provider::ALL.iter().find_map(|provider| provider.list_of_every_machine(text));
    list.ok_or_else(|| UNKNOWN.into())
}

const UNKNOWN: &str = "no package list of a distribution satex reads";

/// The text of the `list`, a plain or packed file, `-` for stdin.
pub fn read(cfg: &crate::Config, list: Option<&Path>) -> Result<String, String> {
    let list = list.ok_or("the `package-list` query needs a list: name one with -f, `-` for stdin")?;
    let fail = |why: String| format!("{}: {why}", list.display());
    let mut from: Box<dyn Read> = match list == Path::new("-") {
        true => Box::new(std::io::stdin()),
        false => crate::util::open_given(list).map_err(|e| fail(e.to_string()))?,
    };
    let mut bytes = Vec::new();
    from.read_to_end(&mut bytes).map_err(|e| fail(e.to_string()))?;
    if archive::is_packed(&bytes) {
        bytes = archive::unpacked(&bytes, &cfg.archive).map_err(fail)?;
    }
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

fn row(package: &Package) -> Record {
    let files = |of: FileKind| package.files.iter().filter(move |f| f.kind == of);
    let paths = |of: FileKind| files(of).map(|f| f.path.as_str()).collect::<Vec<_>>();
    let docs: Vec<_> = files(FileKind::Doc).map(|f| (f.path.as_str(), f.details.as_deref().unwrap_or(""))).collect();
    let blocks = [("runfiles", FileKind::Run), ("docfiles", FileKind::Doc), ("srcfiles", FileKind::Src)];
    let blocks = blocks.iter().filter_map(|(list, kind)| Some((list.to_string(), json!(package.blocks.get(kind)?))));
    let contact = package.catalogued.iter().filter_map(|(key, at)| Some((key.strip_prefix("contact-")?, at)));
    let said = json!({
        "name": package.name,
        "category": package.category,
        "rev": package.revision,
        "short": package.shortdesc,
        "long": package.longdesc,
        "deps": package.needs,
        "programs": package.programs,
        "size": package.size,
        "docsize": package.doc_size,
        "sum": package.sha512,
        "catalogue": package.catalogue,
        "contact": contact.collect::<BTreeMap<_, _>>(),
        "blocks": blocks.collect::<Record>(),
        "run": paths(FileKind::Run),
        "docs": docs,
        "src": paths(FileKind::Src),
    });
    let Value::Object(mut row) = said else { return Record::new() };
    row.retain(|_, value| !value.is_null());
    for (key, value) in package.catalogued.iter().filter(|(key, _)| !key.starts_with("contact-")) {
        row.insert(key.clone(), json!(if key == "topics" { once_each(value) } else { value.clone() }));
    }
    row
}

/// The words of `said`, each once: the catalogue names a topic twice now and then.
fn once_each(said: &str) -> String {
    let mut seen = HashSet::new();
    said.split(' ').filter(|word| seen.insert(*word)).collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_is_a_package_of_every_system() {
        let list = "name 00texlive.config\ndepend release/2026\n\n\
            name a\ncategory Package\nrevision 7\nshortdesc A thing\nrelocated 1\ndepend b\ndepend a.ARCH\n\
            containersize 9\ncatalogue-contact-home https://a.org\ncatalogue-topics maths table maths\n\
            docfiles size=2\n RELOC/doc/latex/a/a.pdf details=\"Manual\"\nrunfiles size=1\n RELOC/tex/latex/a/a.sty\n\n\
            name a.x86_64-linux\ncategory Package\n\nname texlive.infra\ncategory TLCore\n";
        let rows = rows(list).unwrap();
        assert_eq!(rows.iter().map(|r| r["name"].as_str().unwrap()).collect::<Vec<_>>(), ["a", "texlive.infra"]);
        let want = json!({
            "name": "a", "category": "Package", "rev": 7, "short": "A thing", "long": [], "deps": ["b"],
            "programs": true, "size": 9, "contact": { "home": "https://a.org" }, "topics": "maths table",
            "blocks": { "docfiles": 2, "runfiles": 1 }, "run": ["texmf-dist/tex/latex/a/a.sty"],
            "docs": [["texmf-dist/doc/latex/a/a.pdf", "Manual"]], "src": [],
        });
        assert_eq!(Value::Object(rows[0].clone()), want);
    }
}
