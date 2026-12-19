//! The differential oracle of the fast tier (`cfg.fast`): a document analysed with the tier on
//! and with it off must leave the same analysis. The tier is TeX's gullet on concrete token
//! lists, so it may only be cheaper, never different. Today it runs while the kernel is built,
//! so a document reads the shared kernel either way and these agree trivially. They gate the
//! stage that turns the tier on in documents: the first document where the tier binds an
//! argument, leaves a name or records otherwise than the full machine fails here.

use std::path::PathBuf;

use crate::support::installed;
use satex::analysis::graph::VertexTag;
use satex::analysis::machine::{Analysis, Machine};
use satex::engine::builtins::OccKind;
use satex::project::config::{Cache, Config};

/// FNV-1a of a byte string: a short stand-in for a serialized graph in a row.
fn fnv(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf29ce484222325, |h, b| (h ^ u64::from(*b)).wrapping_mul(0x100000001b3))
}

/// What a run leaves, as text: diagnostics in order, definitions, expansions and occurrences
/// in order (their counts included), the dependency graph and the call graphs.
fn digest(a: &Analysis) -> Vec<String> {
    // The names in the order they were numbered, first: one numbered early shifts all after it.
    let name = |i: usize| a.interner.name(satex::engine::tex::Sym(i as u32));
    let mut rows: Vec<String> = (0..a.interner.len()).map(|i| format!("name|{i}|{}", name(i))).collect();
    rows.extend(crate::determinism::rows(a));
    rows.extend(crate::determinism::facts(a));
    let bytes = |what: &str, b: postcard::Result<Vec<u8>>| format!("{what}|{:x}", fnv(&b.expect("serializable")));
    // The facts the rows above do not spell out, each as a sorted row or a digest of its own.
    let mut types: Vec<String> = a.facts.types.iter().map(|(at, ty)| format!("type|{at:?}|{ty:?}")).collect();
    types.sort();
    rows.extend(types);
    rows.push(bytes("shapes", postcard::to_allocvec(&a.facts.shapes)));
    rows.push(bytes("vars", postcard::to_allocvec(&a.facts.vars)));
    rows.push(bytes("literals", postcard::to_allocvec(&a.facts.literals)));
    rows.push(bytes("csnames", postcard::to_allocvec(&a.facts.csnames)));
    rows.push(bytes("slots", postcard::to_allocvec(&a.facts.slots)));
    rows.push(bytes("groups", postcard::to_allocvec(&a.facts.groups)));
    rows.push(bytes("spaces", postcard::to_allocvec(&a.facts.spaces)));
    rows.push(format!("steps|{}", a.steps));
    // What the run gave up or kept: a tier that hides a path's place from the others or a call's end
    // from its record shows here first.
    rows.push(format!("limits|{:?}", a.limits.iter().map(|l| (l.key, l.count)).collect::<Vec<_>>()));
    rows.push(format!("paths|{}|{}", a.peak_paths, a.exhausted));
    // Kept, replayed, steps saved. The fourth counts the names the ended records read: the work of
    // records, which a call the tier takes has none of.
    rows.push(format!("memo|{:?}", &a.call_memo[..3]));
    // Each vertex with its edges, so a difference names the site; then the rest of the graph.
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

/// Runs `source` as `doc.tex` in a project of its own, with the tier `fast`. Both runs share
/// the suite's seeded kernel and nothing else, so only the setting differs.
fn run(name: &str, source: &str, fast: bool) -> Analysis {
    run_set(name, source, fast, |_| {})
}

/// [`run`] with the settings `set` changes.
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

/// Fails when `source` leaves another analysis with the tier on than off, naming the first
/// differing row. The run must leave something to compare.
fn agree(name: &str, source: &str) {
    agree_of(name, run(name, source, true), run(name, source, false));
}

/// [`agree`] of the analysis `a` with the tier on and `b` with it off.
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

/// Wraps a body in a LaTeX document.
fn doc(preamble: &str, body: &str) -> String {
    format!("\\documentclass{{article}}\n{preamble}\n\\begin{{document}}\n{body}\n\\end{{document}}\n")
}

/// Intuition: plain macro calls with arguments, nested and recursive, are the bulk of what the
/// tier expands. Pins an argument bound with another delimiter or an expansion count that
/// depends on the tier.
#[test]
fn macros_and_arguments_agree() {
    if !installed() {
        return;
    }
    let pre =
        "\\newcommand\\a[2]{[#1|#2]}\\def\\b#1.#2;{\\a{#2}{#1}}\\def\\c{\\b x.y;\\b{1}.2;}\\def\\undefd{\\nowhere}";
    agree("macros", &doc(pre, "\\a{p}{q} \\c \\c \\undefd"));
}

/// Intuition: `\expandafter` reorders expansion, so a tier that expands too early or too late
/// binds another argument. Pins the order of expansion around `\expandafter` and `\noexpand`.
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

/// Intuition: a conditional decides which arm reads, and the skipped arm must not be seen at
/// all. Pins `\if`, `\ifx`, `\ifnum`, `\ifdefined` and `\ifcsname` choosing arms, and an
/// undecided one (an unknown count) that must leave both arms' effects.
#[test]
fn conditionals_agree() {
    if !installed() {
        return;
    }
    let pre = "\\newcount\\n \\n=3 \\def\\t{\\ifnum\\n>2 yes\\else no\\fi}\\def\\u#1{\\if#1a A\\else\\ifx#1b B\\else C\\fi\\fi}";
    let body = "\\t \\u a\\u b\\u c \\ifdefined\\t D\\fi \\ifcsname t\\endcsname E\\else F\\fi \\ifnum\\n=\\numexpr\\n+0\\relax G\\fi";
    agree("conditionals", &doc(pre, body));
}

/// Intuition: `\csname` builds a name from expanded tokens, and the name it leaves (defined or
/// `\relax`) is visible later. Pins a name built from a macro, and a lookup that must not
/// define the name for good.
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

/// Intuition: `\edef` expands as it stores, so its body is the tier's output made visible.
/// Pins `\edef`/`\xdef` bodies with `\the`, `\number`, `\string` and `\noexpand`.
#[test]
fn edef_agrees() {
    if !installed() {
        return;
    }
    let pre =
        "\\newcount\\k \\k=7 \\def\\q{Q}\\edef\\e{\\q\\the\\k\\number\\k\\string\\q\\noexpand\\q}\\xdef\\g{\\e\\e}";
    agree("edef", &doc(pre, "\\e \\g"));
}

/// Intuition: counts and dimensions are state the tier reads (`\the`, `\ifnum`) and the
/// machine writes, in groups that must restore them. Pins a read of a register after a local
/// assignment, a global one, and the group's end.
#[test]
fn counts_and_groups_agree() {
    if !installed() {
        return;
    }
    let pre = "\\newcount\\n \\newdimen\\d \\def\\show{\\the\\n,\\the\\d;}";
    let body = "\\n=1 \\d=2pt \\show {\\n=5 \\global\\d=3pt \\advance\\n by 2 \\show \\begingroup\\n=9 \\show\\endgroup\\show}\\show";
    agree("groups", &doc(pre, body));
}

/// Intuition: a package load runs real kernel and package code through the same tier, and
/// what it defines is the document's. Pins `\usepackage` with options, `\newcommand` from the
/// package and a use of what it defines.
#[test]
fn a_package_load_agrees() {
    if !installed() {
        return;
    }
    let pre = "\\usepackage{xcolor}\\usepackage[margin=2cm]{geometry}\\newcommand\\hl[1]{\\textcolor{red}{#1}}";
    agree("package", &doc(pre, "\\hl{x} \\textbf{y} \\section{S}\\label{s}\\ref{s}"));
}

/// Intuition: the micro benchmarks' shape, a tail-recursive loop the user wrote, runs mostly in
/// the tier once it expands in documents: calls at the head, `\ifnum` over a count, `\expandafter`
/// before `\fi`, `\ifx`, `\the` in `\edef`. Pins a call vertex, an expansion count, a
/// conditional's arms or a read the tier records otherwise than the full machine.
#[test]
fn a_loop_the_user_wrote_agrees() {
    if !installed() {
        return;
    }
    let pre = "\\count1=0 \\def\\a{x}\\def\\b{y}\\def\\m#1#2{\\ifx#1#2\\else\\fi}\n\\def\\l{\\edef\\x{\\the\\count1}\\m\\a\\b\\advance\\count1 1 \\ifnum\\count1<40 \\expandafter\\l\\fi}";
    agree("loop", &doc(pre, "\\l \\ifnum\\count1=40 done\\else\\ifodd\\count1 odd\\fi\\fi"));
}

/// Intuition: a call at a command's head is where the call memo keeps and replays effects. When the
/// tier expands such calls, the memo neither keeps nor replays them, yet the analysis must stay
/// the same. Pins a fact, vertex or call count that the memo leaves differently from the tier
/// once a head call repeats with the same arguments and defines and reads names.
#[test]
fn calls_the_memo_would_keep_agree() {
    if !installed() {
        return;
    }
    let pre = "\\count1=0 \\def\\set#1{\\expandafter\\def\\csname k#1\\endcsname{#1}\\advance\\count1 1 }\\def\\get#1{\\csname k#1\\endcsname}\n\\def\\many{\\set a\\set b\\get a\\get b\\ifnum\\count1<60 \\expandafter\\many\\fi}";
    agree("memo", &doc(pre, "\\many \\set a \\get a \\the\\count1"));
}

/// Intuition: a definition whose runs all stay short gets no kept effect, so its calls at a
/// command's head are the tier's. Those of one worth a record stay the call memo's.
/// Bug pinned: while the call memo was on, the tier refused every call at a command's head, also
/// of definitions the memo had given up on, and each of them ran through the full machine.
#[test]
fn calls_the_memo_gave_up_on_agree() {
    let short = r"\def\add#1{\advance\count2 by #1 }\def\twice#1{\add{#1}\add{#1}}";
    let long = r"\def\fill#1{\count4=0 \loop\advance\count4 by 1 \ifnum\count4<80 \repeat\count6=#1 }";
    let body = [r"\add3\twice5", r"\fill7\add1", r"\begingroup\twice2\endgroup"].join("\n").repeat(40);
    agree("memo_gave_up", &doc(&format!("{short}\n{long}"), &body));
}

/// Intuition: the same macro called line after line is no loop, TeX reads on between the calls, so
/// past `limits.site_expansions` of them nothing is cut and both tiers leave the same analysis.
#[test]
fn calls_the_source_reads_on_between_agree() {
    let source = doc(r"\def\m{\n}\def\n{}\def\r{\m\m\m\m\m\m}", &"\\r\n".repeat(60));
    let of = |fast| run_set("reads_on", &source, fast, |c| c.limits.site_expansions = 16);
    agree_of("reads_on", of(true), of(false));
}

/// Intuition: with `\advance` run by the tier, a loop's whole round is one run, and the write
/// must leave the vertex, the reads and the value the full machine's `\advance` leaves. Pins
/// the register forms (`\count`, `\countdef`, `\newcount`), `by`, operands from registers,
/// macros and `\numexpr`, `\global`, a group's restore, `\afterassignment`, and what the tier
/// must give back: an overflow, a division by zero, a register never set, a dimension.
#[test]
fn arithmetic_at_the_head_agrees() {
    if !installed() {
        return;
    }
    let pre = "\\newcount\\n \\countdef\\c=5 \\c=7 \\count1=0 \\count2=2 \\count3=1 \\def\\one{1 }\\def\\r{\\count2 }\n\\def\\l{\\advance\\count1 1 \\advance\\c by -2 \\multiply\\count3 by 2 \\advance\\n\\count2 \\advance\\n by\\numexpr\\c+1\\relax\\divide\\n 3 \\advance\\count2 \\one{\\advance\\c 5 \\global\\advance\\n 1 }\\advance\\r\\r\\ifnum\\count1<45 \\expandafter\\l\\fi}\n\\def\\after{\\advance\\n 1 }";
    let body = "\\l \\the\\count1,\\the\\c,\\the\\count3,\\the\\n,\\the\\count2. \\afterassignment\\after\\advance\\n 2 \\divide\\n 0 \\advance\\count77 1 \\dimen0=1pt \\advance\\dimen0 by 2pt \\multiply\\count3 by 2147483647 \\the\\n,\\the\\count77,\\the\\dimen0,\\the\\count3";
    agree("arith", &doc(pre, body));
}

/// Intuition: a count set at a command's head (`\\count1=5`, `\\c 5`, `\\n=\\c`) is the other
/// half of a loop's round, and the tier must leave the full machine's definition vertex, the
/// register's type at the name and the value. Pins both register forms with and without `=`,
/// values from registers, macros and `\\numexpr`, `\\global`, a group's restore, and what is
/// given back: a value that is no number, a register never named, `\\afterassignment`.
#[test]
fn counts_set_at_the_head_agree() {
    if !installed() {
        return;
    }
    let pre = "\\newcount\\n \\countdef\\c=5 \\count1=0 \\def\\two{2 }\\def\\x{\\relax}\n\\def\\l{\\c=\\count1 \\n\\c \\count2=\\numexpr\\n*2\\relax\\count3 \\two{\\n=9 \\global\\c-4 }\\count1=\\numexpr\\count1+1\\relax\\ifnum\\count1<45 \\expandafter\\l\\fi}\n\\def\\after{\\n=3 }";
    let body = "\\l \\the\\count1,\\the\\c,\\the\\count3,\\the\\n,\\the\\count2. \\afterassignment\\after\\n=2 \\count99=4 \\n=\\x 5 \\c=1pt \\the\\n,\\the\\count99,\\the\\c";
    agree("set", &doc(pre, body));
}

/// Intuition: an unknown number parts the run at each test, and the paths join where one steps
/// onto another's place, so with paths apart every step must be the full machine's. Pins the
/// tier running `\fi` and what follows in one run past the place a parked path waits at: the
/// paths never joined, the fork budget ran out and pgfmath reported a false "Missing number"
/// (pgfmathfunctions.base.code.tex, `documents::pgfmath_parses_a_signed_random_count_and_adds`).
#[test]
fn paths_apart_join_where_they_meet() {
    if !installed() {
        return;
    }
    let pre = "\\newcount\\n \\def\\pick{\\n=\\pdfuniformdeviate 40 \\ifnum\\n<10 \\def\\x{a}\\else\\ifnum\\n<20 \\def\\x{b}\\else\\def\\x{c}\\fi\\fi\\ifodd\\n\\def\\y{o}\\else\\def\\y{e}\\fi}";
    let body = "\\pick\\x\\y \\pick\\x\\y \\edef\\z{\\ifnum\\n>5 \\x\\else\\y\\fi}\\z \\ifnum\\n=\\n\\relax same\\fi";
    agree("apart", &doc(pre, body));
}

/// Intuition: a kept call's record ends where its text's input frame goes, so a run that reads on
/// past that end reads for the record what the caller reads after the call. Pins the tier
/// taking a loop's tail and the caller's next commands in one run: the loop's record held the
/// caller's reads and one replay less was made (`termination::a_kept_local_assignment_stays_in_its_group`).
#[test]
fn a_run_ends_where_a_call_ends() {
    if !installed() {
        return;
    }
    let pre = "\\countdef\\n=10 \\countdef\\k=11\n\\def\\bump{\\begingroup\\n=0 \\def\\step{\\advance\\n 1 \\ifnum\\n<300 \\expandafter\\step\\fi}\\step\n  \\expandafter\\endgroup\\expandafter\\k\\the\\n\\relax}";
    let body = "\\bump\\bump \\k=5 \\begingroup\\bump\\endgroup \\ifnum\\k=5 local\\else leaked\\fi \\the\\k";
    agree("tail", &doc(pre, body));
}

/// Intuition: a conditional the tier closes was read from a macro's text, so its end reaches into
/// no file, whatever the machine read last. Pins the tier closing a `\\fi` right after the call's
/// argument came from the file: the conditional got an extent down to the call's line, which the
/// full machine never notes. The numbers here end at names (`\\x`, `\\y`), whose meaning the tier
/// reads as `get_x_token` does. No case pins that read yet: a false test skips the name, and the
/// records here are not kept.
#[test]
fn a_conditional_closed_reaches_into_no_file() {
    if !installed() {
        return;
    }
    let pre = "\\newcount\\n \\chardef\\x=5 \\let\\y=a \\def\\t#1{\\ifnum\\n<1\\x#1\\else\\ifnum1>\\n\\y\\fi\\ifodd2\\x\\fi\\fi}\n\\def\\u{\\n=\\pdfuniformdeviate 9 \\advance\\n 20 }\n\\def\\w#1{\\edef\\z{\\ifnum#1<1\\x a\\else\\ifnum3>#1\\y\\fi b\\fi}}";
    let body = "\\n=3 \\t a\\t b\\t c \\u\\t a\\u\\t b\\u\\t c \\w 5\\w 6\\w{\\n}\\w{\\n}\\z";
    agree("ends", &doc(pre, body));
}

/// Intuition: `\\ifx` on a font whose file satex could not find asks whether the font exists, since
/// it may be `\\nullfont`, and a call kept over the test depends on that answer. Pins the tier
/// comparing the two meanings alone: every record around a font selection (`\\ifx\\font@name\\relax`
/// in the kernel's `\\pickup@font`) lacked the font's `exists` field among the names it read.
#[test]
fn a_font_compared_is_asked_whether_it_exists() {
    if !installed() {
        return;
    }
    agree("font", &doc("", "\\textbf{b} {\\itshape i \\large l} \\expandafter\\ifx\\the\\font\\nullfont n\\fi"));
}

/// Intuition: the arms of pgfmath's digit tests part the run many times over and meet again after
/// each `\\fi`, which only the full machine's single steps see. Pins the tier running while paths are
/// apart: the arms never met, the fork budget ran out and the parser reported "Missing number"
/// (the suite's `documents::pgfmath_parses_a_signed_random_count_and_adds`, its fixture read here).
#[test]
fn pgfmath_arms_meet_again() {
    if !installed() {
        return;
    }
    agree("pgfarms", include_str!("../fixtures/documents/pgfmath_count_signed/main.tex"));
}

/// Intuition: `\\relax` does nothing, but the main loop still ends the word before it, drops
/// `\\immediate`, begins an alignment's row and records the use, and a call's record ends
/// where its text does. Pins the tier taking `\\relax` at a command's head: each of these must
/// come out as the full machine leaves it, in text, math, a row's start and a kept loop.
#[test]
fn relax_at_a_commands_head_does_what_the_main_loop_does() {
    if !installed() {
        return;
    }
    let pre = "\\newcount\\n \\let\\r\\relax \\def\\a{\\relax\\r\\iftrue\\relax\\fi\\relax}\n\\def\\b#1{\\relax#1\\relax\\a\\r}\n\\def\\l{\\advance\\n 1 \\relax\\ifnum\\n<9 \\relax\\expandafter\\l\\fi\\relax}";
    let body = "\\a\\a\\b{x}\\b{y}\\b{\\a} of\\relax fi f\\r i \\l\\n=0 \\l $a\\relax^b\\r_c$\n\\immediate\\relax\\write-1{w}\\global\\relax\\def\\g{}\\expandafter\\relax\\a\n\\halign{#\\cr\\relax a\\cr\\r\\noalign{}b\\cr}\\edef\\e{\\relax\\a\\noexpand\\a}\\e\\b\\e";
    agree("relax", &doc(pre, body));
}

/// Commands typed in a file run without a start to come back to once the rest of their line shows
/// they make no choice. The look at the line must give what the mouth then reads: names cut by a
/// category, `^^` notation, a comment, spaces and the line's end each end it or are read alike.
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

/// Intuition: a call typed in a file that no record wants is expanded by the recorder alone, its
/// arguments checked by their characters only. Pins what those must tell apart: a space, a brace, a
/// name or nothing before the argument, one that goes on in the next line, `^^` notation, an active
/// character, a comment, a `\par`, an `\outer` name, a name never met; and texts that are empty, read
/// on past their end, end a group or call further. Again and again, as the first calls are recorded.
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

/// Intuition: a count written with digits makes no choice, so the main loop runs it once without
/// a start to come back to. Pins the operand shapes that take this way (named and numbered
/// registers, `=`, `by`, signs, spaces, a `\\relax` or a brace ending the number) and those that
/// must not (a macro or an unknown value after the digits): each must leave what the full protocol leaves.
#[test]
fn counts_written_with_digits_agree() {
    if !installed() {
        return;
    }
    let pre = "\\newcount\\n \\def\\five{5}\\def\\a{\\count2=7\\relax\\advance\\n by -3 \\multiply\\n 2{}\\divide\\count2  by 2\\n=\\five\\count3=1\\five}\n\\def\\l{\\advance\\n 1 \\ifnum\\n<9 \\expandafter\\l\\fi}";
    let body = "\\a\\a\\n=0 \\l\\the\\n\\count1=\\n \\global\\advance\\count1 by 1 \\count255=4\\count9999999=1 \\advance\\count1 by\\pdfuniformdeviate 9 \\ifnum\\count1>4 a\\else b\\fi\\count4=9\\afterassignment\\a\\count5=0\\a";
    agree("countsdigits", &doc(pre, body));
}

/// Intuition: a macro call at a command's head whose arguments lie whole and concrete in the list
/// makes no choice, so the main loop runs it once without a start to come back to. Pins the calls
/// that take this way (undelimited, delimited, braced, nested, kept by the call memo) and those
/// that must not (an argument past the list's end, `\\par` in a short macro, an unknown value, an
/// undecided test in the body): each must leave what the full protocol leaves.
#[test]
fn certain_calls_at_the_head_agree() {
    if !installed() {
        return;
    }
    let pre = "\\newcount\\n \\def\\a#1#2{#2#1}\\def\\d#1.#2;{[#1|#2]}\\long\\def\\p#1{#1}\\def\\s#1{#1}\n\\def\\b{\\a x{yz}\\d 1.2;\\d{a.b}.c;\\a}\\def\\l{\\advance\\n 1 \\a{\\ifnum\\n<5 }{}\\expandafter\\l\\fi}\n\\def\\u{\\ifnum\\pdfuniformdeviate 2=0 \\a\\else\\d\\fi}";
    let body = "\\b q r\\b{s}t \\n=0 \\l\\p{a\\par b}\\s{c}\\a{\\u}{.}x;\\b\\b\\a\\d u.v;\\a";
    agree("certaincalls", &doc(pre, body));
}

/// Intuition: `\\let` and `\\def` whose name, operand or text lie whole in the list make no choice,
/// so the main loop runs them once without a start. Pins the forms that take this way (`=`, a space,
/// parameters, nested braces, `\\gdef`, a group around them) and those that must not (a text past
/// the list's end, an `\\edef`, a `\\let` to a name of unknown meaning): each must leave what the
/// full protocol leaves.
#[test]
fn certain_definitions_at_the_head_agree() {
    if !installed() {
        return;
    }
    let pre = "\\newcount\\n \\def\\m{\\let\\x\\relax\\let\\y= \\x\\def\\z#1#2{#2{#1}}\\gdef\\w{\\z ab}\\begingroup\\let\\x=y\\def\\v{\\x}\\endgroup}\n\\def\\o{\\let\\u\\undefinedname\\def\\t}\\def\\l{\\advance\\n 1 \\def\\q{\\n}\\ifnum\\n<5 \\expandafter\\l\\fi}";
    let body = "\\m\\w\\x\\y\\o{t}\\t\\n=0 \\l\\q\\edef\\p{\\the\\n}\\p\\let\\r\\pdfuniformdeviate\\m";
    agree("certaindefs", &doc(pre, body));
}

/// Intuition: characters typeset in horizontal mode up to a brace or a primitive make no choice,
/// so the main loop runs them once without a start. Pins words with ligatures and kerns, spaces,
/// a group, a font change and a box around them, and the cases that must not take this way (a
/// macro right after the word, vertical mode, math): each must leave what the full protocol leaves.
#[test]
fn certain_characters_agree() {
    if !installed() {
        return;
    }
    let pre = "\\newcount\\n \\def\\m{x}\\def\\w{office fluff AV To{\\bfseries Wa}\\relax ab\\m cd\\par ef\\hbox{gh}ij$k$l\\kern1pt}\n\\def\\l{\\advance\\n 1 xy\\ifnum\\n<5 \\expandafter\\l\\fi}";
    let body = "\\w\\w\\n=0 \\noindent\\l\\par\\setbox0\\hbox{\\w}\\the\\wd0 \\w";
    agree("certainchars", &doc(pre, body));
}

/// Intuition: a dimension written with digits and a unit makes no choice, so the main loop runs its
/// write once without a start. Pins fractions, commas, spaces before the unit, `by`, a `\\relax`
/// after the unit, and the forms that must not take this way (`em`, `true`, a macro after the unit).
#[test]
fn dimensions_written_with_digits_agree() {
    if !installed() {
        return;
    }
    let pre = "\\newdimen\\d \\def\\pt{pt}\\def\\a{\\d=1.5pt\\relax\\advance\\d by -2,25 cm \\dimen2=3 PT\\multiply\\d 3 \\divide\\dimen2 by 2\\d=1em \\dimen3=1truept \\d=2\\pt\\the\\d}";
    let body = "\\a\\a\\d=4pt\\the\\d\\advance\\dimen2 1sp\\the\\dimen2";
    agree("dimensdigits", &doc(pre, body));
}

/// Intuition: the command read next may lie in tokens given back (`\\expandafter`, a lookahead) or
/// behind a list read to its end, and a `{` opens a group with nothing to decide. Pins certain
/// commands read through those frames (a call whose arguments straddle two lists, a count write
/// after a call's text, a group opened at a head): each must leave what the full protocol leaves.
#[test]
fn certain_commands_across_lists_agree() {
    if !installed() {
        return;
    }
    let pre = "\\newcount\\n \\def\\a#1#2{(#1#2)}\\def\\b{\\a x}\\def\\c{\\n=}\\def\\e{\\expandafter\\a\\b}\n\\def\\l{\\advance\\n 1 {\\b y}\\expandafter\\relax\\ifnum\\n<5 \\expandafter\\l\\fi}";
    let body = "\\b z\\e w\\c 4 \\the\\n\\n=0 \\l\\expandafter\\a\\expandafter{\\the\\n}v{\\bfseries\\b{}}\\b\\par";
    agree("certainacross", &doc(pre, body));
}

/// Intuition: `\\edef` whose body expands through characters, unexpandable commands, `\\noexpand`,
/// `\\unexpanded` and parameterless macros makes no choice, nor does `\\global` before a certain
/// assignment, `\\futurelet` over two certain tokens, or `{` in math. Pins those forms and the
/// ones that must stay with the protocol (`\\the`, a macro with parameters, an unknown name in the
/// body, `\\global` before a macro): each must leave what the full protocol leaves.
#[test]
fn certain_expanded_definitions_and_prefixes_agree() {
    if !installed() {
        return;
    }
    let pre = "\\newcount\\n \\def\\e{e\\f}\\def\\f{\\relax f}\\protected\\def\\p{P}\\def\\a#1{(#1)}\n\\def\\m{\\edef\\x{a\\e\\noexpand\\e\\unexpanded{\\e#}\\p{\\e}}\\xdef\\y{\\x\\e}\\global\\def\\z{z}\\global\\n=3 \\global\\advance\\n by 2 \\global\\let\\w\\e\\futurelet\\v\\relax\\e}\n\\def\\o{\\edef\\x{\\the\\n\\a b}\\edef\\u{\\csname e\\endcsname}\\futurelet\\v\\pdfuniformdeviate}";
    let body = "\\m\\x\\y\\z\\w\\the\\n\\begingroup\\m\\endgroup\\x\\y\\z\\o\\x\\u $a{b}{\\e}^{2}$\\global\\e\\par";
    agree("certainedef", &doc(pre, body));
}

/// Intuition: a macro whose text ends in a call leaves that call's arguments in the list below
/// (expl3's `\clist_concat:NNN` is `\__clist_concat:NNNN \__kernel_tl_set:Nx` before its own
/// arguments), so the head must be judged on tokens across lists. Pins such tail calls, with a
/// list below that ends early, run with no start: each must leave what the full protocol leaves.
#[test]
fn certain_tail_calls_over_two_lists_agree() {
    if !installed() {
        return;
    }
    let pre = "\\newcount\\n \\def\\c{\\d\\edef}\\def\\d#1#2#3#4{#1#2{#3#4}}\\def\\x{x}\\def\\y{y}\n\\def\\l{\\c\\z\\x\\y\\advance\\n 1 \\ifnum\\n<5 \\expandafter\\l\\fi}\\def\\e{\\c\\w\\x}";
    let body = "\\n=0 \\l\\z\\e\\y\\w\\par";
    agree("certaintail", &doc(pre, body));
}

/// Intuition: a head read from tokens given back or behind a list read to its end is refused by its
/// meaning alone (`\\fi`, `\\ifx`, `\\begingroup`), before the tokens ahead are copied, and an
/// expanding scan walks the input for its own braces only in a body. Pins such heads in those
/// frames, a loop over them, and `\\edef` bodies with nested braces: each must leave what the full
/// protocol leaves.
#[test]
fn heads_refused_by_meaning_across_lists_agree() {
    if !installed() {
        return;
    }
    let pre = "\\newcount\\n \\def\\a#1{(#1)}\\def\\g{\\begingroup}\\def\\b{\\expandafter\\begingroup\\a}\n\\def\\l{\\advance\\n 1 \\expandafter\\ifx\\csname r\\the\\n\\endcsname\\relax\\ifnum\\n<5 \\expandafter\\l\\fi\\fi}";
    let body = "\\n=0 \\l\\g x\\endgroup\\b y\\endgroup\\edef\\e{{a{\\the\\n}}\\a{b}}\\e\\iftrue\\expandafter\\fi\\relax c\\par";
    agree("refusedheads", &doc(pre, body));
}

/// Intuition: a body is read in runs, and what `\the`, `\unexpanded` or a protected macro gives
/// is stored as it stands, next to text that is expanded on. Pins a last token of a list given
/// back (its list was dropped with the `}` behind it), an `\xdef` that appends to itself, and a
/// body whose text ends inside a call.
#[test]
fn bodies_read_in_runs_agree() {
    if !installed() {
        return;
    }
    let pre = "\\newtoks\\t \\t={a\\q#}\\def\\q{Q}\\protected\\def\\p{P}\\def\\l{}\\def\\end@{\\q}\\def\\o{\\expandafter\\q\\q}\\def\\br{{\\q}\\iffalse{\\fi}}";
    let body = "\\edef\\a{\\the\\t\\q\\unexpanded{\\q\\p}\\p\\o\\o}\\xdef\\l{\\l\\q}\\xdef\\l{\\l\\q}\\edef\\b{\\o{\\q}\\expandafter\\noexpand\\q}\\def\\mk{\\edef\\c{\\detokenize\\expandafter{\\q\\q}\\q}}\\mk\\mk\\expandafter\\gdef\\csname z\\expandafter\\endcsname\\expandafter{}\\a\\b\\c\\l";
    agree("bodies", &doc(pre, body));
}

/// Intuition: a number may begin at a token put back, end at one, or stop at something only the
/// full machine reads, after calls were expanded on its way. Pins a scan given up after an
/// expansion (the expansion was lost), a list left open by `\relax`, and `\fontdimen` as a
/// number where it was assigned and where it was not.
#[test]
fn numbers_read_in_runs_agree() {
    if !installed() {
        return;
    }
    let pre = "\\newcount\\n \\newdimen\\d \\font\\f=cmr10 at 11.5pt \\fontdimen8\\f=7sp \\def\\one{1}\\def\\r{\\one\\relax}\\def\\w#1{\\number\\fontdimen\\numexpr#1\\relax\\f}";
    let body = "\\n=\\r \\n=\\one\\one\\relax \\n=-\\one\\advance\\n by\\one\\one \\n=\\d \\n=\\fontdimen8\\f \\edef\\a{\\w{7+1}\\w2\\number\\fontdimen1\\f}\\ifnum\\w8=7 A\\else B\\fi\\count\\one\\one=\\number\\n \\a\\the\\count11";
    agree("numbers", &doc(pre, body));
}

/// Intuition: a macro that calls itself inside a scan runs on in the tier while the loop checks
/// do not watch, and one kept call holds another's scans. Pins a nested recursion in an `\edef`
/// and a number, and a kept call whose end lies within a scan begun in it.
#[test]
fn recursion_in_scans_agrees() {
    if !installed() {
        return;
    }
    let pre = "\\def\\rep#1{\\ifnum#1>0 x\\expandafter\\rep\\expandafter{\\number\\numexpr#1-1\\relax}\\fi}\\def\\nest#1{\\ifnum#1>0 (\\nest{\\numexpr#1-1\\relax})\\fi}\\newcount\\n \\def\\take{\\n=1}\\def\\outer#1{\\edef\\u{\\rep{#1}\\nest{9}}\\take}";
    agree("recursion", &doc(pre, "\\edef\\a{\\rep{300}}\\outer{40}2\\relax\\outer{40}3\\relax\\outer{41}4 \\u\\a"));
}

/// Intuition: `\if` and `\ifcat` compare what stands after a `\noexpand` as it stands. Pins
/// both operands behind one, one that comes out of a call, and a name `\let` to a character.
#[test]
fn operands_not_expanded_agree() {
    if !installed() {
        return;
    }
    let pre = "\\let\\lx=x \\def\\q{Q}\\def\\nq{\\noexpand\\q}\\def\\c#1#2{\\ifcat\\noexpand#1\\noexpand#2T\\else F\\fi\\if\\noexpand#1#2T\\else F\\fi}";
    let body = "\\edef\\a{\\c\\q\\relax\\c\\lx x\\c ab\\c\\undefinedone\\q\\ifcat\\nq\\relax T\\fi\\c~~}\\a";
    agree("noexpanded", &doc(pre, body));
}

/// Intuition: numbers that begin with numbers nest a scan in a scan. The full machine cuts them at
/// `limits.nesting`, so the tier counts its own levels too. Pins a runaway `\number` (the tier
/// expanded ahead until the input stack was full) and a long chain that ends.
#[test]
fn numbers_in_numbers_are_cut_alike() {
    if !installed() {
        return;
    }
    let chain = "\\number".repeat(2000);
    let body = format!("\\edef\\k{{{chain}7}}\\k\\def\\a{{\\number\\a}}\\a");
    agree("nestednumbers", &doc("", &body));
}

/// Intuition: a run of `\relax` does nothing but leave records, so the main loop need not come
/// round between two of them. What the loop does there must still hold: a word waiting before the
/// first one ends, a prefix, `\noexpand`, a math list, an alignment or a call whose text ends with
/// one keeps its own rules, a recursion made of them is still bounded, and steps count alike.
/// Pinned: a boundary between two commands that something waited for, skipped by whatever runs several at once.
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

/// Tokens put back are read again like any list, however many there are and whatever lies read out
/// above or below them: a missed keyword (`plus`) puts back letters and the call behind them,
/// `\futurelet` two tokens, `\afterassignment` one behind a used-up text, `\noexpand` its token
/// behind a marker. Pinned: `\expandafter` in a run took that marker for the token it passes over and
/// expanded the one `\noexpand` protects.
/// One that counts such a read twice, or ends the wrong frame, gives other steps or another depth.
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

/// Intuition: a package's load is kept with what it read, and served where those reads hold again.
/// So a load read by the tier must leave the reads the full machine leaves: the same records when it
/// is read, the same when served from a load the other kind of run kept, and it must not be served
/// where a meaning it read has changed. The package tests macros it made and macros of the
/// document, counts of its own and of the document, the job's name and clock, loops and arguments.
/// Pinned: `\ifx` in the tier noting no read of its operands, a count read there as a plain number,
/// and a character of an engine input moved without its read.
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
        // Each from what the other kept.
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

/// Intuition: a loop is known by where its choices begin: the lists under the command that chooses.
/// So a command that starts a choice must begin where the full machine begins it. `\setc` and `\setd`
/// test an unknown count in each round of a loop, after a call or an `\fi` the tier takes at the
/// command's head; `\setb` computes with it, which the runs of one call site are joined for.
/// Pinned: the tier read on into `\ifnum`, met the unknown count and gave both back in a list of their
/// own, so the next command began one level deeper. No round was known as the loop's and the run went on
/// past its summary.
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

/// A scan the tier can read whole keeps no paths, so one it only begins parts later than the full
/// machine's, behind what was read. Bodies, names and numbers here know their first part and then
/// choose over an unknown value, alone, in a loop and in each other. Pinned: a choice known by where
/// its scan began, so that its arms join elsewhere or a loop is met a round later.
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

/// A call whose text is read out ends with the next command's read. The tier ends it itself and runs
/// on, where it left every such command to the full machine. Calls here end in front of calls, choices
/// and names, nested, at a group's end, in front of a kept call and with an assignment as last word.
/// Pinned: a call ended a step early or late, so that what is kept or learned of it differs.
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

/// A name formed at a command's head is a fact: what it is for, who wrote it, whether it was defined.
/// The tier forms it itself, behind the records of the calls that spell it. Names here are spelled by
/// calls and by arguments, undefined, registers, colours and labels, used at the head, behind
/// `\expandafter`, inside `\edef` and in a loop. Pinned: records in another order, a name taken for
/// a use where an `\expandafter` makes it a definition, a fact of a name left out.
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

/// With one path left, the tier runs a command with no start to come back to, so an operation it gives
/// up halfway must leave no trace: the full machine runs it whole. Scans here expand calls and
/// conditionals first and then meet an unknown count, an open test or a command the tier does not
/// know, at the head and behind `\expandafter`. Pinned: a conditional opened or closed by the
/// dropped attempt and then once more by the full machine.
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

/// Where a call's last word is a call that reads on, its effect is kept up to there. `\expandafter`
/// leaves that word in a list from the tier and among tokens put back from the full machine. The
/// threshold is low, so that the effects of such short calls are kept at all. Pinned: the full machine
/// kept none of them, so what was kept and replayed hung on the tier.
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

/// Intuition: an expanding scan takes a run of plain characters in one go. What ends a run must
/// still end it: a call, a brace, an active character, the end of a list, a `\par`, the limit on
/// what an expansion holds. Pins one token too many or too few taken there, in a body, a name and a
/// number, and steps counted other than one by one.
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

/// Intuition: arguments that span lists are matched in a copy of the tokens ahead, a short one
/// first. Pins an argument that ends at the copy's end (it may go on behind it), one only the long
/// copy holds, and one longer than both.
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

/// Intuition: an alignment's state is kept under a name per level and column, found by those
/// numbers. Pins two of them under one name: an alignment in a cell of another, or a column next
/// to one, would take the other's template or width.
#[test]
fn alignments_in_alignments_keep_their_own_templates() {
    if !installed() {
        return;
    }
    let body = r"\setbox0\hbox{\halign{A#&B#&C#\cr 1&\vbox{\halign{D#&E#\cr 2&3\cr 4&\vbox{\halign{F#\cr 5\cr}}\cr}}&6\cr 7&8&9\cr}}\the\wd0 \wd1=\wd0
\begin{tabular}{l|r@{x}p{2cm}}a&b&\begin{tabular}{cc}c&d\\e&f\end{tabular}\\\multicolumn{2}{c}{g}&h\end{tabular}\box0";
    agree("nestedalign", &doc("", body));
}

/// Where a call's last word looks at what follows, or the call leaves a group open, its effect is
/// kept up to the look, with the group: the tier, which may run the call's last expansions, must
/// end it at the same token. Bug class pinned: what is kept hangs on which tier met the call's end.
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

/// Intuition: a line written to the `.aux` runs in a sandbox that is asked only for the names it
/// defines, so it records nothing else, and the tier forms and tests names there too. Pins a key
/// lost or invented that way: names built by `\csname` and a nested call, defined in one arm of a
/// test, defined by an earlier line, and counted by a loop.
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

/// Intuition: the operand of `\the` is written in the text of the macro that prints it, so its use
/// belongs to that call, also where it is the text's last token. Bug class pinned: an operand put
/// back to be read again ends the list it came from, and with it the call, before its use is
/// recorded. The graph then lacks the call's edge to the register.
#[test]
fn the_operand_of_the_belongs_to_the_call_that_writes_it() {
    if !installed() {
        return;
    }
    // The text of `\everymath` comes from a `\the`, no call's: there only the tiers are compared.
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

/// Intuition: in a cell a read may end the cell: an `&` or `\cr` at the cell's own brace level brings
/// the `v` part first (tex.web § 342), and the end of the `u` part sets that level (§ 324). The tier
/// reads a cell's text up to there. Pins a token that ends the cell taken as an operand, skipped
/// with a false test, passed as an argument, brought by a macro, `\the` or `\csname`, and a `u`
/// part whose last token a look ahead takes, so that a cell ends elsewhere or not at all.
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

/// What a run says and defines: its diagnostics, definitions and occurrences, in order. A replay
/// leaves less of the dependency graph by design (the vertices of a call's inner steps), and
/// numbers other names and meanings: these rows are what may not move.
fn reports_of(a: &Analysis) -> Vec<String> {
    let said =
        |r: &String| r.starts_with(|c: char| c.is_ascii_uppercase()) || r.starts_with("def|") || r.starts_with("occ|");
    crate::determinism::rows(a).into_iter().filter(said).collect()
}

/// What differs when `source` leaves another analysis with kept effects (calls of at least 5
/// steps) than without: the final text of the macro `watch`, then the reports. Also says so when
/// no call was replayed, since the test would pin nothing then.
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

/// Intuition: a kept effect stands for the run it came from, so a replayed call leaves what its run
/// leaves: every register it wrote (scratch ones too, whatever group it wrote them in), the
/// definitions, the reports. A later read of a register must see the value the run gave it.
/// Pins a replay that makes only a run's net writes: a rerun that replayed calls its last run ran
/// would read other values than a fresh run.
#[test]
fn a_replayed_call_leaves_what_its_run_leaves() {
    let note = r"\def\note{\xdef\seen{\seen\the\count1,\the\count2,\the\count3,\the\count4,\the\count5,\the\count31,\the\toks12,\the\toks13,\the\dimen151;}}";
    // One kind of write each, then all.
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
        // Padding steps: kept effects start at 5.
        let call = format!(r"\def\w#1{{{w}\count9=1 \count9=2 \count9=3 \count9=4 \count9=5 }}{note}");
        let body = r"\w1\note\w2\note\w1\note\w2\note".repeat(4);
        differing.extend(kept_effects_differ(&name, &doc(&format!(r"\def\seen{{}}{call}"), &body), "seen"));
    }
    assert!(differing.is_empty(), "{}", differing.join("\n"));
}

/// Intuition: the same for generated text, whose calls a rerun resumed inside replays by the dozen.
/// Pins the reports of one `blindtext` document, whose graph had one vertex more in a rerun resumed late.
#[test]
fn replayed_generated_sections_report_what_their_runs_report() {
    if !installed() {
        return;
    }
    let differing = kept_effects_differ("blind", &doc(r"\usepackage{blindtext}", &"\\Blinddocument\n".repeat(3)), "");
    assert_eq!(differing, None);
}

/// Intuition: inside an operation a `\csname` that spells a defined name leaves its token at once, and
/// what it notes waits for its place among the records. Names here are spelled by calls, digits and
/// arguments in `\edef`, in a number and in another name, held back by `\expandafter`, undefined at
/// first, registers, colours and labels, or unknown behind a call or a test: such a name is read again
/// per spelling. Pinned: a note in another order, with another role, or left out; a step; an open test.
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

/// Intuition: `\ifdim` and `\the` read dimensions inside an operation: registers, signs, fractions and the
/// `pt` behind the digits, whose letters are read again for each unit asked for. Other units, spaces and
/// calls in between are the full machine's. Pinned: a step, a value or a token off by one.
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
