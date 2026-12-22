//! Plain TeX jobs the engine runs clean (or with the errors listed), satex against `pdftex` (plain
//! format): alignment preambles, `\valign`, and documents whose format only their ending or an input names.

/// One document: its files (the first is the main file) and the lines `pdftex` raises errors at.
struct Row {
    files: &'static [(&'static str, &'static str)],
    errors: &'static [u64],
}

const ROWS: &[Row] = &[
    // § 777: a macro in a preamble is stored, not expanded; `#` inside its braces splits u and v (§ 783)
    Row { files: &[("macro.tex", "\\def\\foo#1{[#1]}\n\\halign{\\foo{#}\\hfil&#\\cr a&b\\cr}\n\\bye\n")], errors: &[] },
    // §§ 324-325: the `u` part ends where its `{` is put back and read again, so the cell's `&` counts at level 0
    Row { files: &[("hbox.tex", "\\halign{\\hbox{#}\\cr a\\cr}\n\\bye\n")], errors: &[] },
    // a template macro whose argument runs to a delimiter in the `v` part
    Row {
        files: &[(
            "delimited.tex",
            "\\def\\refterm#1{\\reftermA #1:\\endmark}\n\\def\\reftermA#1:{[#1]\\futurelet\\next\\reftermB}\n\
             \\def\\reftermB#1\\endmark{\\ifx\\endmark\\next\\else\\fi}\n\
             \\setbox0\\vbox{\\halign{\\refterm{# style}\\hfil&\\hskip 1em(for #)\\hfil\\cr a&b\\cr}}\n\\bye\n",
        )],
        errors: &[],
    },
    // § 774: a `\valign` has a preamble too, periodic from its leading `&`; its cells are vertical lists
    Row {
        files: &[("valign.tex", "\\noindent\\valign\\bgroup&\\hbox to 1in{#\\hfil}\\cr a\\cr b\\cr\\egroup\n\\bye\n")],
        errors: &[],
    },
    // a `\valign`'s `\noalign` material is horizontal: `\vskip` there is the engine's error
    Row {
        files: &[("noalign.tex", "\\noindent\\valign{#\\cr a\\cr\n\\noalign{\\vskip1pt}b\\cr}\n\\bye\n")],
        errors: &[2],
    },
    // a plain document ending in TeX's own `\end`: ifpdf.sty takes its plain branch
    Row { files: &[("ifpdf.tex", "\\input ifpdf.sty\n\\ifpdf\n\\else\n\\fi\n\\end\n")], errors: &[] },
    // the ending stands in a macro file the document inputs
    Row {
        files: &[
            ("book.tex", "\\input bookmacros\n\\ifpdf\n\\else\n\\fi\nText.\n\\byebye\n"),
            ("bookmacros.tex", "\\input ifpdf.sty\n\\global\\let\\byebye = \\end\n"),
        ],
        errors: &[],
    },
];

/// Intuition: plain TeX documents must be read as the engine reads them. Each row is a document
/// `pdftex` runs with the errors listed; satex must raise errors on exactly those lines. Pins:
/// satex expanded a template's macro before its `#` (or counted the `u` part's last `{` after the
/// part ended) and reported "Misplaced &"; it ran a `\valign` preamble as text ("macro parameter
/// character #"); and it read a plain document ending in `\end` with LaTeX, whose `\end` wants an argument.
#[test]
fn plain_jobs_agree_with_the_engine() {
    if !crate::support::installed() {
        return;
    }
    let mut wrong = Vec::new();
    for row in ROWS {
        let main = row.files[0].0;
        let dir = crate::support::scratch_dir(crate::support::tmp_root().join(format!("plain-jobs-{main}")));
        std::fs::write(dir.join("satex.yaml"), "project:\n  ignore_other_configs: true\n").unwrap();
        for (name, text) in row.files {
            std::fs::write(dir.join(name), text).unwrap();
        }
        let out = crate::support::satex()
            .current_dir(&dir)
            .args(["lint", "--format", "json", "-f", main])
            .output()
            .expect("satex runs");
        let findings: Vec<serde_json::Value> = serde_json::from_slice(&out.stdout).unwrap_or_default();
        let mut errors: Vec<String> = (findings.iter())
            .filter(|f| f["severity"] == "error")
            .map(|f| format!("{}:{}", f["file"].as_str().unwrap_or_default(), f["line"]))
            .collect();
        errors.sort_unstable();
        errors.dedup();
        if errors != row.errors.iter().map(|l| format!("{main}:{l}")).collect::<Vec<_>>() {
            wrong.push(format!("{main}: error lines {errors:?}, the engine's {:?}: {findings:?}", row.errors));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}
