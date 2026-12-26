//! `satex query clones` (crates/rules/src/linter/clones/tree.rs): code that stands in more than one package.

use std::path::{Path, PathBuf};

use serde_json::Value;

/// A macro package's code, about 200 tokens, whose names start with `prefix`.
fn code(prefix: &str) -> String {
    format!(
        "\\newif\\if{prefix}@open
\\newcount\\{prefix}@level
\\newcommand\\{prefix}@start[2]{{%
  \\global\\advance\\{prefix}@level by 1\\relax
  \\ifnum\\{prefix}@level>3 \\PackageError{{demo}}{{too deep}}{{}}\\fi
  \\expandafter\\xdef\\csname {prefix}@#1\\endcsname{{\\the\\{prefix}@level}}%
  \\begingroup\\leftskip=2em\\parindent\\z@ \\vbox\\bgroup #2\\par}}
\\newcommand\\{prefix}@stop{{%
  \\egroup\\endgroup
  \\ifx\\{prefix}@level\\undefined\\else\\global\\advance\\{prefix}@level by -1\\relax\\fi
  \\ifdim\\prevdepth>\\z@ \\kern-\\prevdepth\\fi\\ignorespaces}}
\\def\\{prefix}@show#1{{\\hbox to\\hsize{{\\hfil$\\vcenter{{\\hrule height 1pt\\hbox{{\\vrule\\strut#1\\vrule}}\\hrule}}$\\hfil}}}}
\\def\\{prefix}@all{{\\{prefix}@start{{a}}{{\\{prefix}@show{{b}}}}\\{prefix}@stop\\let\\{prefix}@next\\relax
  \\loop\\ifnum\\{prefix}@level>0 \\{prefix}@stop\\repeat\\{prefix}@next}}
"
    )
}

/// Code of its own for each package: no two share it.
fn filler(name: &str) -> String {
    let word = |i: usize| format!("{name}{}", (b'a' + i as u8) as char);
    (0..6)
        .map(|i| format!("\\def\\{}{{\\{}\\setbox\\{}=\\{}[{i}]}}\n", word(i), word(i + 1), word(i + 2), word(i + 3)))
        .collect()
}

struct Tree(PathBuf);

impl Drop for Tree {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

impl Tree {
    fn new(name: &str, files: &[(&str, Vec<u8>)]) -> Tree {
        let dir = crate::support::tmp_root().join(format!("satex-package-clones-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let tree = Tree(dir);
        files.iter().for_each(|(file, bytes)| tree.put(file, bytes));
        tree
    }

    fn put(&self, file: &str, bytes: &[u8]) {
        let path = self.0.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }

    fn run(&self, args: &[&str]) -> String {
        let out = crate::support::satex().current_dir(&self.0).args(["query", "clones"]).args(args).output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8(out.stdout).unwrap()
    }

    fn rows(&self, args: &[&str]) -> Vec<Value> {
        let out = self.run(&[args, &["--format", "json"]].concat());
        serde_json::from_str(&out).unwrap_or_else(|e| panic!("{e}: {out}"))
    }
}

fn of<'a>(rows: &'a [Value], kind: &str) -> Vec<&'a Value> {
    rows.iter().filter(|r| r["kind"] == kind).collect()
}

/// The packages of a row's places.
fn packages(row: &Value) -> Vec<&str> {
    row["places"].as_array().unwrap().iter().map(|p| p["package"].as_str().unwrap()).collect()
}

/// `alpha`'s package against one copy of it in `beta`, changed by `change`.
fn copied(name: &str, change: impl Fn(String) -> Vec<u8>) -> Vec<Value> {
    let tree = Tree::new(
        name,
        &[
            ("tree/alpha/alpha.sty", format!("{}{}", filler("alpha"), code("al")).into_bytes()),
            ("tree/beta/beta.sty", [filler("beta").into_bytes(), change(code("al"))].concat()),
            ("tree/gamma/gamma.sty", filler("gamma").into_bytes()),
        ],
    );
    tree.rows(&["tree"])
}

fn one_block(rows: &[Value]) -> &Value {
    let blocks = of(rows, "block");
    assert_eq!(blocks.len(), 1, "{rows:#?}");
    assert_eq!(packages(blocks[0]), ["alpha", "beta"]);
    blocks[0]
}

/// A block copied as it is shows with both places, whose lines hold it. Pins the line numbers: a
/// place off by one sends a maintainer to the wrong macro.
#[test]
fn a_copied_block_names_both_places() {
    let rows = copied("exact", String::into_bytes);
    let block = one_block(&rows);
    assert_eq!(block["differs"], "nothing");
    let lines = code("al").lines().count();
    let first = filler("alpha").lines().count() + 1;
    for place in block["places"].as_array().unwrap() {
        assert_eq!(place["line"], first);
        assert_eq!(place["end_line"], first + lines - 1);
    }
    assert!(of(&rows, "file").is_empty(), "the files differ");
}

/// A copy whose names got the new package's prefix is found, with the names counted: windows hold
/// command names, so a search for equal ones alone misses the most usual copy of all.
#[test]
fn a_renamed_copy_is_found() {
    let rows = copied("renamed", |c| c.replace("al@", "be@").into_bytes());
    let block = one_block(&rows);
    assert_eq!(block["differs"], "changed");
    assert!(block["places"][1]["changed"]["names"].as_u64().unwrap() >= 4, "{block}");
}

/// Changed values and an inserted line leave one copy, not two halves or none.
#[test]
fn changed_values_and_an_inserted_line_are_one_copy() {
    let rows = copied("values", |c| {
        c.replace("2em", "3em").replace("\\egroup\\endgroup", "\\egroup\\endgroup\n\\typeout{closed}").into_bytes()
    });
    let changed = &one_block(&rows)["places"][1]["changed"];
    assert_eq!((&changed["names"], &changed["values"], &changed["tokens"]), (&0.into(), &1.into(), &4.into()));
}

/// A part an expl3 package loads does not switch the syntax on itself, and its copy in a file that
/// does is the same code: read with `_` and `:` as other characters its names fell apart.
#[test]
fn an_expl3_part_is_read_as_expl3() {
    let code: String = ["first", "second", "third"]
        .iter()
        .enumerate()
        .map(|(i, n)| {
            let more = ["\\tl_trim_spaces:n {##1}", "\\int_eval:n { \\l_tmpa_int + 1 }", "\\use:c { x_##1 }"][i];
            format!(
                "\\cs_new_protected:Npn \\__demo_{n}:nn #1#2 {{\n  \\clist_map_inline:nn {{#1}} {{ \\seq_put_right:Nn \\l__demo_{n}_seq {{ {more} }} }}\n  \\bool_if:nT {{#2}} {{ \\__demo_{n}_end: }}\n}}\n"
            )
        })
        .collect();
    let tree = Tree::new(
        "expl",
        &[
            ("tree/alpha/alpha-part.def", code.clone().into_bytes()),
            ("tree/beta/beta.sty", format!("{}\\ExplSyntaxOn\n{code}\\ExplSyntaxOff\n", filler("beta")).into_bytes()),
        ],
    );
    assert_eq!(one_block(&tree.rows(&["tree"]))["differs"], "nothing");
}

/// Whole files: equal bytes, or equal but for comments, spaces, CRLF and Latin-1. An old editor's
/// line ends or encoding once made two files of one.
#[test]
fn whole_files_are_equal_but_for_comments_and_encoding() {
    let source = format!("{}\\def\\place{{Zürich}}\n", code("al"));
    let latin: Vec<u8> = source.chars().map(|c| c as u8).collect();
    let files = [
        ("tree/a/one.sty", source.clone().into_bytes()),
        ("tree/b/one.sty", source.clone().into_bytes()),
        ("tree/c/two.sty", source.replace('\n', " % note\r\n").into_bytes()),
        ("tree/d/three.sty", latin),
    ];
    let same = Tree::new("same", &files[..2]).rows(&["tree"]);
    assert_eq!(of(&same, "file")[0]["differs"], "identical");
    let tree = Tree::new("whole", &files);
    let rows = tree.rows(&["tree"]);
    let whole = of(&rows, "file");
    assert_eq!(whole.len(), 1, "{rows:#?}");
    assert_eq!((packages(whole[0]), &whole[0]["differs"]), (vec!["a", "b", "c", "d"], &"comments".into()));
    assert_eq!(of(&rows, "family")[0]["packages"], serde_json::json!(["a", "b", "c", "d"]));
}

/// A package's own variants and the `.dtx` its `.sty` came from are no copies, and `--within`
/// asks for the variants.
#[test]
fn one_package_is_no_copy_of_itself() {
    let head = "%% This is file `a.sty', generated with the docstrip utility.\n%% a.dtx  (with options: `package')\n";
    let tree = Tree::new(
        "within",
        &[
            ("tree/a/a.sty", format!("{head}{}", code("al")).into_bytes()),
            (
                "tree/a/a.dtx",
                format!("%    \\begin{{macrocode}}\n{}%    \\end{{macrocode}}\n", code("al")).into_bytes(),
            ),
            ("tree/a/a-old.sty", format!("{}{}", filler("old"), code("al")).into_bytes()),
            ("tree/b/b.sty", filler("b").into_bytes()),
        ],
    );
    let rows = tree.rows(&["tree"]);
    assert_eq!(rows.len(), 1, "{rows:#?}");
    assert_eq!(rows[0]["literate"], 1);
    assert_eq!(of(&tree.rows(&["tree", "--within"]), "block").len(), 1);
}

/// Tables of data, told by the few shapes their lines have, are no copies however long they are:
/// font shapes and character lists stand in hundreds of packages.
#[test]
fn tables_of_data_are_left_out() {
    let table: String =
        (0..90).map(|i| format!("\\DeclareCharacter{{{i}}}{{\\char{}x}}\n", (b'a' + i % 26) as char)).collect();
    let tree =
        Tree::new("tables", &[("tree/a/a.def", table.clone().into_bytes()), ("tree/b/b.def", table.into_bytes())]);
    let rows = tree.rows(&["tree"]);
    assert_eq!((rows.len(), &rows[0]["tables"]), (1, &2.into()), "{rows:#?}");
}

/// `satex query clones mine --against tree` reports what `mine` copies, not what the tree's packages
/// copy of each other, and in a TEXMF tree the package is the folder below the format's.
#[test]
fn against_asks_only_for_the_named_folder() {
    let tree = Tree::new(
        "against",
        &[
            ("texmf/tex/latex/alpha/sub/alpha.sty", code("al").into_bytes()),
            ("texmf/tex/generic/beta/beta.tex", format!("{}{}", filler("b"), code("al")).into_bytes()),
            ("texmf/tex/latex/other/o.sty", format!("{}{}", filler("o"), "\\x\\y".repeat(40)).into_bytes()),
            ("mine/mine.sty", filler("mine").into_bytes()),
        ],
    );
    let args = ["mine", "--against", "texmf"];
    assert_eq!(tree.rows(&args).len(), 1, "nothing is copied but within the tree");
    tree.put("mine/mine.sty", format!("{}{}", filler("mine"), code("my")).as_bytes());
    let rows = tree.rows(&args);
    let mut shared: Vec<String> = of(&rows, "packages").iter().map(|r| r["packages"].to_string()).collect();
    shared.sort();
    assert_eq!(shared, ["[\"alpha\",\"mine\"]", "[\"beta\",\"mine\"]"]);
    assert!(of(&tree.rows(&["texmf", "--package", "other"]), "packages").is_empty());
}

/// The report is the same with the kept hashes as without, with one thread as with eight, and an
/// edit of the same length shows: a stale entry would hide a copy.
#[test]
fn cache_and_threads_change_nothing() {
    let files: Vec<(String, Vec<u8>)> = (0..12)
        .map(|i| {
            let name = format!("p{}", (b'a' + i) as char);
            (format!("tree/{name}/{name}.sty"), format!("{}{}", filler(&name), code(&name)).into_bytes())
        })
        .collect();
    let files: Vec<(&str, Vec<u8>)> = files.iter().map(|(f, b)| (f.as_str(), b.clone())).collect();
    let tree = Tree::new("cache", &files);
    let run = |jobs: &str| tree.run(&["tree", "--all", "--set", jobs, "--set", "cache.dir=kept"]);
    let first = run("package_clones.jobs=1");
    assert!(Path::new(&tree.0).join("kept/clones").read_dir().unwrap().count() == 1);
    assert_eq!(first, run("package_clones.jobs=8"), "from the cache");
    assert_eq!(first, tree.run(&["tree", "--all", "--set", "cache.enabled=false"]), "without one");
    let blank = "\\q".repeat(code("pa").len() / 2);
    tree.put("tree/pa/pa.sty", format!("{}{blank:<1$}", filler("pa"), code("pa").len()).as_bytes());
    assert!(!run("package_clones.jobs=8").contains("pa/pa.sty"));
}

/// The text report names the commands' parts and how many windows were capped: nothing is left
/// out in silence.
#[test]
fn capped_windows_are_counted() {
    let files: Vec<(String, Vec<u8>)> = (0..6)
        .map(|i| {
            let name = format!("p{}", (b'a' + i) as char);
            (format!("tree/{name}/{name}.sty"), format!("{}{}", filler(&name), code("al")).into_bytes())
        })
        .collect();
    let files: Vec<(&str, Vec<u8>)> = files.iter().map(|(f, b)| (f.as_str(), b.clone())).collect();
    let tree = Tree::new("capped", &files);
    let out = tree.run(&["tree", "--set", "package_clones.partners=2"]);
    assert!(out.contains("in more than 2 places") && out.contains("copied blocks"), "{out}");
    assert!(!tree.run(&["tree"]).contains("in more than"));
}
