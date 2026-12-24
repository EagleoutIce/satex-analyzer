//! Answers a sandbox gave (what a command takes, what calling it raises) stand for as long as all they read stands, and
//! hang on nothing else: not on the order of the questions, nor on what was asked before.

use crate::support::installed;
use satex::analysis::machine::{Analysis, Checkpoints, Machine};
use satex::analysis::probe::{self, State};
use satex::engine::tex::Sym;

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
    *analysis.sandboxes.lock().unwrap()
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
    let cfg = crate::support::config();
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
    let cfg = crate::support::config();
    let run = Machine::analyze(source, None, &cfg);
    let inside = probe::probe_inside(&run.clone(), sym(&run, "needs")).expect("an answer");
    assert_eq!(inside.spec.items.len(), 1, "inside `ctx` it takes an argument: {inside:?}");
    type Question = fn(&Analysis) -> String;
    let questions: [(&str, Question); 5] = [
        ("inside", |a| format!("{:?}", probe::probe_inside(a, sym(a, "needs")))),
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
