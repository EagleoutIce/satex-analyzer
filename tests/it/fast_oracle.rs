//! A document analysed with `cfg.fast` on and off must leave the same analysis.

use std::path::PathBuf;

use crate::support::installed;
use satex::analysis::graph::VertexTag;
use satex::analysis::machine::{Analysis, Machine};
use satex::engine::builtins::OccKind;
use satex::project::config::{Cache, Config};

fn fnv(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf29ce484222325, |h, b| (h ^ u64::from(*b)).wrapping_mul(0x100000001b3))
}

fn digest(a: &Analysis) -> Vec<String> {
    let name = |i: usize| a.interner.name(satex::engine::tex::Sym(i as u32));
    let mut rows: Vec<String> = (0..a.interner.len()).map(|i| format!("name|{i}|{}", name(i))).collect();
    rows.extend(crate::determinism::rows(a));
    rows.extend(crate::determinism::facts(a));
    let bytes = |what: &str, b: postcard::Result<Vec<u8>>| format!("{what}|{:x}", fnv(&b.expect("serializable")));
    let mut types: Vec<String> = a.facts.types.iter().map(|(at, ty)| format!("type|{at:?}|{ty:?}")).collect();
    types.sort();
    rows.extend(types);
    // By place, as the order inside a hash map tells in which order its rows came.
    let mut names: Vec<String> = a.facts.csnames.iter().map(|(at, role)| format!("csname|{at:?}|{role:?}")).collect();
    names.extend(a.facts.slots.iter().map(|(at, slots)| format!("slots|{at:?}|{slots:?}")));
    names.sort();
    rows.extend(names);
    rows.push(bytes("shapes", postcard::to_allocvec(&a.facts.shapes)));
    rows.push(bytes("vars", postcard::to_allocvec(&a.facts.vars)));
    rows.push(bytes("literals", postcard::to_allocvec(&a.facts.literals)));
    rows.push(bytes("groups", postcard::to_allocvec(&a.facts.groups)));
    rows.push(bytes("spaces", postcard::to_allocvec(&a.facts.spaces)));
    rows.push(format!("steps|{}", a.steps));
    rows.push(format!("limits|{:?}", a.limits.iter().map(|l| (l.key, l.count)).collect::<Vec<_>>()));
    rows.push(format!("paths|{}|{}", a.peak_paths, a.exhausted));
    rows.push(format!("memo|{:?}", &a.call_memo[..3]));
    let name = |v: &satex::analysis::graph::Vertex| a.interner.name(v.name).to_string();
    rows.extend(a.graph.vertices.iter().enumerate().map(|(i, v)| {
        format!("vertex|{i}|{}|{v:?}|{:?}", name(v), a.graph.outgoing(satex::engine::env::NodeId(i as u32)))
    }));
    let mut extents: Vec<String> = a.graph.extents().iter().map(|(at, line)| format!("extent|{at:?}|{line}")).collect();
    extents.sort();
    rows.extend(extents);
    let node = satex::engine::env::NodeId;
    rows.extend((0..a.graph.len()).filter_map(|i| Some(format!("maker|{i}|{}", a.graph.maker(node(i as u32))?.0))));
    rows.push(format!("reader|{:?}", a.graph.reader.map(|n| n.0)));
    rows.push(bytes("graph", postcard::to_allocvec(&a.graph)));
    rows.push(bytes("calls", postcard::to_allocvec(&a.calls)));
    rows.push(bytes("observed", postcard::to_allocvec(&a.observed)));
    rows
}

fn run(name: &str, source: &str, fast: bool) -> Analysis {
    run_set(name, source, fast, |_| {})
}

fn run_set(name: &str, source: &str, fast: bool, set: impl Fn(&mut Config)) -> Analysis {
    let dir = crate::support::tmp_root().join(format!("satex-fast-oracle-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("cache")).expect("temporary directory");
    let mut cfg = Config {
        cache: Cache { dir: Some(dir.join("cache")), document: false, ..Default::default() },
        fast,
        ..crate::support::config()
    };
    set(&mut cfg);
    crate::support::seed_kernel(&cfg);
    let path: PathBuf = dir.join("doc.tex");
    std::fs::write(&path, source).expect("doc.tex");
    let analysis = Machine::analyze(source, Some(&path), &cfg);
    let _ = std::fs::remove_dir_all(&dir);
    analysis
}

fn agree(name: &str, source: &str) {
    agree_of(name, run(name, source, true), run(name, source, false));
}

fn agree_of(name: &str, a: Analysis, b: Analysis) {
    let (on, off) = (digest(&a), digest(&b));
    assert!(on.len() > 5, "{name}: the run left almost nothing to compare");
    if let Some(i) = (0..on.len().max(off.len())).find(|&i| on.get(i) != off.get(i)) {
        let cut = |s: Option<&String>| s.map(|s| s.chars().take(300).collect::<String>());
        panic!(
            "{name}: the fast tier changed the analysis at row {i}:\n on: {:?}\noff: {:?}\nrows before: {:#?}",
            cut(on.get(i)),
            cut(off.get(i)),
            (i.saturating_sub(4)..i).map(|k| cut(on.get(k))).collect::<Vec<_>>()
        );
    }
}

fn doc(preamble: &str, body: &str) -> String {
    format!("\\documentclass{{article}}\n{preamble}\n\\begin{{document}}\n{body}\n\\end{{document}}\n")
}

#[test]
fn macros_and_arguments_agree() {
    if !installed() {
        return;
    }
    let pre =
        "\\newcommand\\a[2]{[#1|#2]}\\def\\b#1.#2;{\\a{#2}{#1}}\\def\\c{\\b x.y;\\b{1}.2;}\\def\\undefd{\\nowhere}";
    agree("macros", &doc(pre, "\\a{p}{q} \\c \\c \\undefd"));
}

#[test]
fn expandafter_agrees() {
    if !installed() {
        return;
    }
    let pre = "\\def\\x{\\y}\\def\\y#1{(#1)}\\def\\z{ab}";
    agree(
        "expandafter",
        &doc(pre, "\\expandafter\\y\\x\\expandafter\\expandafter\\expandafter\\y\\z \\edef\\w{\\noexpand\\x\\x}"),
    );
}

#[test]
fn conditionals_agree() {
    if !installed() {
        return;
    }
    let pre = "\\newcount\\n \\n=3 \\def\\t{\\ifnum\\n>2 yes\\else no\\fi}\\def\\u#1{\\if#1a A\\else\\ifx#1b B\\else C\\fi\\fi}";
    let body = "\\t \\u a\\u b\\u c \\ifdefined\\t D\\fi \\ifcsname t\\endcsname E\\else F\\fi \\ifnum\\n=\\numexpr\\n+0\\relax G\\fi";
    agree("conditionals", &doc(pre, body));
}

#[test]
fn csname_agrees() {
    if !installed() {
        return;
    }
    let pre = "\\def\\p{foo}\\expandafter\\def\\csname \\p bar\\endcsname{BAR}";
    agree(
        "csname",
        &doc(pre, "\\csname \\p bar\\endcsname \\csname undefinedone\\endcsname \\ifdefined\\undefinedone X\\fi"),
    );
}

#[test]
fn edef_agrees() {
    if !installed() {
        return;
    }
    let pre =
        "\\newcount\\k \\k=7 \\def\\q{Q}\\edef\\e{\\q\\the\\k\\number\\k\\string\\q\\noexpand\\q}\\xdef\\g{\\e\\e}";
    agree("edef", &doc(pre, "\\e \\g"));
}

#[test]
fn counts_and_groups_agree() {
    if !installed() {
        return;
    }
    let pre = "\\newcount\\n \\newdimen\\d \\def\\show{\\the\\n,\\the\\d;}";
    let body = "\\n=1 \\d=2pt \\show {\\n=5 \\global\\d=3pt \\advance\\n by 2 \\show \\begingroup\\n=9 \\show\\endgroup\\show}\\show";
    agree("groups", &doc(pre, body));
}

#[test]
fn a_package_load_agrees() {
    if !installed() {
        return;
    }
    let pre = "\\usepackage{xcolor}\\usepackage[margin=2cm]{geometry}\\newcommand\\hl[1]{\\textcolor{red}{#1}}";
    agree("package", &doc(pre, "\\hl{x} \\textbf{y} \\section{S}\\label{s}\\ref{s}"));
}

#[test]
fn a_loop_the_user_wrote_agrees() {
    if !installed() {
        return;
    }
    let pre = "\\count1=0 \\def\\a{x}\\def\\b{y}\\def\\m#1#2{\\ifx#1#2\\else\\fi}\n\\def\\l{\\edef\\x{\\the\\count1}\\m\\a\\b\\advance\\count1 1 \\ifnum\\count1<40 \\expandafter\\l\\fi}";
    agree("loop", &doc(pre, "\\l \\ifnum\\count1=40 done\\else\\ifodd\\count1 odd\\fi\\fi"));
}

#[test]
fn calls_the_memo_would_keep_agree() {
    if !installed() {
        return;
    }
    let pre = "\\count1=0 \\def\\set#1{\\expandafter\\def\\csname k#1\\endcsname{#1}\\advance\\count1 1 }\\def\\get#1{\\csname k#1\\endcsname}\n\\def\\many{\\set a\\set b\\get a\\get b\\ifnum\\count1<60 \\expandafter\\many\\fi}";
    agree("memo", &doc(pre, "\\many \\set a \\get a \\the\\count1"));
}

#[test]
fn calls_the_memo_gave_up_on_agree() {
    let short = r"\def\add#1{\advance\count2 by #1 }\def\twice#1{\add{#1}\add{#1}}";
    let long = r"\def\fill#1{\count4=0 \loop\advance\count4 by 1 \ifnum\count4<80 \repeat\count6=#1 }";
    let body = [r"\add3\twice5", r"\fill7\add1", r"\begingroup\twice2\endgroup"].join("\n").repeat(40);
    agree("memo_gave_up", &doc(&format!("{short}\n{long}"), &body));
}

#[test]
fn calls_the_source_reads_on_between_agree() {
    let source = doc(r"\def\m{\n}\def\n{}\def\r{\m\m\m\m\m\m}", &"\\r\n".repeat(60));
    let of = |fast| run_set("reads_on", &source, fast, |c| c.limits.site_expansions = 16);
    agree_of("reads_on", of(true), of(false));
}

#[test]
fn arithmetic_at_the_head_agrees() {
    if !installed() {
        return;
    }
    let pre = "\\newcount\\n \\countdef\\c=5 \\c=7 \\count1=0 \\count2=2 \\count3=1 \\def\\one{1 }\\def\\r{\\count2 }\n\\def\\l{\\advance\\count1 1 \\advance\\c by -2 \\multiply\\count3 by 2 \\advance\\n\\count2 \\advance\\n by\\numexpr\\c+1\\relax\\divide\\n 3 \\advance\\count2 \\one{\\advance\\c 5 \\global\\advance\\n 1 }\\advance\\r\\r\\ifnum\\count1<45 \\expandafter\\l\\fi}\n\\def\\after{\\advance\\n 1 }";
    let body = "\\l \\the\\count1,\\the\\c,\\the\\count3,\\the\\n,\\the\\count2. \\afterassignment\\after\\advance\\n 2 \\divide\\n 0 \\advance\\count77 1 \\dimen0=1pt \\advance\\dimen0 by 2pt \\multiply\\count3 by 2147483647 \\the\\n,\\the\\count77,\\the\\dimen0,\\the\\count3";
    agree("arith", &doc(pre, body));
}

#[test]
fn counts_set_at_the_head_agree() {
    if !installed() {
        return;
    }
    let pre = "\\newcount\\n \\countdef\\c=5 \\count1=0 \\def\\two{2 }\\def\\x{\\relax}\n\\def\\l{\\c=\\count1 \\n\\c \\count2=\\numexpr\\n*2\\relax\\count3 \\two{\\n=9 \\global\\c-4 }\\count1=\\numexpr\\count1+1\\relax\\ifnum\\count1<45 \\expandafter\\l\\fi}\n\\def\\after{\\n=3 }";
    let body = "\\l \\the\\count1,\\the\\c,\\the\\count3,\\the\\n,\\the\\count2. \\afterassignment\\after\\n=2 \\count99=4 \\n=\\x 5 \\c=1pt \\the\\n,\\the\\count99,\\the\\c";
    agree("set", &doc(pre, body));
}

#[test]
fn paths_apart_join_where_they_meet() {
    if !installed() {
        return;
    }
    let pre = "\\newcount\\n \\def\\pick{\\n=\\pdfuniformdeviate 40 \\ifnum\\n<10 \\def\\x{a}\\else\\ifnum\\n<20 \\def\\x{b}\\else\\def\\x{c}\\fi\\fi\\ifodd\\n\\def\\y{o}\\else\\def\\y{e}\\fi}";
    let body = "\\pick\\x\\y \\pick\\x\\y \\edef\\z{\\ifnum\\n>5 \\x\\else\\y\\fi}\\z \\ifnum\\n=\\n\\relax same\\fi";
    agree("apart", &doc(pre, body));
}

#[test]
fn a_run_ends_where_a_call_ends() {
    if !installed() {
        return;
    }
    let pre = "\\countdef\\n=10 \\countdef\\k=11\n\\def\\bump{\\begingroup\\n=0 \\def\\step{\\advance\\n 1 \\ifnum\\n<300 \\expandafter\\step\\fi}\\step\n  \\expandafter\\endgroup\\expandafter\\k\\the\\n\\relax}";
    let body = "\\bump\\bump \\k=5 \\begingroup\\bump\\endgroup \\ifnum\\k=5 local\\else leaked\\fi \\the\\k";
    agree("tail", &doc(pre, body));
}

#[test]
fn a_conditional_closed_reaches_into_no_file() {
    if !installed() {
        return;
    }
    let pre = "\\newcount\\n \\chardef\\x=5 \\let\\y=a \\def\\t#1{\\ifnum\\n<1\\x#1\\else\\ifnum1>\\n\\y\\fi\\ifodd2\\x\\fi\\fi}\n\\def\\u{\\n=\\pdfuniformdeviate 9 \\advance\\n 20 }\n\\def\\w#1{\\edef\\z{\\ifnum#1<1\\x a\\else\\ifnum3>#1\\y\\fi b\\fi}}";
    let body = "\\n=3 \\t a\\t b\\t c \\u\\t a\\u\\t b\\u\\t c \\w 5\\w 6\\w{\\n}\\w{\\n}\\z";
    agree("ends", &doc(pre, body));
}

#[test]
fn a_font_compared_is_asked_whether_it_exists() {
    if !installed() {
        return;
    }
    agree("font", &doc("", "\\textbf{b} {\\itshape i \\large l} \\expandafter\\ifx\\the\\font\\nullfont n\\fi"));
}

#[test]
fn pgfmath_arms_meet_again() {
    if !installed() {
        return;
    }
    agree("pgfarms", include_str!("../fixtures/documents/pgfmath_count_signed/main.tex"));
}

#[test]
fn relax_at_a_commands_head_does_what_the_main_loop_does() {
    if !installed() {
        return;
    }
    let pre = "\\newcount\\n \\let\\r\\relax \\def\\a{\\relax\\r\\iftrue\\relax\\fi\\relax}\n\\def\\b#1{\\relax#1\\relax\\a\\r}\n\\def\\l{\\advance\\n 1 \\relax\\ifnum\\n<9 \\relax\\expandafter\\l\\fi\\relax}";
    let body = "\\a\\a\\b{x}\\b{y}\\b{\\a} of\\relax fi f\\r i \\l\\n=0 \\l $a\\relax^b\\r_c$\n\\immediate\\relax\\write-1{w}\\global\\relax\\def\\g{}\\expandafter\\relax\\a\n\\halign{#\\cr\\relax a\\cr\\r\\noalign{}b\\cr}\\edef\\e{\\relax\\a\\noexpand\\a}\\e\\b\\e";
    agree("relax", &doc(pre, body));
}

#[test]
fn certain_commands_typed_in_a_file_agree() {
    if !installed() {
        return;
    }
    agree(
        "typed",
        &doc(
            "\\newcount\\n \\newdimen\\d \\def\\a#1{[#1]}\\def\\w#1.{(#1)}",
            "\\relax\\relax \\relax  \\relax\n\\n=5 \\relax \\relax  \\relax \\begingroup \\endgroup \\advance\\n by 1 \\advance\\n by-2\\relax\\advance\\n by 3\n\\relax\n\
             \\d=1.5pt \\advance\\d by 2pt\\relax \\let\\b=\\a \\let\\c= x\\def\\e{y}\\def\\f#1{\\e#1}\\relax% \\relax\n\
             \\a{1}\\w 2.\\f3\\e\\e \\a\n{4}\\w 5\n6.\n\n\\rel^^61x\\relax^^5crelax\\n=1^^32 \\the\\n\n\
             {\\catcode`\\x=12 \\let\\rela\\relax\\relax}\\relax x{\\catcode`\\@=11 \\def\\p@q{z}\\p@q}\\relax\n\
             {\\endlinechar=`\\x \\relax\n\\let\\relaxx\\relax \\rela\n}\\undefinedname\\relax\n\\number\\n",
        ),
    );
}

#[test]
fn calls_typed_in_a_file_agree() {
    if !installed() {
        return;
    }
    let pre = "\\newcount\\n \\def\\z{}\\def\\one#1{}\\def\\two#1#2{#2#1}\\long\\def\\lng#1{[#1]}\\def\\put#1{\\advance\\n #1 }\
               \\def\\look{\\two a}\\def\\op{\\begingroup}\\def\\cl{\\endgroup}\\def\\na{\\nb\\nb}\\def\\nb{\\z\\one}\\outer\\def\\out{}";
    let line = "\\z\\z \\one{ab}\\one x\\one {a{b}c}\\one\\relax\\one\\new\\two{p}q\\two  {p} {q}\\put{1}\\look b\\op\\put2\\cl\\na{u}{v}w\n\
                \\one\n{a}\\one{a\nb}\\one{a% }\n}\\one{^^41}\\one~\\two~{a~b}\\lng{a\\par b}\\lng\\par$\\one{x}\\two{a}{_b}$\\z% \\z\n\\z\n\n";
    let body = format!("{}\\the\\n\\one{{a\\par}}\\z\\one\\out\\z\\two{{a}}", line.repeat(14));
    agree("typedcalls", &doc(pre, &body));
    let no_memo = |cfg: &mut Config| cfg.limits.call_memo_steps = 0;
    let source = doc(pre, &body);
    agree_of(
        "typednomemo",
        run_set("typednomemo", &source, true, no_memo),
        run_set("typednomemo", &source, false, no_memo),
    );
}

#[test]
fn counts_written_with_digits_agree() {
    if !installed() {
        return;
    }
    let pre = "\\newcount\\n \\def\\five{5}\\def\\a{\\count2=7\\relax\\advance\\n by -3 \\multiply\\n 2{}\\divide\\count2  by 2\\n=\\five\\count3=1\\five}\n\\def\\l{\\advance\\n 1 \\ifnum\\n<9 \\expandafter\\l\\fi}";
    let body = "\\a\\a\\n=0 \\l\\the\\n\\count1=\\n \\global\\advance\\count1 by 1 \\count255=4\\count9999999=1 \\advance\\count1 by\\pdfuniformdeviate 9 \\ifnum\\count1>4 a\\else b\\fi\\count4=9\\afterassignment\\a\\count5=0\\a";
    agree("countsdigits", &doc(pre, body));
}

#[test]
fn certain_calls_at_the_head_agree() {
    if !installed() {
        return;
    }
    let pre = "\\newcount\\n \\def\\a#1#2{#2#1}\\def\\d#1.#2;{[#1|#2]}\\long\\def\\p#1{#1}\\def\\s#1{#1}\n\\def\\b{\\a x{yz}\\d 1.2;\\d{a.b}.c;\\a}\\def\\l{\\advance\\n 1 \\a{\\ifnum\\n<5 }{}\\expandafter\\l\\fi}\n\\def\\u{\\ifnum\\pdfuniformdeviate 2=0 \\a\\else\\d\\fi}";
    let body = "\\b q r\\b{s}t \\n=0 \\l\\p{a\\par b}\\s{c}\\a{\\u}{.}x;\\b\\b\\a\\d u.v;\\a";
    agree("certaincalls", &doc(pre, body));
}

#[test]
fn certain_definitions_at_the_head_agree() {
    if !installed() {
        return;
    }
    let pre = "\\newcount\\n \\def\\m{\\let\\x\\relax\\let\\y= \\x\\def\\z#1#2{#2{#1}}\\gdef\\w{\\z ab}\\begingroup\\let\\x=y\\def\\v{\\x}\\endgroup}\n\\def\\o{\\let\\u\\undefinedname\\def\\t}\\def\\l{\\advance\\n 1 \\def\\q{\\n}\\ifnum\\n<5 \\expandafter\\l\\fi}";
    let body = "\\m\\w\\x\\y\\o{t}\\t\\n=0 \\l\\q\\edef\\p{\\the\\n}\\p\\let\\r\\pdfuniformdeviate\\m";
    agree("certaindefs", &doc(pre, body));
}

#[test]
fn certain_characters_agree() {
    if !installed() {
        return;
    }
    let pre = "\\newcount\\n \\def\\m{x}\\def\\w{office fluff AV To{\\bfseries Wa}\\relax ab\\m cd\\par ef\\hbox{gh}ij$k$l\\kern1pt}\n\\def\\l{\\advance\\n 1 xy\\ifnum\\n<5 \\expandafter\\l\\fi}";
    let body = "\\w\\w\\n=0 \\noindent\\l\\par\\setbox0\\hbox{\\w}\\the\\wd0 \\w";
    agree("certainchars", &doc(pre, body));
}

#[test]
fn dimensions_written_with_digits_agree() {
    if !installed() {
        return;
    }
    let pre = "\\newdimen\\d \\def\\pt{pt}\\def\\a{\\d=1.5pt\\relax\\advance\\d by -2,25 cm \\dimen2=3 PT\\multiply\\d 3 \\divide\\dimen2 by 2\\d=1em \\dimen3=1truept \\d=2\\pt\\the\\d}";
    let body = "\\a\\a\\d=4pt\\the\\d\\advance\\dimen2 1sp\\the\\dimen2";
    agree("dimensdigits", &doc(pre, body));
}

#[test]
fn certain_commands_across_lists_agree() {
    if !installed() {
        return;
    }
    let pre = "\\newcount\\n \\def\\a#1#2{(#1#2)}\\def\\b{\\a x}\\def\\c{\\n=}\\def\\e{\\expandafter\\a\\b}\n\\def\\l{\\advance\\n 1 {\\b y}\\expandafter\\relax\\ifnum\\n<5 \\expandafter\\l\\fi}";
    let body = "\\b z\\e w\\c 4 \\the\\n\\n=0 \\l\\expandafter\\a\\expandafter{\\the\\n}v{\\bfseries\\b{}}\\b\\par";
    agree("certainacross", &doc(pre, body));
}

#[test]
fn certain_expanded_definitions_and_prefixes_agree() {
    if !installed() {
        return;
    }
    let pre = "\\newcount\\n \\def\\e{e\\f}\\def\\f{\\relax f}\\protected\\def\\p{P}\\def\\a#1{(#1)}\n\\def\\m{\\edef\\x{a\\e\\noexpand\\e\\unexpanded{\\e#}\\p{\\e}}\\xdef\\y{\\x\\e}\\global\\def\\z{z}\\global\\n=3 \\global\\advance\\n by 2 \\global\\let\\w\\e\\futurelet\\v\\relax\\e}\n\\def\\o{\\edef\\x{\\the\\n\\a b}\\edef\\u{\\csname e\\endcsname}\\futurelet\\v\\pdfuniformdeviate}";
    let body = "\\m\\x\\y\\z\\w\\the\\n\\begingroup\\m\\endgroup\\x\\y\\z\\o\\x\\u $a{b}{\\e}^{2}$\\global\\e\\par";
    agree("certainedef", &doc(pre, body));
}

#[test]
fn certain_tail_calls_over_two_lists_agree() {
    if !installed() {
        return;
    }
    let pre = "\\newcount\\n \\def\\c{\\d\\edef}\\def\\d#1#2#3#4{#1#2{#3#4}}\\def\\x{x}\\def\\y{y}\n\\def\\l{\\c\\z\\x\\y\\advance\\n 1 \\ifnum\\n<5 \\expandafter\\l\\fi}\\def\\e{\\c\\w\\x}";
    let body = "\\n=0 \\l\\z\\e\\y\\w\\par";
    agree("certaintail", &doc(pre, body));
}

#[test]
fn heads_refused_by_meaning_across_lists_agree() {
    if !installed() {
        return;
    }
    let pre = "\\newcount\\n \\def\\a#1{(#1)}\\def\\g{\\begingroup}\\def\\b{\\expandafter\\begingroup\\a}\n\\def\\l{\\advance\\n 1 \\expandafter\\ifx\\csname r\\the\\n\\endcsname\\relax\\ifnum\\n<5 \\expandafter\\l\\fi\\fi}";
    let body = "\\n=0 \\l\\g x\\endgroup\\b y\\endgroup\\edef\\e{{a{\\the\\n}}\\a{b}}\\e\\iftrue\\expandafter\\fi\\relax c\\par";
    agree("refusedheads", &doc(pre, body));
}

#[test]
fn bodies_read_in_runs_agree() {
    if !installed() {
        return;
    }
    let pre = "\\newtoks\\t \\t={a\\q#}\\def\\q{Q}\\protected\\def\\p{P}\\def\\l{}\\def\\end@{\\q}\\def\\o{\\expandafter\\q\\q}\\def\\br{{\\q}\\iffalse{\\fi}}";
    let body = "\\edef\\a{\\the\\t\\q\\unexpanded{\\q\\p}\\p\\o\\o}\\xdef\\l{\\l\\q}\\xdef\\l{\\l\\q}\\edef\\b{\\o{\\q}\\expandafter\\noexpand\\q}\\def\\mk{\\edef\\c{\\detokenize\\expandafter{\\q\\q}\\q}}\\mk\\mk\\expandafter\\gdef\\csname z\\expandafter\\endcsname\\expandafter{}\\a\\b\\c\\l";
    agree("bodies", &doc(pre, body));
}

#[test]
fn numbers_read_in_runs_agree() {
    if !installed() {
        return;
    }
    let pre = "\\newcount\\n \\newdimen\\d \\font\\f=cmr10 at 11.5pt \\fontdimen8\\f=7sp \\def\\one{1}\\def\\r{\\one\\relax}\\def\\w#1{\\number\\fontdimen\\numexpr#1\\relax\\f}";
    let body = "\\n=\\r \\n=\\one\\one\\relax \\n=-\\one\\advance\\n by\\one\\one \\n=\\d \\n=\\fontdimen8\\f \\edef\\a{\\w{7+1}\\w2\\number\\fontdimen1\\f}\\ifnum\\w8=7 A\\else B\\fi\\count\\one\\one=\\number\\n \\a\\the\\count11";
    agree("numbers", &doc(pre, body));
}

#[test]
fn recursion_in_scans_agrees() {
    if !installed() {
        return;
    }
    let pre = "\\def\\rep#1{\\ifnum#1>0 x\\expandafter\\rep\\expandafter{\\number\\numexpr#1-1\\relax}\\fi}\\def\\nest#1{\\ifnum#1>0 (\\nest{\\numexpr#1-1\\relax})\\fi}\\newcount\\n \\def\\take{\\n=1}\\def\\outer#1{\\edef\\u{\\rep{#1}\\nest{9}}\\take}";
    agree("recursion", &doc(pre, "\\edef\\a{\\rep{300}}\\outer{40}2\\relax\\outer{40}3\\relax\\outer{41}4 \\u\\a"));
}

#[test]
fn operands_not_expanded_agree() {
    if !installed() {
        return;
    }
    let pre = "\\let\\lx=x \\def\\q{Q}\\def\\nq{\\noexpand\\q}\\def\\c#1#2{\\ifcat\\noexpand#1\\noexpand#2T\\else F\\fi\\if\\noexpand#1#2T\\else F\\fi}";
    let body = "\\edef\\a{\\c\\q\\relax\\c\\lx x\\c ab\\c\\undefinedone\\q\\ifcat\\nq\\relax T\\fi\\c~~}\\a";
    agree("noexpanded", &doc(pre, body));
}

#[test]
fn numbers_in_numbers_are_cut_alike() {
    if !installed() {
        return;
    }
    let chain = "\\number".repeat(2000);
    let body = format!("\\edef\\k{{{chain}7}}\\k\\def\\a{{\\number\\a}}\\a");
    agree("nestednumbers", &doc("", &body));
}

#[test]
fn commands_one_after_another_agree() {
    if !installed() {
        return;
    }
    let many = "\\relax ".repeat(1500);
    let body = format!(
        "\\def\\r{{\\relax\\relax\\relax}}\\def\\w{{f\\relax i\\relax\\relax\\r}}\\w\\r\\w
\\def\\g{{\\global\\relax\\relax\\def\\k{{1}}\\relax\\relax}}{{\\g}}\\k
\\def\\n{{\\noexpand\\relax\\relax\\expandafter\\relax\\r\\relax}}\\n\\edef\\m{{\\n}}\\m
$a\\relax\\relax^\\relax b\\r$ \\halign{{#\\relax\\relax&\\relax#\\cr a\\r&b\\relax\\relax\\cr\\relax\\relax}}
\\def\\long{{{many}}}\\long\\r\\long
\\newcount\\c \\def\\l{{\\relax\\relax\\relax\\advance\\c1 \\relax\\relax\\ifnum\\c<900 \\relax\\relax\\expandafter\\l\\fi\\relax\\relax}}\\l
{{\\global\\c=-7 \\relax}}\\count2 - 12 \\advance\\count2 by -3\\relax{{\\global\\let\\z=\\r\\z}}
\\halign{{#&#\\cr{{\\c=4 a}}\\relax{{b}}&{{\\relax{{c}}}}\\cr}}\\def\\e{{\\c=\\count2 \\c\\count2\\c5\\relax\\c 12345678901 \\relax{{\\relax}}{{{{}}\\relax}}}}\\e\\e
\\afterassignment\\r\\c=3\\relax\\relax\\r \\let\\relay\\relax \\def\\q{{\\relay\\relay{{\\let\\relay\\r\\relay\\relay}}\\relay\\relay}}\\q\\q"
    );
    agree("inplace", &doc("", &body));
}

#[test]
fn tokens_put_back_are_read_in_runs_alike() {
    agree(
        "put-back",
        &doc(
            r"\newskip\sk\newcount\n
\def\pl{pl\ifnum\n>2 a\else b\fi}\def\one{1pt}\def\empty{}
\def\look{\futurelet\next\seen}\def\seen{\ifx\next*\expandafter\star\else\expandafter\plain\fi}
\def\star#1{\advance\n by 1 \number\n}\def\plain{\ifx\next\relax r\else\ifx\next\empty e\else p\fi\fi}
\def\after{\afterassignment\look\n=\number\n}",
            r"\sk=\one\pl\sk=\one p\empty\pl\sk=\one plus \one\pl \the\sk
\look*\look\relax\look\empty\look\pl\look\look*
{\aftergroup\look\aftergroup*\aftergroup\pl}\after*\after\empty
\edef\x{\romannumeral-`0\pl\number\n\empty\pl}\x
\look*\look*\look*\pl
\def\two#1#2{[#1|#2]}\expandafter\two\noexpand\pl\pl \edef\y{\expandafter\noexpand\noexpand\pl\pl}\y
\def\none{}\def\all{\edef\y{\expandafter\two\noexpand\pl\pl}\y \edef\y{\expandafter\none\noexpand\pl\pl}\y
\edef\y{\expandafter\ifx\noexpand\pl\relax a\else b\fi}\y \edef\y{\romannumeral\expandafter\none\noexpand\pl}\y
\edef\y{\number\expandafter\none\noexpand 12 }\y \edef\y{\expandafter\expandafter\noexpand\pl\pl}\y}\all\all
\expandafter\look\noexpand\pl\expandafter\ifx\noexpand\pl\relax a\else b\fi\expandafter\pl\noexpand\pl",
        ),
    );
}

#[test]
fn a_package_read_in_runs_is_kept_and_served_alike() {
    if !installed() {
        return;
    }
    let package = r"\ProvidesPackage{own}
\newcount\own \own=3 \newcount\left@
\def\same{\ifx\before\relax r\else\ifx\before\@empty e\else\ifx\before\twin t\else o\fi\fi\fi}
\def\twin{x}\edef\kept{\same\same}\edef\num{\ifnum\own<\outer@ less\else more\fi\ifnum 4=\own a\fi}
\def\pick#1#2{\ifx#1#2\expandafter\@firstoftwo\else\expandafter\@secondoftwo\fi}
\pick\before\twin{\def\found{twin}}{\def\found{other}}\pick\twin\found{\def\no{}}{\def\yes{}}
\def\step{\advance\left@1 \ifnum\left@<6 \expandafter\step\fi}\step
\edef\job{\jobname}\def\test#1#2\stop{\ifx#1d\def\first{d}\else\def\first{#1}\fi\def\rest{#2}}
\expandafter\test\job\stop \ifnum\time>700 \def\late{\number\time}\else\def\late{no}\fi
\edef\sum{\number\own\romannumeral\left@\ifodd\outer@ odd\fi}\@for\x:=a,b,c\do{\expandafter\let\csname z\x\endcsname\own}
\newtoks\text@ \text@{a\same}\def\cur{\the\text@}\def\cnt{\the\own}\edef\all{\cur\cur-\cnt\cnt\expandafter\empty\cur}
\newcommand\after{}
";
    let dir = crate::support::tmp_root().join(format!("satex-fast-oracle-load-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temporary directory");
    std::fs::write(dir.join("own.sty"), package).expect("own.sty");
    let path = dir.join("doc.tex");
    let run = |cache: &str, before: &str, fast: bool| {
        let cfg = Config {
            cache: Cache { dir: Some(dir.join(cache)), document: false, ..Default::default() },
            fast,
            ..crate::support::config()
        };
        crate::support::seed_kernel(&cfg);
        let source = format!(
            "\\documentclass{{article}}\n{before}\n\\usepackage{{own}}\n\\begin{{document}}\n\
             \\kept\\num\\found\\first\\rest\\late\\sum\\after\\undefinedcommand\n\\end{{document}}\n"
        );
        std::fs::write(&path, &source).expect("doc.tex");
        digest(&Machine::analyze(&source, Some(&path), &cfg))
    };
    let one = r"\def\before{x}\newcount\outer@ \csname outer@\endcsname=5 ";
    let one = one.replace("\\newcount\\outer@ \\csname", "\\expandafter\\newcount\\csname outer@\\endcsname \\csname");
    let (two, three) = (one.replace("{x}", "{y}"), one.replace("=5", "=2"));
    let built = [run("full", &one, false), run("tier", &one, true)];
    let same = |a: &[String], b: &[String], what: &str| {
        let at = a.iter().zip(b).position(|(x, y)| x != y).unwrap_or(a.len().min(b.len()));
        let off: Vec<_> = a.iter().zip(b).skip(at.saturating_sub(3)).take(4).collect();
        assert!(a == b, "{what}, row {at}: {} and {} rows, {off:#?}", a.len(), b.len());
    };
    same(&built[0], &built[1], "a load read in full and in runs");
    for (state, before) in [("as it was", &one), ("with a macro changed", &two), ("with a count changed", &three)] {
        let full = run("full", before, false);
        same(&full, &run("tier", before, true), &format!("served {state}, each from its own"));
        same(&full, &run("full", before, true), &format!("{state}, the tier from a load read in full"));
        same(&full, &run("tier", before, false), &format!("{state}, in full from a load read in runs"));
        let text = |rows: &[String]| {
            rows.iter().filter(|r| r.contains("kept") || r.contains("found")).cloned().collect::<Vec<_>>()
        };
        let alone = run(&format!("alone-{}", state.len()), before, false);
        same(&text(&full), &text(&alone), &format!("{state}, served and read"));
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn choices_over_unknown_values_in_a_loop_agree() {
    if !installed() {
        return;
    }
    let pre = r"\newcount\free \free=\pdfuniformdeviate 100 \newcount\kept \newcount\turn
\def\seta{}\def\setb{\kept=\free \advance\kept 3 }
\def\setc{\ifnum\free>50 \def\size{big}\else\def\size{small}\fi}
\def\setd{\iftrue\fi\ifodd\free \def\size{odd}\else\def\size{even}\fi}
\def\pick#1{\csname set#1\endcsname}\pick a\pick a
\def\rounds#1{\turn=0 \loop\pick#1\advance\turn 1 \ifnum\turn<6 \repeat}
";
    for name in ["b", "c", "d"] {
        let uses = format!("\\rounds {name}\\typeout{{\\the\\kept\\size}}");
        agree(&format!("choice-pre-{name}"), &doc(&format!("{pre}{uses}"), "x"));
        agree(&format!("choice-body-{name}"), &doc(pre, &format!("\\pick a\\pick a\\pick a {uses}\n{uses} x")));
    }
}

#[test]
fn scans_begun_in_the_tier_and_parted_later_agree() {
    agree(
        "parted-scan",
        &doc(
            r"\newcount\n\newcount\k\def\w{ab\number\k c}",
            r"\n=\pdfuniformdeviate 3 \def\c{\ifnum\n>1 x\else y\fi}
\edef\a{\w\w\c\w\c}\a \edef\b{\w\romannumeral\ifnum\n=1 1\else 2\fi\w}\b
\expandafter\def\csname n\number\k\c z\endcsname{1}\csname n0xz\endcsname
\k=1\ifcase\n 2\or3\else4\fi\relax \number\k\c
\k=0 \loop\edef\a{\w\ifnum\k<\n \c\else\w\fi}\a\advance\k by 1 \ifnum\k<6 \repeat
\def\r#1{\edef\a{\w\ifnum#1>\n \w\else\c\fi}\a\ifnum#1>0 \expandafter\r\expandafter{\number\numexpr#1-1}\fi}\r5",
        ),
    );
}

#[test]
fn calls_that_end_in_front_of_a_command_agree() {
    agree(
        "ends-in-front",
        &doc(
            r"\newcount\n\newcount\m \def\a{\advance\n by 1 }\def\b{\a\a}\def\c#1{\b\def\z{#1}}
\def\g{\begingroup\a\def\y{1}\endgroup}\def\e{\csname a\endcsname}\def\f{\ifnum\n>9 \n=0 \fi}
\def\all{\a\b\c{x}\g\e\f\expandafter\a\csname b\endcsname\iftrue\a\fi\a}",
            r"\all\all\all \loop\all\advance\m by 1 \ifnum\m<8 \repeat
\n=\pdfuniformdeviate 20 \m=0 \loop\all\f\g\f\advance\m by 1 \ifnum\m<8 \repeat
\def\r#1{\a\b\ifnum#1>0 \expandafter\r\expandafter{\number\numexpr#1-1}\fi}\r7\a\f x",
        ),
    );
}

/// `\futurelet` gives the call and the token behind it back in one list, and `\expandafter` in the call then gives back
/// its last `\fi` in front of that token.
#[test]
fn calls_given_back_with_what_follows_agree() {
    agree(
        "given-back",
        &doc(
            r"\newcount\n\def\long{\n=0 \loop\advance\n by 1 \ifnum\n<40 \repeat}
\def\yes{\long\futurelet\next\done}\def\no{\long\def\next{n}}\def\done{\relax}
\def\look{\ifx\next x\expandafter\yes\else\expandafter\no\fi}\def\peek{\futurelet\next\look}",
            r"\peek y\peek x\peek y\peek x\peek y\peek x",
        ),
    );
}

#[test]
fn names_formed_at_a_commands_head_agree() {
    agree(
        "head-names",
        &doc(
            r"\usepackage{xcolor}\definecolor{mine}{rgb}{1,0,0}\newcount\n \def\p{fo}\def\q#1{#1\p}
\def\foo{\n=3 }\def\use#1{\csname#1\endcsname}\def\fofo{\advance\n by 1 }",
            r"\csname\p o\endcsname \use{foo}\use{\q{\p}}\use{unknown}\use{n}=4 \use{ref}{here}\label{here}
\expandafter\def\csname\p x\endcsname{1}\expandafter\let\expandafter\z\csname\p x\endcsname
\expandafter\ifx\csname\p y\endcsname\relax\use{foo}\fi \edef\y{\use{n}\use{fox}\csname fox\endcsname}
\expandafter\csname\p o\endcsname \textcolor{mine}{x}\color{mine}\begin{center}x\end{center}
\n=0 \loop\csname fofo\endcsname\use{x\number\n}\ifnum\n<6 \repeat \csname a\n\endcsname x",
        ),
    );
}

#[test]
fn operations_given_up_halfway_at_a_lone_head_agree() {
    agree(
        "given-up",
        &doc(
            r"\newcount\n\newcount\k\newdimen\d \def\t{\iftrue1\else2\fi}\def\u{\ifnum\k=0 3\else4\fi}",
            r"\n=\pdfuniformdeviate 3 \d=7pt \def\go{\number\t\u\n\relax\romannumeral\t\number\d\relax
\expandafter\def\expandafter\x\expandafter{\number\t\n}\x
\ifnum\t\u\n>12 a\else b\fi \iftrue\ifnum\t\number\d<\t\n c\fi\else d\fi
\csname relax\iffalse\else\fi\endcsname\ifcase\iftrue0\else1\fi\n e\or f\fi
\number\iftrue\t\n\else5\fi\relax \string\iftrue\n\iffalse\fi}
\go\k=1 \go \iftrue\number\t\fi\n\relax \loop\number\t\fi\iftrue\relax\advance\k by 1 \ifnum\k<4 \repeat x",
        ),
    );
}

#[test]
fn effects_kept_up_to_a_last_word_agree() {
    let source = doc(
        r"\newcount\n \def\two#1#2{\n=#1 \advance\n by #2 }\def\pick#1{\csname two\endcsname}",
        r"\def\w{\def\z{1}\def\y{\z\z}\advance\n by 1 \iftrue\expandafter\two\else\fi}
\def\v{\def\z{1}\let\y\z\advance\n by 1 \iftrue\expandafter\two\fi}
\w12\w12\w12\w12\v34\v34\v34\v34 \def\u#1{\w#1\v#1}\u{{1}{2}}\u{{1}{2}}\u{{1}{2}}\the\n",
    );
    let low = |cfg: &mut Config| cfg.limits.call_memo_steps = 5;
    let of = |fast| run_set("last-word", &source, fast, low);
    agree_of("last-word", of(true), of(false));
}

#[test]
fn plain_runs_in_scans_agree() {
    if !installed() {
        return;
    }
    let long = "ab 1^_&x".repeat(60);
    let pre = format!(
        "\\def\\q{{Q}}\\def\\t{{{long}}}\\def\\r{{r\\q r}}\\def\\i{{\\ifx\\q\\relax no\\else y\\fi}}\\def\\w#1{{\\csname n#1\\r n\\endcsname}}\\protected\\def\\p{{P}}"
    );
    let body = "\\edef\\a{xy\\q zz{in{n}er\\t}~\\t\\p q\\i\\i end}\\edef\\b{\\a\\a}\\w{abc}\\w{a b}\\expandafter\\def\\csname long name\\endcsname{z}\\csname long name\\endcsname\\count1=12\\ifnum\\count1=123\\else 4\\fi\\the\\count1\\relax";
    agree("plainruns", &doc(&pre, body));
    for limit in [100, 481, 1000] {
        let set = |cfg: &mut Config| cfg.limits.expansion_tokens = limit;
        let source = format!("{pre}\\edef\\a{{x\\t\\q\\t}}\\edef\\b{{\\a\\q}}\\b\\bye");
        agree_of("plainlimit", run_set("plainlimit", &source, true, set), run_set("plainlimit", &source, false, set));
    }
}

#[test]
fn arguments_across_copies_agree() {
    if !installed() {
        return;
    }
    let pre = "\\def\\q{Q}\\def\\a#1#2{[#2|#1]}\\def\\d#1.#2;{<#2#1>}";
    let body: String = [30, 60, 61, 62, 63, 64, 65, 1021, 1022, 1023, 1024, 1025, 1500]
        .iter()
        .map(|n| {
            let x = "x".repeat(*n);
            format!("\\def\\h{{\\expandafter\\a\\q}}\\def\\k{{\\expandafter\\d\\q}}\\def\\s{{\\h{{{x}}}\\k{x}.{x};}}\\s\\s\n\n")
        })
        .collect();
    agree("copies", &doc(pre, &body));
}

#[test]
fn alignments_in_alignments_keep_their_own_templates() {
    if !installed() {
        return;
    }
    let body = r"\setbox0\hbox{\halign{A#&B#&C#\cr 1&\vbox{\halign{D#&E#\cr 2&3\cr 4&\vbox{\halign{F#\cr 5\cr}}\cr}}&6\cr 7&8&9\cr}}\the\wd0 \wd1=\wd0
\begin{tabular}{l|r@{x}p{2cm}}a&b&\begin{tabular}{cc}c&d\\e&f\end{tabular}\\\multicolumn{2}{c}{g}&h\end{tabular}\box0";
    agree("nestedalign", &doc("", body));
}

#[test]
fn effects_kept_up_to_a_look_or_with_open_groups_agree() {
    let source = doc(
        r"\newcount\n \def\look{\futurelet\nx\seen}\def\seen{\ifx\nx x\advance\n by 1 \fi}",
        r"\def\w{\def\z{1}\def\y{\z\z}\advance\n by 1 \iftrue\expandafter\look\else\fi}
\def\v{\def\z{1}\let\y\z\begingroup\advance\n by 1 \def\z{2}\iftrue\expandafter\look\fi}
\def\u{\def\z{1}\let\y\z\begingroup\def\z{2}\iftrue\expandafter\ignorespaces\fi}
\def\t#1{\def\z{1}\let\y\z\edef\x{#1 w}\iftrue\expandafter\x\fi}\t{vu}\t{vu}{\t{vu}} \t{vu}
\w x\w x\w y\w z\v x\endgroup\v y\endgroup\v x\endgroup \u x\endgroup\u  y\endgroup\u z\endgroup \the\n",
    );
    let low = |cfg: &mut Config| cfg.limits.call_memo_steps = 5;
    let of = |fast| run_set("look", &source, fast, low);
    agree_of("look", of(true), of(false));
}

#[test]
fn names_a_written_line_defines_agree() {
    if !installed() {
        return;
    }
    let pre = r"\makeatletter
\newcommand\put@line[1]{\immediate\write\@auxout{#1}}\newcount\n
\def\keep@two#1#2{\expandafter\xdef\csname k@\ifx a#1a\else b\fi @#2\endcsname{#1}}
\def\keep@once#1{\@ifundefined{o@#1}{\expandafter\gdef\csname o@#1\endcsname{}}{\expandafter\gdef\csname t@#1\endcsname{}}}
\def\keep@all#1{\n=0 \loop\ifnum\n<3 \advance\n 1 \expandafter\gdef\csname l@#1\romannumeral\n\endcsname{}\repeat}
\newcommand\mine[1]{\put@line{\string\keep@two{a}{#1}}\put@line{\string\keep@once{#1}}\put@line{\string\keep@all{#1}}}
\newcommand\see[1]{\@nameuse{k@a@#1}\@nameuse{o@#1}\@nameuse{l@#1ii}}
\makeatother";
    let body = "\\mine{one}\\mine{two}\\mine{one}\\see{one}\\see{three}\\section{S}\\label{sec:s}\\ref{sec:s}\\cite{x}";
    agree("writtennames", &doc(pre, body));
    let a = run("writtennames", &doc(pre, body), true);
    let keys: Vec<&str> =
        a.facts.occurrences.iter().filter(|o| o.kind == OccKind::Label).map(|o| o.key.as_str()).collect();
    assert!(["one", "two", "sec:s"].iter().all(|k| keys.contains(k)), "{keys:?}");
}

#[test]
fn the_operand_of_the_belongs_to_the_call_that_writes_it() {
    if !installed() {
        return;
    }
    let pre = r"\newtoks\t\t={u}\newcount\n\n=5 \newdimen\d\d=2pt \newskip\s\def\q{Q}";
    for (i, operand) in [r"\t", r"\n", r"\d", r"\s"].iter().enumerate() {
        for (k, after) in ["", "\\relax"].iter().enumerate() {
            let body = format!(
                "\\def\\x{{a\\q\\the{operand}{after}}}\\x b \\def\\y{{\\q\\x}}\\y\\edef\\w{{\\x}}\n\\everymath{{\\q\\the{operand}{after}}}$x$"
            );
            let source = doc(pre, &body);
            let (on, off) = (run(&format!("the{i}{k}"), &source, true), run(&format!("the{i}{k}"), &source, false));
            for (tier, a) in [("on", &on), ("off", &off)] {
                let uses: Vec<_> = a
                    .graph
                    .vertices
                    .iter()
                    .filter(|v| v.tag == VertexTag::Use && a.interner.name(v.name) == &operand[1..] && v.span.line == 4)
                    .collect();
                assert!(!uses.is_empty(), "{operand}{after}, tier {tier}: no use of it");
                assert!(
                    uses.iter().all(|v| v.within.is_some()),
                    "{operand}{after}, tier {tier}: a use in no call: {uses:?}"
                );
            }
            agree_of(&format!("the{i}{k}"), on, off);
        }
    }
}

/// tex.web § 342: an `&` or `\cr` at the cell's own brace level brings the `v` part first.
#[test]
fn cells_read_in_runs_end_where_they_end() {
    if !installed() {
        return;
    }
    let pre = r"\outer\def\out{o}\newtoks\t\t={u&v}\def\q{Q}\def\a#1{[#1]}\def\two#1#2{<#1#2>}\def\next{n&m}\def\row{r\cr}\let\tab=&
\def\d#1;{(#1)}\def\b{{\bf x}}\def\open{\hbox\bgroup}\def\close{\egroup}\newcount\n
\def\look{\futurelet\x\seen}\def\seen{\ifx\x\undefined u\else s\fi}\def\u#1{\setbox1\hbox{\q#1}\box1 \expandafter\a\q}";
    let halign = |body: &str| {
        [
            r"#&#\cr",
            r"\u{z}#\q&\hfil\q\two{#}{\q}\cr",
            r"\hbox\bgroup\q{\it#}\egroup&$\q{#}$\cr",
            r"\q#&\expandafter\a\q{\q#}\cr",
            r"\ifnum1<2 #\else n\fi&\expandafter\hbox\expandafter{\q#}\cr",
        ]
        .iter()
        .map(|p| format!("\\setbox0\\vbox{{\\halign{{{p}{body}}}}}\\the\\wd0 \\box0\n\n"))
        .collect::<String>()
    };
    let rows = [
        r"\a\q&\two\q\q\cr\q&\b\cr",
        r"\a{1&2}&{\a\q}\cr\next\cr\q\tab\q\cr",
        r"\ifnum1=2 x&y\else z\fi&\iftrue\a b\else&\fi\cr",
        r"\look&\look\cr\look a&\look{b}\cr",
        r"\the\t\cr\expandafter\a\csname q\endcsname&\csname cr\endcsname \q&\q\row",
        r"\edef\y{\q\a\q}\y&\n=1\advance\n2 \number\n\cr\number1&\number2\cr",
        r"\d\q;&\d a;\cr\def\z{\q\q}\z\z&\let\z\q\z\cr",
        r"\hbox{\a\q\vbox{\halign{##\cr\q\cr\a\q\cr}}}&\q\cr\omit\q&\q\cr",
        r"\expandafter\a\expandafter{\q}&\string\q\cr\q\span\q\cr",
        r"\a\q&\q\cr\noalign{\a\q\global\n=3 \hrule}\q&\a\q\cr\noalign{}\omit\a\q\span\omit\q\cr",
        r"\a\q\out&\two\q\out\cr\q&\q\cr",
        r"\ifnum0`{=0\fi\a\q&\iffalse{\fi}\q\cr{\ifnum0=`}\fi\a\q&\q\cr",
        r"\n=\pdfuniformdeviate 5 \ifnum\n<2 \a\q&\else\q&\fi\two\q\q\cr\q&\number\n\cr",
    ];
    for (i, row) in rows.iter().enumerate() {
        agree(&format!("cells{i}"), &doc(pre, &halign(row)));
    }
    let latex = r"\begin{tabular}{l|r@{\q}p{2cm}}\a\q&\two ab&\q\q\\\multicolumn{2}{c}{\a\q}&\q\end{tabular}
\begin{tabular}{cc}\begin{tabular}{r}\a\q\\\two{\q}{&}\end{tabular}&\a{\q}\\\hline\a\q&\two ab\end{tabular}";
    agree("cellslatex", &doc(pre, latex));
    let align = r"\begin{align}\a x&=\two ab\\\frac{\q}{2}&=2\label{e}\end{align}\begin{align}\a x&=\two ab\\\frac{\q}{2}&=2\end{align}";
    agree("cellsalign", &doc(&format!("\\usepackage{{amsmath}}{pre}"), align));
}

fn reports_of(a: &Analysis) -> Vec<String> {
    let said =
        |r: &String| r.starts_with(|c: char| c.is_ascii_uppercase()) || r.starts_with("def|") || r.starts_with("occ|");
    crate::determinism::rows(a).into_iter().filter(said).collect()
}

fn kept_effects_differ(name: &str, source: &str, watch: &str) -> Option<String> {
    let of = |on: bool| run_set(name, source, true, move |cfg| cfg.limits.call_memo_steps = if on { 5 } else { 0 });
    let (on, off) = (of(true), of(false));
    if on.call_memo[1] == 0 {
        return Some(format!("{name}: no call was replayed, the test pins nothing"));
    }
    let (seen, was) = (crate::support::last_body(&on, watch), crate::support::last_body(&off, watch));
    if seen != was || (!watch.is_empty() && seen.is_empty()) {
        return Some(format!("{name}: \\{watch} reads {seen:?} with replays, {was:?} without"));
    }
    let (a, b) = (reports_of(&on), reports_of(&off));
    let cut = |s: Option<&String>| s.map(|s| s.chars().take(200).collect::<String>());
    let first = (0..a.len().max(b.len())).find(|&i| a.get(i) != b.get(i))?;
    Some(format!(
        "{name}: reports differ at row {first}:\n with: {:?}\n  without: {:?}",
        cut(a.get(first)),
        cut(b.get(first))
    ))
}

#[test]
fn a_replayed_call_leaves_what_its_run_leaves() {
    let note = r"\def\note{\xdef\seen{\seen\the\count1,\the\count2,\the\count3,\the\count4,\the\count5,\the\count31,\the\toks12,\the\toks13,\the\dimen151;}}";
    let writes = [
        r"\count31=#1 \count1=\count31 \advance\count1 by 1 ",
        r"\toks12={a#1}\dimen151=#1pt ",
        r"\begingroup\count4=#1 \toks13={b}\endgroup ",
        r"\global\count5=#1 ",
        r"\begingroup\global\count5=#1 \endgroup ",
        r"\count3=7 \count3=0 ",
    ];
    let all: String = writes.concat();
    let mut sources: Vec<(String, String)> =
        writes.iter().enumerate().map(|(i, w)| (format!("write{i}"), w.to_string())).collect();
    sources.push(("all".into(), all));
    let mut differing = Vec::new();
    for (name, w) in sources {
        // Kept effects start at 5 steps, hence the padding.
        let call = format!(r"\def\w#1{{{w}\count9=1 \count9=2 \count9=3 \count9=4 \count9=5 }}{note}");
        let body = r"\w1\note\w2\note\w1\note\w2\note".repeat(4);
        differing.extend(kept_effects_differ(&name, &doc(&format!(r"\def\seen{{}}{call}"), &body), "seen"));
    }
    assert!(differing.is_empty(), "{}", differing.join("\n"));
}

#[test]
fn replayed_generated_sections_report_what_their_runs_report() {
    if !installed() {
        return;
    }
    let differing = kept_effects_differ("blind", &doc(r"\usepackage{blindtext}", &"\\Blinddocument\n".repeat(3)), "");
    assert_eq!(differing, None);
}

#[test]
fn names_formed_inside_operations_agree() {
    if !installed() {
        return;
    }
    let pre = r"\usepackage{xcolor}\definecolor{mine}{rgb}{1,0,0}\newcount\n \n=4 \def\ab{AB}\def\p{b}\def\b{B}
\def\c#1{\csname a#1\endcsname}\expandafter\def\csname v1\endcsname{one}\expandafter\let\csname k\endcsname\n";
    let body = r"\def\go#1{\edef\x{\c\p\c{\csname p\endcsname}\csname v\number1\endcsname\c{new#1}}\x
\ifnum\csname k\endcsname<5 a\else b\fi \number\csname k\endcsname\relax
\edef\y{\expandafter\string\csname v1\endcsname\expandafter\expandafter\expandafter\string\csname\p\endcsname}\y
\edef\z{\expandafter\ifx\csname ab\endcsname\relax\else d\fi\csname\expandafter\string\csname p\endcsname\endcsname}\z
\expandafter\def\csname v#1\endcsname{two}\expandafter\let\csname w#1\expandafter\endcsname\csname v#1\endcsname
\expandafter\ifx\csname u#1\endcsname\relax e\else f\fi \expandafter\ifx\csname v1\endcsname\relax g\else h\fi
\expandafter\ifx\csname m#1\expandafter\endcsname\csname v1\endcsname i\else j\fi \edef\t{\csname n#1\endcsname\csname n#1\endcsname}
\number\expandafter\ifx\csname o#1\endcsname\relax 1\else 2\fi\relax \ifnum\expandafter\ifx\csname q#1\endcsname\ab 1\else 2\fi>1 k\fi
\csname w#1\endcsname\csname label\endcsname{l#1}\textcolor{mine}{x}\unknown}
\def\unknown{\edef\r{\pdfuniformdeviate 2 }\csname v\p\r\endcsname
\expandafter\ifx\csname v\p\r\endcsname\relax a\else b\fi \edef\x{\csname\p v\c\p\r\endcsname}\x
\csname v\ifnum\n<5 \p\else q\fi\r\endcsname \edef\x{\csname v\iftrue\p\r\else q\fi\endcsname}\x}
\go1\go1\go2\go{n} \csname a\romannumeral\ifnum\csname k\endcsname=4 0 \fi b\endcsname";
    agree("inner-names", &doc(pre, body));
}

#[test]
fn dimensions_inside_operations_agree() {
    if !installed() {
        return;
    }
    let pre = r"\newdimen\d \d=3pt \newdimen\e \e=-5.25pt \newcount\n \n=4 \def\u{pt}";
    let body = r"\def\go#1{\ifdim\d>\e a\else b\fi \ifdim\d<0pt a\else b\fi \ifdim\d<0.001pt\relax a\else b\fi
\ifdim#1pt<2.5pt a\else b\fi \ifdim-\d=-3.0pt a\else b\fi \ifdim\d=3PT a\else b\fi \ifdim\d>1em a\else b\fi
\ifdim 2cm>\d c\fi \ifdim\d = 3 pt a\else b\fi \ifdim\d<12\u a\else b\fi \ifdim\d<16383.99999pt a\else b\fi
\edef\x{\the\d:\the\e:\ifdim\the\d<\the\e\space a\else b\fi}\x
\edef\y{\ifdim\d<\ifnum\n<5 1\else 2\fi pt a\else b\fi\ifdim.333333333333333333333pt<,5pt c\fi}\y
\advance\d by 0.7pt \e=-\d}
\go1\go1\go2\go3";
    agree("inner-dimensions", &doc(pre, body));
}
