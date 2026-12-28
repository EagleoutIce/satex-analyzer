use satex::analysis::machine::Machine;
use satex::project::config::{Config, Load};

fn triggers() -> Vec<(&'static str, &'static str, &'static str)> {
    include_str!("lint_triggers.txt")
        .lines()
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(|line| {
            let mut cells = line.split('\t');
            (cells.next().unwrap(), cells.next().unwrap_or(""), cells.next().unwrap_or(""))
        })
        .collect()
}

const MATH_RULES: &[&str] =
    &["math-operator-name", "math-punctuation", "dimension-times", "ellipsis-dots", "hand-set-quantity", "wrong-dash"];
const FONT_RULES: &[&str] =
    &["accent-on-dotted-letter", "missing-italic-correction", "stray-italic-correction", "zero-italic-correction"];
const FORMULA: &[&str] = &["math-operator-name", "math-punctuation"];
const INTENDED: &[(&str, &str)] = &[
    ("sentence-capital", "w-cref"),
    ("missing-nonbreaking-space", "w-ref"),
    ("missing-nonbreaking-space", "w-cite"),
    ("wrong-dash", "w-ref"),
    ("wrong-dash", "w-cref"),
];

type Context = (&'static str, &'static str);

fn allowed(rule: &str, trigger: &str, context: &str) -> bool {
    MATH_RULES.contains(&rule) && matches!(context, "math" | "display")
        || FONT_RULES.contains(&rule) && matches!(context, "math" | "display" | "texttt")
        || rule == trigger && FORMULA.contains(&rule) && context == "texttt"
}

fn document(context: Context, cases: &[(&str, &str, &str)]) -> (String, Vec<(u64, u64)>) {
    let mut text = "\\documentclass{article}\n\\usepackage[english]{babel}\n\\usepackage{listings}\n\
                    \\usepackage{url}\n\\usepackage{cleveref}\n\\begin{document}\n\\section{One}\\label{sec:a}\n"
        .to_string();
    let mut blocks = Vec::new();
    for (_, template, word) in cases {
        let body = match context.0.strip_prefix("w-") {
            Some(_) => template.replace('@', context.1),
            None => {
                let filled = template.replace('@', word);
                // `\verb` takes a delimiter the trigger does not hold.
                let wrap = match filled.contains('|') {
                    true => context.1.replace('|', "!"),
                    false => context.1.to_string(),
                };
                wrap.replace("<T>", &filled)
            }
        };
        let start = text.lines().count() as u64 + 1;
        blocks.push((start, start + body.matches('\n').count() as u64));
        text.push_str(&body);
        text.push_str("\n\n");
    }
    text.push_str("\\end{document}\n");
    (text, blocks)
}

fn check(contexts: &[Context], must: bool) {
    if satex::project::paths::which("kpsewhich").is_err() {
        return;
    }
    let all = triggers();
    let prose: Vec<&str> = all.iter().map(|t| t.0).collect();
    crate::support::table(
        contexts,
        |c| c.0,
        |&context| {
            let beside = context.0.starts_with("w-");
            let cases: Vec<_> = all.iter().copied().filter(|t| !beside || t.1.contains('@')).collect();
            let (source, blocks) = document(context, &cases);
            let dir = crate::support::tmp_root().join(format!("satex-contexts-{}-{}", context.0, std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).ok()?;
            let path = dir.join("doc.tex");
            std::fs::write(&path, &source).ok()?;
            let cfg = Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() };
            let analysis = Machine::analyze(&source, Some(&path), &cfg);
            let records = satex::linter::lint(&analysis);
            let _ = std::fs::remove_dir_all(&dir);
            let mut wrong = Vec::new();
            for (&(rule, template, _), &(first, last)) in cases.iter().zip(&blocks) {
                let here: Vec<(&str, String)> = records
                    .iter()
                    .filter(|r| r["path"].as_str().is_some_and(|p| p.ends_with("doc.tex")))
                    .filter(|r| r["line"].as_u64().is_some_and(|l| (first..=last).contains(&l)))
                    .filter_map(|r| Some((r["code"].as_str()?, r["message"].as_str()?.to_string())))
                    .filter(|(code, _)| prose.contains(code))
                    .collect();
                if must {
                    if !here.iter().any(|(code, _)| *code == rule) {
                        wrong.push(format!("{rule} missed `{template}`"));
                    }
                    continue;
                }
                for (code, message) in here {
                    let filler = beside && (code != rule || INTENDED.contains(&(rule, context.0)));
                    if !filler && !allowed(code, rule, context.0) {
                        wrong.push(format!("{code} on `{template}`: {message}"));
                    }
                }
            }
            (!wrong.is_empty()).then(|| wrong.join("; "))
        },
    );
}

#[test]
fn prose_rules_find_their_trigger_in_prose() {
    check(&[("plain", "<T>")], true);
}

#[test]
fn prose_rules_find_their_trigger_in_footnotes() {
    check(&[("footnote", "Text.\\footnote{<T>}")], true);
}

#[test]
fn prose_rules_stay_silent_in_math() {
    check(&[("math", "$<T>$"), ("display", "\\[<T>\\]"), ("w-math", "$x_{42}$"), ("w-paren", "\\(x\\)")], false);
}

#[test]
fn prose_rules_stay_silent_in_code() {
    check(
        &[
            ("verb", "\\verb|<T>|"),
            ("texttt", "\\texttt{<T>}"),
            ("listing", "\\begin{lstlisting}\n<T>\n\\end{lstlisting}"),
            ("verbatim", "\\begin{verbatim}\n<T>\n\\end{verbatim}"),
            ("w-verb", "\\verb|x|"),
            ("w-texttt", "\\texttt{x}"),
        ],
        false,
    );
}

#[test]
fn prose_rules_stay_silent_in_keys_and_urls() {
    check(
        &[
            ("url", "\\url{<T>}"),
            ("label", "\\label{<T>}"),
            ("cite", "\\cite{<T>}"),
            ("cref", "\\cref{<T>}"),
            ("w-url", "\\url{http://x.org}"),
            ("w-ref", "\\ref{sec:a}"),
            ("w-cite", "\\cite{knuth}"),
            ("w-cref", "\\cref{sec:a}"),
        ],
        false,
    );
}

#[test]
fn prose_rules_stay_silent_in_comments() {
    check(&[("comment", "% <T>")], false);
}
