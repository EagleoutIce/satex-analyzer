//! Answers a sandbox gave (what a command takes, what calling it raises) stand for as long as all they read stands, and
//! hang on nothing else: not on the order of the questions, nor on what was asked before.

use crate::support::installed;
use satex::analysis::machine::{Analysis, Checkpoints, Machine};
use satex::analysis::probe::{self, State};
use satex::engine::tex::Sym;

/// The process has one store of answers: a test that empties it runs beside no other that uses it.
static STORE: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Settings under which each run finds its own answers: what these tests ask of one run, no other process's store says.
fn config() -> satex::project::config::Config {
    let mut cfg = crate::support::config();
    cfg.cache.answers = false;
    cfg
}

fn sym(analysis: &Analysis, name: &str) -> Sym {
    analysis.interner.lookup(name).unwrap_or_else(|| panic!("\\{name} is no name of the run"))
}

/// The commands whose call raises an error, with it, asked in the order of `names`.
fn faults(analysis: &Analysis, names: &[&str]) -> Vec<String> {
    let asked: Vec<_> = names.iter().map(|n| (sym(analysis, n), Default::default())).collect();
    let said = probe::call_faults(analysis, &asked);
    said.into_iter().map(|(s, error)| format!("{}: {error}", analysis.interner.name(s))).collect()
}

fn kept(analysis: &Analysis) -> Vec<String> {
    let known = analysis.faults.lock().unwrap();
    let mut names: Vec<String> = known.keys().map(|s| analysis.interner.name(*s).to_string()).collect();
    names.sort();
    names
}

fn sandboxes(analysis: &Analysis) -> u32 {
    *analysis.sandboxes.count.lock().unwrap()
}

/// Every order of a few things.
fn orders<T: Copy>(of: &[T]) -> Vec<Vec<T>> {
    if of.is_empty() {
        return vec![Vec::new()];
    }
    let without = |i: usize| of.iter().enumerate().filter(move |(j, _)| *j != i).map(|(_, t)| *t).collect::<Vec<_>>();
    (0..of.len()).flat_map(|i| orders(&without(i)).into_iter().map(move |rest| [vec![of[i]], rest].concat())).collect()
}

/// Intuition: a command's verdict may read a name it calls, the primitive a name was copied from, or whether a file is
/// there. After an edit only the commands that read what changed are called again, all from one sandbox, and the answers
/// are those of a run that knows nothing. Bugs pinned: a copy of another integer parameter (`\let\tries\tolerance`) and
/// a file that came (`\openin`) left the old verdict in place, and so did other limits.
#[test]
fn a_kept_verdict_knows_all_it_read() {
    if !installed() {
        return;
    }
    const NAMES: [&str; 5] = ["low", "high", "counts", "looks", "apart"];
    let dir = crate::support::tmp_root().join("probe-reuse");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let (main, aside) = (dir.join("kept.sty"), dir.join("aside.tex"));
    let text = format!(
        "\\NeedsTeXFormat{{LaTeX2e}}\n\\ProvidesPackage{{kept}}\n\\let\\tries\\pretolerance\n\\def\\low#1{{#1}}\n\
         \\def\\high#1{{\\low{{#1}}}}\n\\def\\counts{{\\ifnum\\tries=200 \\nosuchthing\\fi}}\n\
         \\def\\looks{{\\openin1={} \\ifeof1 \\else\\nosuchthing\\fi\\closein1 }}\n\\def\\apart#1{{#1}}\n\\endinput\n",
        aside.display().to_string().replace('\\', "/")
    );
    let cfg = config();
    let mut slower = cfg.clone();
    slower.limits.probe_steps += 1;
    // the edit, whether the file is there then, the settings, and the commands to call again
    let cases: [(&str, &str, bool, &satex::project::config::Config, &[&str]); 7] = [
        ("\\endinput", "\\endinput", false, &cfg, &[]),
        ("\\low#1{#1}", "\\low#1{\\nosuchthing}", false, &cfg, &["low", "high"]),
        ("\\apart#1{#1}", "\\apart#1{\\nosuchthing}", false, &cfg, &["apart"]),
        ("\\let\\tries\\pretolerance", "\\let\\tries\\tolerance", false, &cfg, &["counts"]),
        ("\\endinput", "\\endinput", true, &cfg, &["looks"]),
        ("\\low#1{#1}", "\\low#1#2{#1#2}", true, &cfg, &["low", "high", "looks"]),
        ("\\endinput", "\\endinput", false, &slower, &NAMES),
    ];
    let mut wrong = Vec::new();
    for (from, to, comes, then, reached) in cases {
        let edited = text.replacen(from, to, 1);
        for back in [false, true] {
            let mut states = [(&text, false, &cfg), (&edited, comes, then)];
            if back {
                states.reverse();
            }
            let mut runs = Vec::new();
            let mut checkpoints = Checkpoints::new(states[0].2);
            for (text, there, cfg) in states {
                if !std::ptr::eq(cfg, states[0].2) {
                    checkpoints = Checkpoints::new(cfg);
                }
                let _ = std::fs::remove_file(&aside);
                if there {
                    std::fs::write(&aside, "here\n").unwrap();
                }
                std::fs::write(&main, text).unwrap();
                let run = checkpoints.analyze(text, &main);
                if let Some(old) = runs.last() {
                    probe::carry_ends(old, &run);
                    let mut stands: Vec<String> =
                        NAMES.iter().filter(|n| !reached.contains(n)).map(|n| n.to_string()).collect();
                    stands.sort();
                    if kept(&run) != stands {
                        wrong.push(format!("{to} back {back}: {:?} stand, not {stands:?}", kept(&run)));
                    }
                }
                // the run may have made one of its own, for the lines of a file it wrote
                let had = sandboxes(&run);
                let found = faults(&run, &NAMES);
                let made = u32::from(runs.is_empty() || !reached.is_empty());
                if sandboxes(&run) - had != made {
                    wrong.push(format!("{to} back {back}: {} sandboxes, not {made}", sandboxes(&run) - had));
                }
                let fresh = faults(&Checkpoints::new(cfg).analyze(text, &main), &NAMES);
                if found != fresh {
                    wrong.push(format!("{to} back {back}: {found:?}, a run that knows nothing {fresh:?}"));
                }
                runs.push(run);
            }
        }
    }
    // the cases say something only where the verdicts differ
    std::fs::write(&aside, "here\n").unwrap();
    let edited = text.replacen("\\let\\tries\\pretolerance", "\\let\\tries\\tolerance", 1);
    let all = faults(&Checkpoints::new(&cfg).analyze(&edited, &main), &NAMES);
    let _ = std::fs::remove_dir_all(&dir);
    let raise: Vec<&str> = all.iter().filter_map(|f| f.split(':').next()).collect();
    assert_eq!(raise, ["counts", "looks"], "{all:?}");
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Intuition: a question is answered from the run's end, so what a hover asked before, or another command called before
/// that changed a name for all, is not in it. Bugs pinned: what a command takes inside an environment was kept as what it
/// takes outside, and a lint after a hover called it otherwise than one before. A command the document defines was asked
/// at the document's start too, where it is undefined, and was said to take nothing.
#[test]
fn an_answer_does_not_hang_on_the_questions_before() {
    let source = "\\documentclass{article}\n\\def\\takes#1{#1}\n\
         \\def\\needs{\\ifx\\inside\\undefined\\errmessage{outside}\\else\\expandafter\\takes\\fi}\n\
         \\newenvironment{ctx}{\\def\\inside{}}{}\n\\def\\spoils{\\global\\let\\takes\\undefined}\n\
         \\begin{document}\n\\begin{ctx}\\needs{x}\\end{ctx}\n\\end{document}\n";
    if !installed() {
        return;
    }
    let cfg = config();
    let run = Machine::analyze(source, None, &cfg);
    let inside = probe::takes(&run.clone(), sym(&run, "needs")).expect("an answer");
    assert_eq!(inside.spec.items.len(), 1, "inside `ctx` it takes an argument: {inside:?}");
    type Question = fn(&Analysis) -> String;
    let questions: [(&str, Question); 5] = [
        ("inside", |a| format!("{:?}", probe::takes(a, sym(a, "needs")))),
        ("at the end", |a| format!("{:?}", probe::probe(a, sym(a, "needs"), State::End))),
        ("spoils", |a| format!("{:?}", faults(a, &["spoils"]))),
        ("needs", |a| format!("{:?}", faults(a, &["needs"]))),
        ("takes", |a| format!("{:?}", faults(a, &["takes", "needs", "spoils"]))),
    ];
    // a copy has the answers of what it is copied from: none
    let alone = questions.map(|(name, ask)| (name, ask(&run.clone())));
    for order in orders(&[0, 1, 2, 3, 4]) {
        let one = run.clone();
        for &i in &order {
            assert_eq!(questions[i].1(&one), alone[i].1, "{} in the order {order:?}", alone[i].0);
        }
    }
}

/// Intuition: a completion list asks what several commands take, and a sandbox costs as much to make as many calls in it.
/// One a state is made and kept with the run, and the answers are those a run asked nothing else gives. Bug pinned: each
/// command made sandboxes of its own, a third of what the first list of a word cost.
#[test]
fn the_questions_of_a_run_share_its_sandboxes() {
    if !installed() {
        return;
    }
    const STATES: [State; 3] = [State::End, State::Preamble, State::Start];
    let source =
        "\\documentclass{article}\n\\newcommand\\pair[2][x]{#1#2}\n\\begin{document}\n\\pair{a}\n\\end{document}\n";
    let run = Machine::analyze(source, None, &config());
    let ask = |on: &Analysis, name: &str| STATES.map(|at| format!("{:?}", probe::probe(on, sym(on, name), at)));
    let names = ["pair", "section", "includeonly", "caption", "textbf", "parbox"];
    // a copy has no sandbox
    let one = run.clone();
    let had = sandboxes(&one);
    let together = names.map(|name| ask(&one, name));
    assert_eq!(sandboxes(&one) - had, STATES.len() as u32, "one a state");
    for (name, said) in names.iter().zip(together) {
        assert_eq!(said, ask(&run.clone(), name), "\\{name}");
    }
}

/// Intuition: a command only an environment takes is tried in several, and an edit elsewhere leaves what each showed.
/// Bug pinned: only bare answers went to the next run, so after every edit the first list that held `\includeonly` or
/// `\caption` tried the environments again, and each question behind it waited out its deadline.
#[test]
fn what_environments_showed_of_a_command_outlives_an_edit() {
    if !installed() {
        return;
    }
    let dir = crate::support::tmp_root().join("probes-within");
    std::fs::create_dir_all(&dir).unwrap();
    let main = dir.join("main.tex");
    let cfg = config();
    let mut checkpoints = Checkpoints::new(&cfg);
    let mut run = |text: &str| {
        let text = format!("\\documentclass{{article}}\n\\begin{{document}}\n{text}\n\\end{{document}}\n");
        std::fs::write(&main, &text).unwrap();
        checkpoints.analyze(&text, &main)
    };
    // one an environment takes, one the preamble does
    let ask = |on: &Analysis| ["caption", "includeonly"].map(|n| format!("{:?}", probe::takes(on, sym(on, n))));
    let old = run("word");
    let (first, runs) = satex::util::work::during("probe", || ask(&old));
    assert!(runs > 0, "tried: {first:?}");
    let new = run("other word");
    let _ = std::fs::remove_dir_all(&dir);
    let alone = ask(&new.clone());
    probe::carry_ends(&old, &new);
    assert_eq!(satex::util::work::during("probe", || ask(&new)), (alone, 0));
}

/// Intuition: the server answers one question at a time, so one that is out of time leaves the engine to the next.
/// Bug pinned: a list looked at the clock between two names, never inside the half second one name's probe took.
#[test]
fn a_probe_out_of_time_is_left() {
    if !installed() {
        return;
    }
    let run = Machine::analyze("\\documentclass{article}\n\\begin{document}\n\\end{document}\n", None, &config());
    let caption = sym(&run, "caption");
    let ask = || probe::in_time(&run, caption, || format!("{:?}", probe::takes(&run, caption)));
    let late = || satex::util::progress::due(std::time::Instant::now(), ask);
    assert_eq!(satex::util::work::during("probe", late), (None, 0));
    let whole = format!("{:?}", probe::takes(&run.clone(), caption));
    satex::queries::query::probe_left(&run);
    assert_eq!(satex::util::work::during("probe", ask), (Some(whole), 0), "the idle work ended it");
}

/// Intuition: a package is linted the same under any name of its file. Bug pinned: `satex lint -f p.sty` held `./p.sty`,
/// which the document made for it loads, to be another file, and said nothing about the package's commands.
#[test]
fn a_package_named_without_its_folder_is_the_one_linted() {
    if !installed() {
        return;
    }
    let dir = crate::support::tmp_root().join("bare-package-name");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("bare.sty"),
        "\\NeedsTeXFormat{LaTeX2e}\n\\ProvidesPackage{bare}\n\\newcommand\\bad[1]{\\nosuchthing{#1}}\n\\endinput\n",
    )
    .unwrap();
    let whole = dir.join("bare.sty").display().to_string();
    let said = ["bare.sty", "./bare.sty", &whole].map(|name| {
        let out =
            crate::support::satex().args(["lint", "-f", name, "--format", "json"]).current_dir(&dir).output().unwrap();
        String::from_utf8_lossy(&out.stdout).matches("package-call-error").count()
    });
    let _ = std::fs::remove_dir_all(&dir);
    assert!(said[0] > 0 && said.iter().all(|n| *n == said[0]), "{said:?}");
}

/// Intuition: what a command takes hangs on what its call reads, not on the document or the process that asked. So a new
/// process has the answers of the last one for another document without a call, and none once a name behind the command, the
/// class, a file a call looks for or a file the class reads says otherwise. Bug pinned: each process, and each text a run
/// came back to, tried `\\caption` and `\\label` anew, and one completed meanwhile was written without its braces.
#[test]
fn answers_outlive_the_process_while_what_they_read_stands() {
    let _store = satex::util::lock(&STORE);
    if !installed() {
        return;
    }
    const NAMES: [&str; 11] =
        ["caption", "label", "section", "outer", "looks", "signs", "ownname", "scratched", "restored", "skips", "asks"];
    let dir = crate::support::tmp_root().join("answers-kept");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let (main, class, aside) = (dir.join("main.tex"), dir.join("own.cls"), dir.join("aside.tex"));
    let preamble = format!(
        "\\def\\inner#1{{}}\\def\\outer{{\\inner}}\\def\\sign{{\\beta}}\\def\\signs{{\\sign}}\n\\def\\one#1{{}}\\def\\two#1#2{{}}\n\
         \\def\\scratch{{}}\\def\\scratched{{\\def\\scratch##1{{}}\\scratch}}\n\
         \\def\\restored{{\\begingroup\\def\\outside##1##2{{}}\\endgroup\\outside}}\\def\\outside#1{{}}\n\
         \\def\\asks{{\\ifdefined\\maybe\\expandafter\\two\\else\\expandafter\\one\\fi}}\n\
         \\let\\cond\\relax\\def\\skips{{\\let\\pick\\two\\iftrue\\iffalse\\cond\\else\\let\\pick\\one\\fi\\fi\\pick}}\n\
         \\def\\looks{{\\openin1={} \\ifeof1 \\closein1 \\expandafter\\two\\else\\closein1 \\expandafter\\one\\fi}}\n",
        aside.display().to_string().replace('\\', "/")
    );
    let own = "\\ProvidesClass{own}\n\\LoadClass{article}\n\\newcommand\\ownname[1]{}\n";
    let document = |more: &str, body: &str| {
        format!("\\documentclass{{own}}\n{preamble}{more}\\begin{{document}}\n{body}\n\\end{{document}}\n")
    };
    let run = |text: &str, of: &str, there: bool, cfg: &satex::project::config::Config| {
        std::fs::write(&class, of).unwrap();
        let _ = std::fs::remove_file(&aside);
        if there {
            std::fs::write(&aside, "here\n").unwrap();
        }
        std::fs::write(&main, text).unwrap();
        Machine::analyze(text, Some(&main), cfg)
    };
    let ask = |on: &Analysis| {
        NAMES.map(|n| {
            let takes = probe::takes(on, sym(on, n)).map(|p| p.spec.items);
            format!("\\{n}: {takes:?}, math {:?}", probe::needs_math(on, sym(on, n)))
        })
    };
    let (mut kept, alone) = (crate::support::config(), config());
    kept.cache.answers = true;
    let first = document("", "word");
    let old = run(&first, own, false, &kept);
    let said = ask(&old);
    satex::analysis::answers::save(&old, true);
    satex::analysis::answers::forget();
    let other = run(&document("\\def\\unread{x}", "word"), own, false, &kept);
    // what each name asked costs, for the message
    let calls = |on: &Analysis| -> Vec<(&str, u64)> {
        let one = |n: &'static str| {
            let ask = || (probe::takes(on, sym(on, n)), probe::needs_math(on, sym(on, n)));
            (n, satex::util::work::during("probe", ask).1)
        };
        NAMES.into_iter().map(one).filter(|(_, n)| *n > 0).collect()
    };
    assert_eq!(calls(&other), [], "a new process, another document");
    assert_eq!(ask(&other), said, "a new process, another document");
    let grown = format!("{own}\\renewcommand\\section[4]{{}}\n");
    // the preamble's change, the class, whether the file is there, and what it changes
    let cases: [(&str, &str, bool, &[&str]); 10] = [
        ("\\renewcommand\\caption[3]{}\n", own, false, &["caption"]),
        ("\\def\\inner#1#2{}\n", own, false, &["outer"]),
        ("\\def\\sign{b}\n", own, false, &["signs"]),
        // what a call writes before it reads it is no matter of what it was, unless a group's end brings that back
        ("\\def\\scratch#1#2#3{}\n", own, false, &[]),
        ("\\def\\outside#1#2#3{}\n", own, false, &["restored"]),
        // skipped text sees of a name only whether it opens a conditional
        ("\\let\\cond\\iftrue\n", own, false, &["skips"]),
        ("\\def\\maybe{}\n", own, false, &["asks"]),
        ("", own, true, &["looks"]),
        ("", &grown, false, &["section"]),
        ("", &own.replace("[1]", "[2]"), false, &["ownname"]),
    ];
    let mut wrong = Vec::new();
    for (more, of, there, changed) in cases {
        let text = document(more, "word");
        let fresh = ask(&run(&text, of, there, &alone));
        satex::analysis::answers::forget();
        let again = run(&text, of, there, &kept);
        if changed.is_empty() {
            wrong.extend(calls(&again).iter().map(|c| format!("nothing a call reads changed: {c:?}")));
        }
        let found = ask(&again);
        if found != fresh {
            wrong.push(format!("{changed:?}: {found:?}, a run that knows nothing {fresh:?}"));
        }
        let differs: Vec<&str> = (0..NAMES.len()).filter(|&i| fresh[i] != said[i]).map(|i| NAMES[i]).collect();
        assert_eq!(differs, changed, "the case changes what it is for: {fresh:?}");
    }
    let _ = std::fs::remove_dir_all(&dir);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Intuition: processes share one store, and one that writes it takes over what another added. A name has another place in
/// each store, so every answer's reads move, and afterwards each document still finds its own answers. Bug pinned: the
/// moved place, not the old one, was noted as moved. So answers stood on names they never read, and a store with a place
/// past the other's end ended the command in a panic.
#[test]
fn stores_joined_keep_what_each_answer_read() {
    let _store = satex::util::lock(&STORE);
    if !installed() {
        return;
    }
    let mut kept = crate::support::config();
    kept.cache.answers = true;
    // the same few commands, met in another order and beside other names: the stores number them apart
    let document = |defs: &str, body: &str| {
        format!("\\documentclass{{article}}\n{defs}\\begin{{document}}\n{body}\n\\end{{document}}\n")
    };
    let calling = "\\def\\first#1{\\second{#1}}\\def\\second#1{\\third{#1}}\\def\\third#1{}\n";
    let texts = [
        (document(calling, "one"), ["first", "second", "third", "label", "emph"]),
        (
            document(&calling.replace("\\third#1{}", "\\third#1#2{}"), "two $x$"),
            ["emph", "label", "third", "second", "first"],
        ),
        (document(&calling.replace("{#1}", ""), "three"), ["third", "emph", "first", "second", "label"]),
    ];
    let ask = |(text, names): &(String, [&str; 5]), keep: bool| {
        satex::analysis::answers::forget();
        let run = Machine::analyze(text, None, &kept);
        let said = satex::util::work::during("probe", || {
            names.map(|n| {
                let takes = probe::takes(&run, sym(&run, n)).map(|p| p.spec.items);
                format!("\\{n}: {takes:?}, math {:?}", probe::needs_math(&run, sym(&run, n)))
            })
        });
        if keep {
            satex::analysis::answers::save(&run, true);
        }
        said
    };
    let said: Vec<_> = texts.iter().map(|t| ask(t, true).0).collect();
    let again: Vec<_> = texts.iter().map(|t| ask(t, false)).collect();
    assert_eq!(again, said.into_iter().map(|s| (s, 0)).collect::<Vec<_>>());
}

/// Intuition: an answer is one engine's, under the settings its call ran with. Bug it guards against: a store read under
/// LuaTeX, or with the shell open, that says what a pdfTeX run without it found.
#[test]
fn answers_are_of_one_engine_and_its_settings() {
    let _store = satex::util::lock(&STORE);
    use satex::project::config::{Engine, ShellEscape};
    if !installed() {
        return;
    }
    const NAMES: [&str; 2] = ["ofengine", "ofshell"];
    const TEXT: &str = "\\documentclass{article}\n\\ifx\\pdfshellescape\\nosuch\\chardef\\pdfshellescape=0 \\fi\n\
        \\def\\one#1{}\\def\\two#1#2{}\n\
        \\def\\ofengine{\\ifx\\directlua\\nosuch\\expandafter\\one\\else\\expandafter\\two\\fi}\n\
        \\def\\ofshell{\\ifnum\\pdfshellescape=1 \\expandafter\\two\\else\\expandafter\\one\\fi}\n\
        \\begin{document}\nword\n\\end{document}\n";
    let ask = |engine: Engine, shell: ShellEscape, kept: bool| {
        let mut cfg = crate::support::config();
        (cfg.engine, cfg.shell_escape, cfg.cache.answers) = (Some(engine), Some(shell), kept);
        satex::analysis::answers::forget();
        let run = Machine::analyze(TEXT, None, &cfg);
        let said = NAMES.map(|n| probe::takes(&run, sym(&run, n)).map(|p| p.spec.items.len()));
        satex::analysis::answers::save(&run, true);
        said
    };
    for (engine, shell, takes) in [
        (Engine::PdfTeX, ShellEscape::None, [1, 1]),
        (Engine::PdfTeX, ShellEscape::Full, [1, 2]),
        (Engine::LuaTeX, ShellEscape::None, [2, 1]),
    ] {
        let takes = takes.map(Some);
        assert_eq!(ask(engine, shell, false), takes, "{engine:?}, {shell:?}: a run that knows nothing");
        // the first asks and keeps, the second finds what it kept
        assert_eq!([(); 2].map(|()| ask(engine, shell, true)), [takes; 2], "{engine:?}, {shell:?}");
    }
}

/// Intuition: a read of what the trial itself wrote says nothing of the state it began in, but a group's end, another path
/// and a join bring that state back. Bug pinned: every write counted as a read, so an answer stood on each scratch macro
/// its call set, and another document or the first formula asked nearly all anew.
#[test]
fn a_name_is_read_only_where_the_trial_did_not_write_it() {
    use satex::engine::env::{Binding, Env, GroupKind};
    use satex::engine::tex::Meaning;
    let x = Sym(3);
    let bind = || Binding::builtin(Meaning::Unknown);
    let noted = |env: &mut Env| {
        env.note_own();
        env.touched.track(Vec::new(), 1, 0);
        env.kind_touched.track(Vec::new(), 1, 0);
    };
    let began = || {
        let mut env = Env::with_capacity(8);
        env.set(x, bind(), true);
        noted(&mut env);
        env
    };
    let read = |env: &Env| {
        env.get(x);
        env.is_outer(x);
        env.used().iter().any(|of| !of.is_empty())
    };
    let group = |env: &mut Env| env.push_group(GroupKind::SemiSimple, Default::default());
    let end = |env: &mut Env| _ = env.pop_group(&mut Default::default());
    assert!(read(&began()), "read as it was");
    let mut env = began();
    env.set(x, bind(), false);
    assert!(env.used().iter().all(Vec::is_empty), "a write is no read");
    let mut copy = env.clone();
    noted(&mut copy);
    assert!(!read(&copy), "its own, in a copy that goes on from it too");
    group(&mut env);
    env.set(x, bind(), false);
    end(&mut env);
    assert!(!read(&env), "the group's end brings its own back");
    let mut env = began();
    group(&mut env);
    env.set(x, bind(), false);
    end(&mut env);
    assert!(read(&env), "the group's end brings back what was there before");
    let mut env = began();
    group(&mut env);
    env.set(x, bind(), true);
    end(&mut env);
    assert!(!read(&env), "a global write outlasts the group");
    let mut env = began();
    let fork = env.fork();
    env.set(x, bind(), true);
    env.rewind(&fork);
    assert!(read(&env), "the other path did not write it");
    let mut env = began();
    env.set_value(x, satex::engine::value::Value::Unknown, false);
    assert!(read(&env), "a value's write keeps the meaning");
}
