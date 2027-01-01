//! Rules on `.bib` entries, checked against BibTeX 0.99d (`plain.bst`) and biber 2.21 (`--validate-datamodel`).

use satex::analysis::machine::Machine;
use satex::project::config::{Config, Load};
use satex::queries::query::Record;

fn folder(name: &str, source: &str, beside: &[(&str, &str)]) -> Vec<Record> {
    if !crate::support::installed() {
        return Vec::new();
    }
    let dir = crate::support::tmp_root().join(format!("satex-bibdb-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("doc.tex");
    std::fs::write(&path, source).unwrap();
    for (file, text) in beside {
        std::fs::write(dir.join(file), text).unwrap();
    }
    let cfg = Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() };
    let out = satex::linter::lint(&Machine::analyze(source, Some(&path), &cfg));
    let _ = std::fs::remove_dir_all(&dir);
    out
}

fn lint(name: &str, biblatex: bool, body: &str, bib: &str) -> Vec<Record> {
    let source = match biblatex {
        true => format!(
            "\\documentclass{{article}}\n\\usepackage{{biblatex}}\n\\addbibresource{{refs.bib}}\n\\begin{{document}}\n{body}\n\\printbibliography\n\\end{{document}}\n"
        ),
        false => format!(
            "\\documentclass{{article}}\n\\begin{{document}}\n{body}\n\\bibliographystyle{{plain}}\n\\bibliography{{refs}}\n\\end{{document}}\n"
        ),
    };
    folder(&format!("{name}-{biblatex}"), &source, &[("refs.bib", bib)])
}

fn cite(keys: &[&str]) -> String {
    keys.iter().map(|k| format!("\\cite{{{k}}}\n")).collect()
}

fn said(found: &[Record], code: &str) -> Vec<(String, String)> {
    let of = |r: &&Record| r["code"] == code;
    let split = |r: &Record| {
        let m = r["message"].as_str().unwrap_or_default().to_string();
        let (head, rest) = m.split_once("` ").unwrap_or(("", &m));
        (head.trim_start_matches('`').to_string(), rest.to_string())
    };
    found.iter().filter(of).map(split).collect()
}

fn keys(found: &[Record], code: &str) -> Vec<String> {
    said(found, code).into_iter().map(|s| s.0).collect()
}

fn fixed(found: &[Record], code: &str, bib: &str) -> (String, Vec<String>) {
    let offset = |p: &serde_json::Value| {
        let (line, col) = (p["line"].as_u64().unwrap() as usize, p["col"].as_u64().unwrap() as usize);
        let start: usize = bib.split_inclusive('\n').take(line - 1).map(str::len).sum();
        start + bib[start..].char_indices().nth(col - 1).map_or(bib.len() - start, |c| c.0)
    };
    let of = |r: &&Record| r["code"] == code && r.contains_key("edits");
    let mut edits: Vec<(usize, usize, String)> = Vec::new();
    for e in found.iter().filter(of).flat_map(|r| r["edits"].as_array().cloned().unwrap_or_default()) {
        edits.push((offset(&e["start"]), offset(&e["end"]), e["replacement"].as_str().unwrap().to_string()));
    }
    edits.sort();
    let mut out = bib.to_string();
    for (from, to, text) in edits.into_iter().rev() {
        out.replace_range(from..to, &text);
    }
    let claims = found.iter().filter(of).map(|r| r["applicability"].as_str().unwrap_or_default().to_string());
    (out, claims.collect())
}

const MISSING: &str = "bibliography-entry-missing-field";

#[test]
fn bibtex_requires_what_the_bst_checks() {
    let bib = "@article{noyear, author={A. Uthor}, title={T}, journal={J}}\n\
               @article{emptyyear, author={A. Uthor}, title={T}, journal={J}, year={}}\n\
               @book{bk, title={T}, publisher={P}, year=2000}\n\
               @phdthesis{th, author={A}, title={T}, year=2000}\n\
               @article{jt, author={A. Uthor}, title={T}, journaltitle={J}, year=2000}\n\
               @article{fine, author={A. Uthor}, title={T}, journal={J}, year=2000}\n";
    let found = lint("bst-missing", false, &cite(&["noyear", "emptyyear", "bk", "th", "jt", "fine"]), bib);
    if found.is_empty() {
        return;
    }
    let lacks: Vec<(String, String)> = said(&found, MISSING);
    let of = |k: &str| lacks.iter().find(|l| l.0 == k).map(|l| l.1.as_str()).unwrap_or_default().to_string();
    assert_eq!(keys(&found, MISSING), ["noyear", "emptyyear", "bk", "th", "jt"]);
    assert_eq!(of("noyear"), "lacks `year`, required for `@article`");
    assert_eq!(of("bk"), "lacks `author or editor`, required for `@book`");
    assert_eq!(of("th"), "lacks `school`, required for `@phdthesis`");
    assert_eq!(of("jt"), "lacks `journal`, required for `@article`");
}

#[test]
fn biber_requires_what_the_data_model_declares() {
    let bib = "@article{noyear, author={A. Uthor}, title={T}, journal={J}}\n\
               @phdthesis{th, author={A}, title={T}, year=2000}\n\
               @phdthesis{th2, author={A}, title={T}, year=2000, school={S}}\n\
               @techreport{tr, author={A}, title={T}, year=2000}\n\
               @book{edt, editor={A. Uthor}, title={T}, year={2001}, publisher={P}}\n\
               @www{web, author={A. Uthor}, title={T}, year={2001}}\n\
               @set{both, entryset={noyear,th2}}\n";
    let found = lint("bl-missing", true, &cite(&["noyear", "th", "th2", "tr", "edt", "web", "both"]), bib);
    if found.is_empty() {
        return;
    }
    let lacks = said(&found, MISSING);
    let all: Vec<(&str, &str)> = lacks.iter().map(|l| (l.0.as_str(), l.1.as_str())).collect();
    assert_eq!(
        all,
        [
            ("noyear", "lacks `date or year`, required for `@article`"),
            ("th", "lacks `institution`, required for `@phdthesis`"),
            ("tr", "lacks `institution`, required for `@techreport`"),
            ("edt", "lacks `author`, required for `@book`"),
            ("web", "lacks `url or doi or eprint`, required for `@www`"),
        ]
    );
}

#[test]
fn a_crossref_parent_hands_fields_down() {
    let bib = "@inproceedings{ckid, author={A. Uthor}, crossref={cparent}}\n\
               @inproceedings{xkid, author={A. Uthor}, title={T}, xref={cparent}}\n\
               @article{orphan, author={A. Uthor}, title={T}, year=2000, crossref={nosuch}}\n\
               @proceedings{cparent, title={P}, year=2000, editor={E. D.}}\n";
    let body = cite(&["ckid", "xkid", "orphan"]);
    let (bst, bl) = (lint("crossref", false, &body, bib), lint("crossref", true, &body, bib));
    if bst.is_empty() {
        return;
    }
    let pairs = |found: &[Record]| said(found, MISSING);
    let own = |k: &str, what: &str| (k.to_string(), what.to_string());
    assert_eq!(
        pairs(&bst),
        [
            own("ckid", "lacks `booktitle`, required for `@inproceedings`"),
            own("xkid", "lacks `booktitle`, `year`, required for `@inproceedings`"),
            own("orphan", "lacks `journal`, required for `@article`"),
        ]
    );
    assert_eq!(
        pairs(&bl),
        [
            own("ckid", "lacks `title`, required for `@inproceedings`"),
            own("xkid", "lacks `date or year`, `booktitle`, required for `@inproceedings`"),
            own("orphan", "lacks `journaltitle`, required for `@article`"),
        ]
    );
}

#[test]
fn one_cite_of_two_broken_entries_has_a_finding_in_the_database_each() {
    let bib = "@article{a, author={A. Uthor}, title={T}, journal={J}}\n\
               @article{b, author={A. Uthor}, title={T}, year=2000}\n";
    let found = lint("two-keys", false, "\\cite{a,b}\n", bib);
    if found.is_empty() {
        return;
    }
    let lacks: Vec<&Record> = found.iter().filter(|r| r["code"] == MISSING).collect();
    assert_eq!(lacks.len(), 2, "{lacks:?}");
    let at = |r: &Record| (r["file"].as_str().unwrap().to_string(), r["line"].as_u64().unwrap());
    assert_eq!(
        lacks.iter().map(|r| at(r)).collect::<Vec<_>>(),
        [("refs.bib".to_string(), 1), ("refs.bib".to_string(), 2)]
    );
    assert_eq!(lacks[0]["message"], "`a` lacks `year`, required for `@article`");
    assert_eq!(lacks[1]["message"], "`b` lacks `journal`, required for `@article`");
    for r in &lacks {
        let related = r["related"].as_array().unwrap();
        assert_eq!((related[0]["file"].as_str(), related[0]["line"].as_u64()), (Some("doc.tex"), Some(3)));
    }
}

#[test]
fn a_malformed_entry_is_reported_where_the_reader_gives_up() {
    let bib = "@article{ok, author={A. Uthor}, title={T}, journal={J}, year=2001}\n\
               @article{nocomma, author={A. Uthor} title={T}, journal={J}, year=2001}\n\
               @article{open, author={A. {Uthor}, title={T}, journal={J}, year=2001}\n\
               @article{next, author={A. Uthor}, title={T}, journal={J}, year=2001}\n\
               @misc{lone}\n";
    let code = "malformed-bibliography-entry";
    let (bst, bl) = (lint("malformed", false, &cite(&["ok"]), bib), lint("malformed", true, &cite(&["ok"]), bib));
    if bst.is_empty() {
        return;
    }
    let message = |found: &[Record]| {
        let of = |r: &&Record| r["code"] == code;
        found.iter().filter(of).map(|r| r["message"].as_str().unwrap().to_string()).collect::<Vec<_>>().join(". ")
    };
    let expects = "breaks off, where BibTeX expects `,` or the entry's close";
    let said_by = |found: &[Record]| -> Vec<(u64, String)> {
        let of = |r: &&Record| r["code"] == code;
        found
            .iter()
            .filter(of)
            .map(|r| (r["line"].as_u64().unwrap(), r["message"].as_str().unwrap().to_string()))
            .collect()
    };
    assert_eq!(said_by(&bst), [(2, format!("`nocomma` {expects}")), (4, format!("`open` {expects}"))]);
    assert!(message(&bl).ends_with("`lone` has no comma after its key, which biber takes as an error"));
    assert!(message(&bl).contains("where biber expects"), "{}", message(&bl));
    assert!(bst.iter().chain(&bl).filter(|r| r["code"] == code).all(|r| r["severity"] == "error"));
    let (after, claims) = fixed(&bl, code, bib);
    assert!(after.ends_with("@misc{lone,}\n"), "{after}");
    assert_eq!(claims, ["unsafe", "unsafe"]);
    let (after, _) = fixed(&bst, code, bib);
    assert!(after.contains("author={A. Uthor}, title={T}, journal") && after.contains("{A. {Uthor}, title"), "{after}");
    let lone = "@article{k9\n  author = {Ng, Li},\n  title = {T}\n}\n";
    let (after, claims) = fixed(&lint("malformed-key", true, &cite(&["k9"]), lone), code, lone);
    assert_eq!(
        (after.as_str(), claims),
        ("@article{k9,\n  author = {Ng, Li},\n  title = {T}\n}\n", vec!["unsafe".to_string()])
    );
}

#[test]
fn a_commented_field_breaks_an_entry_for_bibtex_alone() {
    let bib = "@misc{note,\n  title = {50% off},\n% url = {a},\n  author = {A. Uthor}, % old\n  year = 2020\n}\n";
    let (bst, bl) = (lint("comment", false, &cite(&["note"]), bib), lint("comment", true, &cite(&["note"]), bib));
    if !crate::support::installed() {
        return;
    }
    let code = "malformed-bibliography-entry";
    assert_eq!(said(&bl, code), [], "biber");
    assert_eq!(said(&bst, code).len(), 1, "BibTeX: {bst:?}");
    let source = |backend: &str| {
        format!(
            "\\documentclass{{article}}\n\\usepackage[backend={backend}]{{biblatex}}\n\\addbibresource{{refs.bib}}\n\
             \\begin{{document}}\n\\cite{{note}}\\printbibliography\n\\end{{document}}\n"
        )
    };
    let broken = |backend| said(&folder("comment-backend", &source(backend), &[("refs.bib", bib)]), code).len();
    assert_eq!((broken("biber"), broken("bibtex")), (0, 1));
}

#[test]
fn a_broken_entry_lacks_no_field() {
    let bib = "@article{lone\n  author = {Ng, Li},\n  title = {T},\n  journal = {J},\n  year = {2010}\n}\n\
               @article{cut,\n  author = {Ng, Li},\n  title = {T}\n  journal = {J},\n  year = {2013}\n}\n\
               @article{open,\n  title = {A {B},\n  year = {2012}\n}\n";
    for biblatex in [false, true] {
        let found = lint("broken-lacks", biblatex, &cite(&["lone", "cut", "open"]), bib);
        if found.is_empty() {
            return;
        }
        let broken = said(&found, "malformed-bibliography-entry");
        assert_eq!(broken.iter().map(|b| b.0.as_str()).collect::<Vec<_>>(), ["lone", "cut", "open"], "{biblatex}");
        assert!(broken[2].1.starts_with("breaks off,"), "{broken:?}");
        let open = found.iter().find(|r| {
            r["code"] == "malformed-bibliography-entry"
                && r["message"].as_str().is_some_and(|m| m.starts_with("`open`"))
        });
        assert_eq!(open.map(|r| r["line"].as_u64().unwrap()), Some(16), "{biblatex}");
        assert_eq!(keys(&found, MISSING), Vec::<String>::new(), "{biblatex}");
    }
}

#[test]
fn a_field_given_twice_keeps_the_one_its_reader_reads() {
    let bib = "@article{dup,\n  author = {A. Uthor},\n  title = {First},\n  journal = {J},\n  year = 2001,\n  title = {Second}\n}\n";
    let code = "duplicate-bibliography-field";
    let (bst, bl) = (lint("dupfield", false, &cite(&["dup"]), bib), lint("dupfield", true, &cite(&["dup"]), bib));
    if bst.is_empty() {
        return;
    }
    assert_eq!(said(&bst, code), [("dup".to_string(), "gives `title` twice. BibTeX reads the first".to_string())]);
    assert_eq!(said(&bl, code), [("dup".to_string(), "gives `title` twice. biber reads the last".to_string())]);
    let at = bst.iter().find(|r| r["code"] == code).map(|r| (r["line"].as_u64(), r["col"].as_u64()));
    assert_eq!(at, Some((Some(6), Some(3))), "{bst:?}");
    let kept_first = "@article{dup,\n  author = {A. Uthor},\n  title = {First},\n  journal = {J},\n  year = 2001\n}\n";
    let kept_last = "@article{dup,\n  author = {A. Uthor},\n  journal = {J},\n  year = 2001,\n  title = {Second}\n}\n";
    assert_eq!(fixed(&bst, code, bib), (kept_first.to_string(), vec!["safe".to_string()]));
    assert_eq!(fixed(&bl, code, bib), (kept_last.to_string(), vec!["safe".to_string()]));
}

#[test]
fn name_lists_are_judged_where_they_are_parsed() {
    let bib = "@article{commas, author={Last, First, Jr, X}, title={T}, journal={J}, year=2001}\n\
               @article{trail, author={Uthor, A. and Other, B.,}, title={T}, journal={J}, year=2001}\n\
               @article{ands, author={and A. Uthor and and B. Other and}, title={T}, journal={J}, year=2001}\n\
               @article{row, author={Uthor,, A.}, title={T}, journal={J}, year=2001}\n\
               @article{ed, author={A. Uthor}, editor={Last, First, Jr, X}, title={T}, journal={J}, year=2001}\n\
               @article{fine, author={Knuth, Donald E. and {Smith and Sons} and others}, title={T}, journal={J}, year=2001}\n";
    let code = "invalid-bibliography-field-value";
    let body = cite(&["commas", "trail", "ands", "row", "ed", "fine"]);
    let (bst, bl) = (lint("names", false, &body, bib), lint("names", true, &body, bib));
    if bst.is_empty() {
        return;
    }
    assert_eq!(keys(&bst, code), ["commas", "trail", "ands"]);
    assert_eq!(keys(&bl, code), ["commas", "trail", "ands", "row", "ed"]);
    let what = said(&bst, code);
    assert!(what[0].1.ends_with("where the name `Last, First, Jr, X` has more than two commas"), "{what:?}");
    assert!(what[1].1.ends_with("where the name `Other, B.,` ends in a comma"), "{what:?}");
    assert!(what[2].1.ends_with("where an `and` joins no name"), "{what:?}");
    let (after, _) = fixed(&bst, code, bib);
    assert!(after.contains("author={Uthor, A. and Other, B.}") && after.contains("author={A. Uthor and B. Other}"));
    assert!(after.contains("author={Last, First, Jr, X}"), "{after}");
    let severity = |found: &[Record], key: &str| {
        let of = |r: &&Record| r["code"] == code && r["message"].as_str().unwrap().starts_with(&format!("`{key}`"));
        found.iter().find(of).map(|r| r["severity"].as_str().unwrap().to_string()).unwrap_or_default()
    };
    for (key, bibtex, biber) in
        [("ands", "warning", "error"), ("commas", "warning", "error"), ("trail", "warning", "warning")]
    {
        assert_eq!((severity(&bst, key), severity(&bl, key)), (bibtex.into(), biber.into()), "{key}");
    }
    assert!(
        said(&bl, code)[2].1.ends_with("biber skips the entry, its citations stay undefined"),
        "{:?}",
        said(&bl, code)
    );
}

#[test]
fn biber_values_fit_their_datatypes() {
    let bib = "@article{v-date, author={A. Uthor}, title={T}, journal={J}, date={Spring 2001}}\n\
               @article{v-year, author={A. Uthor}, title={T}, journal={J}, year={in press}}\n\
               @article{v-month, author={A. Uthor}, title={T}, journal={J}, year={2001}, month={jan}}\n\
               @book{v-isbn, author={A. Uthor}, title={T}, year={2001}, isbn={0-306-40615-3}}\n\
               @book{v-volume, author={A. Uthor}, title={T}, year={2001}, volume={IV}}\n\
               @article{v-issn, author={A. Uthor}, title={T}, journal={J}, year={2001}, issn={12}}\n\
               @article{v-gender, author={A. Uthor}, title={T}, journal={J}, year={2001}, gender={xx}}\n\
               @book{v-fine, author={A. Uthor}, title={T}, date={2001-05-21/2001-05-23}, month=jan, volume={4},\n  isbn={978-3-16-148410-0}, issn={0317-8471}, gender={sf}, urldate={2001?}, pages={12-}}\n";
    let code = "invalid-bibliography-field-value";
    let body = cite(&["v-date", "v-year", "v-month", "v-isbn", "v-volume", "v-issn", "v-gender", "v-fine"]);
    let (bst, bl) = (lint("values", false, &body, bib), lint("values", true, &body, bib));
    if bst.is_empty() {
        return;
    }
    assert_eq!(keys(&bst, code), Vec::<String>::new());
    let severity = |k: &str| {
        let of = |r: &&Record| r["code"] == code && r["name"] == k;
        bl.iter().find(of).map(|r| r["severity"].as_str().unwrap().to_string()).unwrap_or_default()
    };
    let severities: Vec<String> =
        ["v-date", "v-year", "v-month", "v-isbn", "v-volume", "v-issn", "v-gender", "v-fine"].map(severity).to_vec();
    assert_eq!(severities, ["warning", "warning", "warning", "warning", "info", "info", "info", ""]);
    let what = said(&bl, code);
    assert_eq!(what[0].1, "has the `date` `Spring 2001`, which biber cannot read as a date");
    assert_eq!(what[1].1, "has the `year` `in press`, which is no number");
    assert_eq!(what[3].1, "has the `isbn` `0-306-40615-3`, which is no valid ISBN");
    assert_eq!(what[6].1, "has the `gender` `xx`, which the data model's pattern `(?:sf|sm|sn|pf|pm|pn|pp)` rejects");
    let (after, claims) = fixed(&bl, code, bib);
    assert!(after.contains("year={2001}, month=jan}") && claims == ["unsafe"], "{after} {claims:?}");
}

#[test]
fn fields_that_exclude_each_other() {
    let bib = "@book{bk, author={A}, editor={B}, title={T}, publisher={P}, year=2000}\n\
               @book{vn, author={A}, title={T}, publisher={P}, year=2000, volume={1}, number={2}}\n\
               @article{jj, author={A. Uthor}, title={T}, journal={J}, journaltitle={J}, year={2001}}\n\
               @article{yd, author={A. Uthor}, title={T}, journal={J}, year={2001}, date={2002-01}}\n\
               @article{same, author={A. Uthor}, title={T}, journal={J}, year={2001}, date={2001-05}}\n";
    let code = "conflicting-bibliography-fields";
    let body = cite(&["bk", "vn", "jj", "yd", "same"]);
    let (bst, bl) = (lint("conflicts", false, &body, bib), lint("conflicts", true, &body, bib));
    if bst.is_empty() {
        return;
    }
    let own = |k: &str, what: &str| (k.to_string(), what.to_string());
    assert_eq!(
        said(&bst, code),
        [
            own("bk", "gives both `author` and `editor`. The style takes one"),
            own("vn", "gives both `volume` and `number`. The style takes one"),
        ]
    );
    assert_eq!(
        said(&bl, code),
        [
            own("jj", "gives both `journal` and `journaltitle`. biber reads `journaltitle` and drops `journal`"),
            own("yd", "has the `year` `2001`, but its `date` says `2002`. biber takes the date's"),
        ]
    );
    let (after, claims) = fixed(&bl, code, bib);
    assert!(after.contains("@article{jj, author={A. Uthor}, title={T}, journaltitle={J}, year={2001}}"), "{after}");
    assert_eq!(claims, ["safe"]);
}

#[test]
fn a_field_the_style_never_reads_of_the_type() {
    let bib = "@article{art, author={A. Uthor}, title={T}, journal={J}, year=2001, booktitle={B}, isbn={0-306-40615-2},\n  abstract={A}, myfield={x}, date={2001-05}, urldate={2001-05-06}, key={k}}\n\
               @article{jt, author={A. Uthor}, title={T}, journaltitle={J}, year=2001}\n\
               @inproceedings{kid, author={A. Uthor}, title={T}, crossref={parent}}\n\
               @proceedings{parent, title={P}, booktitle={P}, year=2000, editor={E. D.}}\n";
    let code = "ignored-bibliography-field";
    let body = cite(&["art", "jt", "kid", "parent"]);
    let (bst, bl) = (lint("ignored", false, &body, bib), lint("ignored", true, &body, bib));
    if bst.is_empty() {
        return;
    }
    let own = |k: &str, what: &str| (k.to_string(), what.to_string());
    // `isbn` is no field of plain.bst, so it is not reported.
    assert_eq!(
        said(&bst, code),
        [
            own("art", "has `booktitle`, which the style never reads of an `@article`"),
            own("jt", "has `journaltitle`. The style reads `journal`"),
        ]
    );
    assert_eq!(
        said(&bl, code),
        [own(
            "art",
            "has `booktitle`, which the style never reads of an `@article`. `art` has `isbn`, which the style never reads of an `@article`"
        )]
    );
    assert!(bst.iter().chain(&bl).filter(|r| r["code"] == code).all(|r| r["severity"] == "info"));
    let (after, claims) = fixed(&bst, code, bib);
    assert!(after.contains("@article{jt, author={A. Uthor}, title={T}, journal={J}, year=2001}"), "{after}");
    assert_eq!(claims, ["unsafe"]);
}

#[test]
fn an_entry_type_the_style_does_not_define() {
    let bib = "@online{web, author={A. Uthor}, title={T}, year={2001}, url={http://example.org}}\n\
               @www{web2, author={A. Uthor}, title={T}, year={2001}, url={http://example.org}}\n\
               @frobnicate{unk, author={A. Uthor}, title={T}, year=2000}\n\
               @phdthesis{th, author={A}, title={T}, year=2000, school={S}}\n";
    let code = "unknown-bibliography-entry-type";
    let body = cite(&["web", "web2", "unk", "th"]);
    let (bst, bl) = (lint("types", false, &body, bib), lint("types", true, &body, bib));
    if bst.is_empty() {
        return;
    }
    assert_eq!(keys(&bst, code), ["web", "web2", "unk"]);
    assert_eq!(
        said(&bl, code),
        [("unk".to_string(), "is an `@frobnicate`, a type the style does not define".to_string())]
    );
}

#[test]
fn a_crossref_names_an_entry_its_reader_finds() {
    let bib = "@proceedings{early, title={P}, booktitle={P}, year=2000, editor={E. D.}}\n\
               @inproceedings{late, author={A. Uthor}, title={T}, crossref={early}}\n\
               @inproceedings{upper, author={A. Uthor}, title={T}, crossref={LATER}}\n\
               @inproceedings{orphan, author={A. Uthor}, title={T}, crossref={nosuch}}\n\
               @proceedings{later, title={P}, booktitle={P}, year=2000, editor={E. D.}}\n";
    let code = "broken-bibliography-crossref";
    let body = cite(&["late", "upper", "orphan"]);
    let (bst, bl) = (lint("xref", false, &body, bib), lint("xref", true, &body, bib));
    if bst.is_empty() {
        return;
    }
    let own = |k: &str, what: &str| (k.to_string(), what.to_string());
    assert_eq!(
        said(&bst, code),
        [
            own("late", "inherits from `early`, which stands before it. BibTeX has passed it by then"),
            own("orphan", "names the `crossref` `nosuch`, which no database declares"),
        ]
    );
    assert_eq!(keys(&bl, code), ["upper", "orphan"]);
    let both = lint("xref-cited", false, &cite(&["late", "early"]), bib);
    assert_eq!(keys(&both, code), Vec::<String>::new());
}

#[test]
fn a_source_map_keeps_the_data_model_rules_silent() {
    let bib = "@article{noyear, author={A. Uthor}, title={T}, journal={J}, booktitle={B}, volume={IV}}\n";
    let body = "\\cite{noyear}\n";
    let plain = lint("map-none", true, body, bib);
    if plain.is_empty() {
        return;
    }
    let map = "\\DeclareSourcemap{\\maps[datatype=bibtex]{\\map{\\step[fieldset=year, fieldvalue=2000]}}}\n";
    let dir = crate::support::tmp_root().join(format!("satex-bibdb-map-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let source = format!(
        "\\documentclass{{article}}\n\\usepackage{{biblatex}}\n{map}\\addbibresource{{refs.bib}}\n\\begin{{document}}\n{body}\\printbibliography\n\\end{{document}}\n"
    );
    std::fs::write(dir.join("doc.tex"), &source).unwrap();
    std::fs::write(dir.join("refs.bib"), bib).unwrap();
    let cfg = Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() };
    let mapped = satex::linter::lint(&Machine::analyze(&source, Some(&dir.join("doc.tex")), &cfg));
    let _ = std::fs::remove_dir_all(&dir);
    let codes = [MISSING, "ignored-bibliography-field", "invalid-bibliography-field-value"];
    for code in codes {
        assert_eq!((keys(&plain, code), keys(&mapped, code)), (vec!["noyear".to_string()], Vec::new()), "{code}");
    }
}

#[test]
fn the_list_a_command_opens_and_writes_to_is_no_citation() {
    let own = "\\makeatletter\\renewcommand\\tableofcontents{\\addtocontents{toc}{\\relax}\\section*{C}\\@starttoc{toc}}\\makeatother\n\\tableofcontents\\section{A}\\cite{a}\\cite{gone}";
    for biblatex in [true, false] {
        let found = lint("own-toc", biblatex, own, "@misc{a, title={A}, author={B}, year={2020}}\n");
        if !found.is_empty() {
            let keys: Vec<String> = said(&found, "undefined-citation").into_iter().map(|(_, m)| m).collect();
            assert!(keys.len() == 1 && keys[0].contains("gone"), "{biblatex}: {keys:?}");
        }
    }
}

#[test]
fn a_cite_key_with_an_umlaut_matches_its_entry() {
    let bib = "@article{Härer2020,\n  author={J. Härer},\n  title={T},\n  journaltitle={J},\n  journal={J},\n  date={2020},\n  year={2020}\n}\n";
    for biblatex in [true, false] {
        let found = lint("umlaut-key", biblatex, "\\cite{Härer2020} \\cite{Müller1999}", bib);
        if found.is_empty() {
            return;
        }
        let missing: Vec<String> = (found.iter())
            .filter(|r| r["code"] == "undefined-citation")
            .filter_map(|r| r["message"].as_str().map(str::to_string))
            .collect();
        assert!(missing.len() == 1 && missing[0].contains("`Müller1999`"), "{biblatex}: {missing:?}");
    }
}

#[test]
fn biber_without_validation_only_notes_missing_fields_and_reads_extended_names() {
    let bib = "@misc{nodate, author={A. Uthor}, title={T}}\n\
               @article{nojournal, author={A. Uthor}, title={T}, year=2001}\n\
               @article{ext, author={Doe, Jane and family=Deursen, given=Arie, prefix=van, useprefix=true}, title={T}, journal={J}, year=2001}\n";
    let body = cite(&["nodate", "nojournal", "ext"]);
    let (bst, bl) = (lint("novalidate", false, &body, bib), lint("novalidate", true, &body, bib));
    if bl.is_empty() {
        return;
    }
    let severity = |found: &[Record]| {
        found
            .iter()
            .filter(|r| r["code"] == MISSING)
            .map(|r| r["severity"].as_str().unwrap_or_default().to_string())
            .collect::<Vec<_>>()
    };
    assert_eq!(severity(&bl), ["info", "info"]);
    assert_eq!(severity(&bst).len(), 1);
    assert_ne!(severity(&bst)[0], "info");
    assert!(
        keys(&bl, "invalid-bibliography-field-value").is_empty(),
        "{:?}",
        said(&bl, "invalid-bibliography-field-value")
    );
}

#[test]
fn a_faulty_database_declares_its_keys_and_names_no_citation() {
    if !crate::support::installed() {
        return;
    }
    let run = |name: &str, bib: &str| {
        let dir = crate::support::tmp_root().join(format!("satex-bibdb-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("e.tex");
        let source = "\\documentclass{article}\n\\begin{document}\n\\cite{bad}\\cite{zzz}\n\\bibliographystyle{plain}\n\\bibliography{e}\n\\end{document}\n";
        std::fs::write(&path, source).unwrap();
        std::fs::write(dir.join("e.bib"), bib).unwrap();
        let cfg = Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() };
        let found = satex::linter::lint(&Machine::analyze(source, Some(&path), &cfg));
        let _ = std::fs::remove_dir_all(&dir);
        found
    };
    let found = run("faulty", "@article{bad,\n  author = {B}\n  title = {X}\n");
    assert_eq!(keys(&found, "malformed-bibliography-entry"), ["bad"], "{found:#?}");
    // A missing comma breaks one entry and the reader goes on: `zzz` is still undefined, `bad` is not.
    assert!(matches!(&said_of(&found)[..], [m] if m.contains("`zzz`") && !m.contains("`bad`")), "{found:#?}");
    let found = run("whole", "@article{bad,\n  author = {B},\n  title = {X}\n}\n");
    let undefined: Vec<&str> =
        found.iter().filter(|r| r["code"] == "undefined-citation").filter_map(|r| r["message"].as_str()).collect();
    assert!(matches!(undefined[..], [m] if m.contains("`zzz`") && !m.contains("`e`")), "{undefined:?}");
}

#[test]
fn a_malformed_entry_neither_hides_nor_fakes_an_undefined_citation() {
    if !crate::support::installed() {
        return;
    }
    let body = "\\cite{nokey}\\cite{bad}\\cite{good}";
    let comma = "@article{bad,\n  author = {B}\n  title = {X}\n}\n@misc{good, title={G}}\n";
    let brace = "@misc{good, title={G}}\n@article{bad,\n  title = {X\n@misc{later, title={L}}\n";
    for biblatex in [false, true] {
        let found = lint("malformed-cite", biblatex, body, comma);
        if found.is_empty() {
            continue;
        }
        let said = said_of(&found);
        assert!(matches!(&said[..], [m] if m.contains("`nokey`") && !m.contains("`bad`")), "{biblatex}: {said:?}");
        assert!(found.iter().filter(|r| r["code"] == "undefined-citation").all(|r| r["category"] != "precision"));
        let found = lint("malformed-cite-lost", biblatex, body, brace);
        let said = said_of(&found);
        assert!(said.iter().any(|m| m.contains("`nokey`") && m.contains("swallows")), "{biblatex}: {said:?}");
        assert!(said.iter().all(|m| !m.contains("`bad`")), "{said:?}");
    }
}

fn said_of(found: &[Record]) -> Vec<String> {
    (found.iter())
        .filter(|r| r["code"] == "undefined-citation")
        .filter_map(|r| r["message"].as_str().map(str::to_string))
        .collect()
}

fn at(found: &[Record], code: &str) -> Vec<(u64, String)> {
    let of = found.iter().filter(|r| r["code"] == code);
    of.map(|r| (r["line"].as_u64().unwrap_or_default(), r["message"].as_str().unwrap_or_default().to_string()))
        .collect()
}

fn article(preamble: &str, body: &str) -> String {
    format!("\\documentclass{{article}}\n{preamble}\n\\begin{{document}}\n{body}\n\\end{{document}}\n")
}

const OAK: &str = "@misc{oak, title = {On Oaks}}\n";

#[test]
fn a_database_not_named_literally_is_judged_like_one_that_is() {
    if !crate::support::installed() {
        return;
    }
    let by_macro = "\\newcommand\\db{refs}";
    let by_parameter = "\\newcommand\\books[1]{\\bibliographystyle{plain}\\bibliography{#1}}";
    let embedded = "\\begin{filecontents}{own.bib}\n@misc{oak, title = {On Oaks}}\n\\end{filecontents}";
    let style = "\\cite{oak}\n\\cite{elm}\n\\bibliographystyle{plain}\n";
    for (name, preamble, body, code, line, said) in [
        ("macro", by_macro, format!("{style}\\bibliography{{\\db}}"), "undefined-citation", 5, "`elm`"),
        ("parameter", by_parameter, "\\cite{oak}\n\\cite{elm}\n\\books{refs}".into(), "undefined-citation", 5, "`elm`"),
        ("embedded", embedded, format!("{style}\\bibliography{{own}}"), "undefined-citation", 7, "`elm`"),
        (
            "misspelled",
            "\\newcommand\\db{ref}",
            format!("{style}\\bibliography{{\\db}}"),
            "missing-database",
            7,
            "`ref.bib`",
        ),
        (
            "twice",
            by_macro,
            format!("{style}\\bibliography{{refs,\\db}}"),
            "duplicate-bibliography-load",
            7,
            "refs.bib",
        ),
    ] {
        let found = folder(&format!("named-{name}"), &article(preamble, &body), &[("refs.bib", OAK)]);
        let told = at(&found, code);
        assert!(
            matches!(&told[..], [(l, m)] if *l == line && m.contains(said) && !m.contains("oak")),
            "{name}: {found:#?}"
        );
        assert!(found.iter().all(|r| r["code"] != code || r["category"] != "precision"), "{name}: {found:#?}");
        assert_eq!(at(&found, "undefined-citation").len(), usize::from(name != "misspelled"), "{name}: {found:#?}");
    }
}

#[test]
fn an_entry_written_by_the_document_is_judged_where_it_stands() {
    let written = "\\begin{filecontents}[overwrite]{own.bib}\n@article{oak,\n  author = {A. Birch},\n  title = {On Oaks}\n}\n\\end{filecontents}";
    let body = "\\cite{oak}\n\\bibliographystyle{plain}\n\\bibliography{own}";
    let found = folder("embedded-field", &article(written, body), &[]);
    let told = at(&found, "bibliography-entry-missing-field");
    if crate::support::installed() {
        assert!(matches!(&told[..], [(3, m)] if m.contains("`oak`") && m.contains("journal")), "{found:#?}");
    }
}

/// biblatex manual § 3.8.1: biber opens the name `\addbibresource` gives as it stands.
#[test]
fn biber_adds_no_extension_to_a_database() {
    if !crate::support::installed() {
        return;
    }
    let preamble = "\\usepackage{biblatex}\\addbibresource{refs.bib}\\addbibresource{more}";
    let beside = [("refs.bib", OAK), ("more.bib", "@misc{elm, title = {On Elms}}\n")];
    let found = folder("biber-extension", &article(preamble, "\\cite{oak}\\printbibliography"), &beside);
    let told = at(&found, "missing-database");
    assert!(matches!(&told[..], [(2, m)] if m.contains("`more`")), "{found:#?}");
}

#[test]
fn a_bibliography_call_biblatex_rejects_loads_nothing() {
    if !crate::support::installed() {
        return;
    }
    let preamble =
        "\\usepackage{biblatex}\\addbibresource{refs.bib}\\newcommand\\finish{\\clearpage\\bibliography{refs}}";
    let found = folder("rejected-load", &article(preamble, "\\cite{oak}\n\n\\finish"), &[("refs.bib", OAK)]);
    assert!(at(&found, "duplicate-bibliography-load").is_empty(), "{found:#?}");
    assert_eq!(at(&found, "bibtex-command-under-biblatex").len(), 1, "{found:#?}");
}

/// BibTeX compares keys without case (bibtex.web, `lower_case` before each hash), biber with it.
#[test]
fn keys_are_compared_as_the_tool_compares_them() {
    if !crate::support::installed() {
        return;
    }
    let twice = "@misc{Oak, title = {A}}\n@misc{oak, title = {B}}\n";
    for (biblatex, repeated) in [(false, 1), (true, 0)] {
        let found = lint("case-entries", biblatex, "\\cite{Oak}", twice);
        assert_eq!(at(&found, "duplicate-bibliography-entry").len(), repeated, "{biblatex}: {found:#?}");
        assert_eq!(at(&found, "uncited-bibliography-entry").len(), 1 - repeated, "{biblatex}: {found:#?}");
        let found = lint("case-cite", biblatex, "\\cite{OAK}", OAK);
        assert_eq!(at(&found, "undefined-citation").len(), 1 - repeated, "{biblatex}: {found:#?}");
    }
    let found = lint("case-mismatch", false, "\\cite{oak}\n\\cite{Oak}", OAK);
    let told = at(&found, "undefined-citation");
    assert!(
        matches!(&told[..], [(4, m)] if m.contains("`Oak`") && m.contains("keeps the spelling `oak`")),
        "{found:#?}"
    );
}

#[test]
fn a_command_in_a_year_and_the_preamble_reach_the_bbl() {
    if !crate::support::installed() {
        return;
    }
    let bib = "@preamble{\"\\providecommand{\\noopsort}[1]{}\"}\n@book{oak, author = {A. Birch}, title = {Oaks}, publisher = {P}, year = {\\noopsort{2001}2003}}\n";
    let found = lint("noopsort", false, "\\cite{oak}\n\\cite{elm}", bib);
    let raised = found.iter().filter(|r| r["message"].as_str().is_some_and(|m| m.contains("noo")));
    assert_eq!(raised.count(), 0, "{found:#?}");
    assert!(found.iter().any(|r| r["message"].as_str().is_some_and(|m| m.contains("elm"))), "{found:#?}");
}

/// biblatex manual § 2.2.3: biber takes each of an entry's `ids` for its key.
#[test]
fn biber_answers_to_the_aliases_of_an_entry() {
    if !crate::support::installed() {
        return;
    }
    let bib = "@misc{oak, title = {On Oaks}, ids = {quercus, tree}}\n";
    for (biblatex, lost) in [(true, 0), (false, 1)] {
        let found = lint("aliases", biblatex, "\\cite{tree}", bib);
        assert_eq!(at(&found, "undefined-citation").len(), lost, "{biblatex}: {found:#?}");
        assert_eq!(at(&found, "uncited-bibliography-entry").len(), lost, "{biblatex}: {found:#?}");
    }
}

#[test]
fn a_key_from_a_macro_of_another_file_is_cited() {
    if !crate::support::installed() {
        return;
    }
    let body = "\\cite{\\tree}\n\\bibliographystyle{plain}\n\\bibliography{refs}";
    let beside = [("refs.bib", OAK), ("keys.tex", "\\newcommand\\tree{elm}\n")];
    let found = folder("key-elsewhere", &article("\\input{keys}", body), &beside);
    let told = at(&found, "undefined-citation");
    assert!(matches!(&told[..], [(4, m)] if m.contains("`elm`")), "{found:#?}");
}

#[test]
fn a_language_is_no_key_and_a_key_may_equal_an_option() {
    if !crate::support::installed() {
        return;
    }
    for (name, source) in [
        ("main", article("\\usepackage[main=ngerman,english]{babel}", "Wort")),
        ("input", article("\\input{keys}", "Wort")),
        ("later", article("\\usepackage[ngerman]{babel}", "\\begin{otherlanguage}{english}a\\end{otherlanguage}")),
    ] {
        let found = folder(&format!("language-{name}"), &source, &[("keys.tex", "\\usepackage[ngerman]{babel}\n")]);
        let text = |r: &Record, field: &str| r.get(field).and_then(|v| v.as_str()).unwrap_or_default().to_string();
        let of_keys = |code: &str| ["citation", "bib", "label", "reference"].iter().any(|k| code.contains(k));
        let keyed =
            |r: &&Record| of_keys(&text(r, "code")) && ["ngerman", "english"].contains(&text(r, "name").as_str());
        let told: Vec<&Record> = found.iter().filter(keyed).collect();
        assert!(told.is_empty(), "{name}: {told:#?}");
    }
    let source =
        article("\\usepackage[draft]{graphicx}", "\\cite{draft}\n\\bibliographystyle{plain}\n\\bibliography{refs}");
    let found = folder("option-key", &source, &[("refs.bib", OAK)]);
    assert!(matches!(&at(&found, "undefined-citation")[..], [(4, m)] if m.contains("`draft`")), "{found:#?}");
}

#[test]
fn a_copy_of_bibliography_loads_the_database() {
    for load in ["bibliography", "usedatabase"] {
        let source = format!(
            "\\documentclass{{article}}\n\\let\\usedatabase\\bibliography\n\\begin{{document}}\n{}\n\
             \\bibliographystyle{{plain}}\n\\{load}{{refs}}\n\\end{{document}}\n",
            cite(&["noyear"])
        );
        let found = folder(
            &format!("copy-{load}"),
            &source,
            &[("refs.bib", "@article{noyear, author={A}, title={T}, journal={J}}\n")],
        );
        if crate::support::installed() {
            assert!(!keys(&found, MISSING).is_empty(), "{load}: {found:?}");
        }
    }
}

#[test]
fn an_undefined_command_cites_nothing_whatever_its_name() {
    if !crate::support::installed() {
        return;
    }
    let found = lint("unknown-cite", false, "\\cite{a}\n\\mycitefoo{nokey}\n", "@misc{a, title={A}}\n");
    let message = |r: &&Record| r["message"].as_str().unwrap_or_default().contains("nokey");
    assert_eq!(found.iter().filter(message).count(), 0, "{found:?}");
}

#[test]
fn a_whole_entry_set_by_any_command_needs_no_list() {
    let bib = "@book{oak,author={A. Oak},title={Trees},year={2000},date={2000}}\n";
    let own = "\\newbibmacro{entire}{\\usedriver{}{\\thefield{entrytype}}}\n\
               \\DeclareCiteCommand{\\entire}{}{\\usebibmacro{entire}}{}{}\n";
    let rows = [
        ("unlisted", "", "", "\\cite{oak}", 1),
        ("bibtex", "[backend=bibtex]", "", "\\cite{oak}", 1),
        ("full", "", "", "\\fullcite{oak}", 0),
        ("own", "", own, "\\entire{oak}", 0),
        ("absent", "", "", "\\fullcite{gone}", 0),
    ];
    for (name, options, preamble, body, expected) in rows {
        let source = format!(
            "\\documentclass{{article}}\n\\usepackage{options}{{biblatex}}\n\
             \\addbibresource{{refs.bib}}\n{preamble}\\begin{{document}}\n{body}\n\\end{{document}}\n"
        );
        let found = folder(&format!("unprinted-{name}"), &source, &[("refs.bib", bib)]);
        if !crate::support::installed() {
            return;
        }
        let lacking = |r: &&Record| r["message"].as_str().is_some_and(|m| m.contains("lists it"));
        let listed = found.iter().filter(lacking).count();
        assert_eq!(listed, expected, "{name}: {found:#?}");
    }
}

#[test]
fn a_leap_day_is_a_date_in_a_leap_year() {
    for (date, fits) in [("2000-02-29", true), ("2024-02-29", true), ("2001-02-29", false), ("1900-02-29", false)] {
        let bib = format!("@book{{oak,author={{A. Oak}},title={{Trees}},date={{{date}}}}}\n");
        let found = lint(&format!("leap-{date}"), true, "\\cite{oak}", &bib);
        if found.is_empty() && !crate::support::installed() {
            return;
        }
        let bad = keys(&found, "invalid-bibliography-field-value");
        assert_eq!(bad.is_empty(), fits, "{date}: {bad:?}");
    }
}
