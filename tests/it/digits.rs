//! Packages that read a number digit by digit, given one satex cannot know: what is printed covers what real engines
//! print for each value, with no text of theirs left over that TeX would have read.

use crate::support::installed;
use satex::analysis::facts::Code;

/// The values `\u` stands for in `printed`. `\v` is their last digit, `\w` as many points.
const VALUES: [&str; 4] = ["0", "7", "10", "65535"];

const SETUP: &str = "\\newcount\\u \\u=\\pdfelapsedtime\\relax \\newcount\\v \\v=\\pdfuniformdeviate10\\relax \
                     \\newdimen\\w \\w=\\pdfelapsedtime sp\\relax\n";

/// `(package, expression, printed for each of VALUES)`, by pdfTeX of TeX Live 2026.
const ROWS: &[(&str, &str, [&str; 4])] = &[
    ("", "\\fpeval{\\u+1}", ["1", "8", "11", "65536"]),
    ("", "\\fpeval{\\the\\u+1}", ["1", "8", "11", "65536"]),
    ("", "\\fpeval{\\v+1}", ["1", "8", "1", "6"]),
    ("", "\\fpeval{\\u>5}", ["0", "1", "1", "1"]),
    ("", "\\fpeval{sqrt(\\u)}", ["0", "2.645751311064591", "3.162277660168379", "255.9980468675494"]),
    ("", "\\fpeval{round(\\u/3,2)}", ["0", "2.33", "3.33", "21845"]),
    ("", "\\fpeval{\\w/1pt+1}", ["1", "8", "11", "1536"]),
    ("", "\\inteval{\\u+1}", ["1", "8", "11", "65536"]),
    ("xintexpr", "\\xinteval{\\the\\u+5}", ["5", "12", "15", "65540"]),
    ("xintexpr", "\\xinteval{\\u+5}", ["5", "12", "15", "65540"]),
    ("xintexpr", "\\xinteval{\\the\\v+5}", ["5", "12", "5", "10"]),
    ("xintexpr", "\\xinteval{\\u>5}", ["0", "1", "1", "1"]),
    ("xintexpr", "\\xinteval{round(\\the\\u/3,2)}", ["0", "2.33", "3.33", "21845.00"]),
    (
        "xintexpr",
        "\\xintfloateval{sqrt(\\the\\u)}",
        ["0", "2.645751311064591", "3.162277660168379", "255.9980468675494"],
    ),
    ("xint", "\\xintiiAdd{\\the\\u}{5}", ["5", "12", "15", "65540"]),
    ("xint", "\\xintiiAdd{\\the\\v}{5}", ["5", "12", "5", "10"]),
    ("xint", "\\xintiiCmp{\\the\\u}{5}", ["-1", "1", "1", "1"]),
    ("xint", "\\xintiiMul{\\the\\u}{123456789012}", ["0", "864197523084", "1234567890120", "8090740667901420"]),
    ("bigintcalc", "\\bigintcalcAdd{\\the\\u}{5}", ["5", "12", "15", "65540"]),
    ("bigintcalc", "\\bigintcalcAdd{\\the\\v}{5}", ["5", "12", "5", "10"]),
    ("bigintcalc", "\\bigintcalcCmp{\\the\\u}{5}", ["-1", "1", "1", "1"]),
    (
        "bigintcalc",
        "\\bigintcalcMul{123456789012}{\\the\\u}",
        ["0", "864197523084", "1234567890120", "8090740667901420"],
    ),
    ("intcalc", "\\intcalcAdd{\\the\\u}{5}", ["5", "12", "15", "65540"]),
    ("intcalc", "\\intcalcCmp{\\the\\u}{5}", ["-1", "1", "1", "1"]),
];

/// A scan gives up past `limits.scan_forks` (64) choices. Beside it stand the choices of its page and of nested scans.
const FORKS: u64 = 300;

fn document(package: &str, expression: &str) -> String {
    let load = if package.is_empty() { String::new() } else { format!("\\usepackage{{{package}}}\n") };
    format!("\\documentclass{{article}}\n{load}\\begin{{document}}\n{SETUP}[{expression}]\n\\end{{document}}\n")
}

/// Whether the computed text `shown` may be `text`: `⟨?⟩` any text, another `⟨…⟩` a number, `{a|b}` either.
fn covers(shown: &str, text: &str) -> bool {
    let pattern = regex::Regex::new(r"⟨\?⟩|⟨[^⟩]*⟩|[{|}]|[^⟨{|}]+").unwrap();
    let parts = pattern.find_iter(shown).map(|m| match m.as_str() {
        "⟨?⟩" => ".*".to_string(),
        "{" => "(?:".into(),
        "}" => ")".into(),
        "|" => "|".into(),
        number if number.starts_with('⟨') => "-?[0-9]+".into(),
        literal => regex::escape(literal),
    });
    regex::Regex::new(&format!("^(?:{})$", parts.collect::<String>())).unwrap().is_match(text)
}

#[test]
fn a_text_covers_its_numbers_only() {
    assert!(covers("[⟨?⟩]", "[12]") && covers("[{⟨0 to 9⟩|1⟨0 to 9⟩}]", "[12]"));
    assert!(!covers("[⟨?⟩1@]", "[12]") && !covers("[1]", "[12]"));
}

#[test]
fn unknown_numbers_read_digit_by_digit_leave_no_tail() {
    if !installed() {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("digit-readers"));
    let mut wrong = Vec::new();
    for (package, expression, printed) in ROWS {
        std::fs::write(dir.join("main.tex"), document(package, expression)).unwrap();
        let args = ["query", "typeset", "--format", "json", "-f", "main.tex"];
        let out = crate::support::satex().args(args).current_dir(&dir).output().unwrap();
        let rows: Vec<serde_json::Value> = serde_json::from_slice(&out.stdout).unwrap();
        let paragraphs = rows.iter().filter(|r| r["kind"] == "paragraph").filter_map(|r| r["detail"].as_str());
        let shown = paragraphs.collect::<Vec<_>>().join("¶").replace('·', "");
        for (value, text) in VALUES.iter().zip(printed) {
            if !covers(shown.trim(), &format!("[{text}]")) {
                wrong.push(format!("{expression} for {value}: {shown} is not [{text}]"));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn unknown_numbers_read_digit_by_digit_fork_little() {
    if !installed() {
        return;
    }
    for (package, expression, _) in ROWS {
        let forks = crate::support::analyze_latex(&document(package, expression)).forks;
        assert!(forks <= FORKS, "{expression}: {forks} forks");
    }
}

/// The groups a cut scan's code may take are part of its unknown text. Text that cannot be its argument stays.
#[test]
fn a_cut_scan_keeps_the_text_behind_it() {
    if !installed() {
        return;
    }
    let source = document("bigintcalc", "\\bigintcalcAdd{\\the\\u}{5} z\\def\\after{kept}");
    assert_eq!(crate::support::last_body(&crate::support::analyze_latex(&source), "after"), "kept");
}

/// A body scan given up still ends at its own `}`: a brace `\expandafter` read and put back is one of the body's, and one
/// in the lists dropped closes what the body holds. Bug (str conversion of l3kernel): the `}` went with the lists, and the
/// file was read to its end as the definition.
#[test]
fn a_body_scan_given_up_ends_at_its_own_brace() {
    let bodies = [r"\expandafter\m", r"\expandafter\m{a}b", r"\expandafter\z{\m c}b", r"\w b", r"{\expandafter\m}b"];
    for body in bodies {
        let mut cfg = crate::support::bare();
        cfg.limits.scan_forks = 1;
        let source = format!(
            r"{}\count1=\pdfuniformdeviate 100 \def\d#1{{\ifnum\count1>#1 1\else 2\fi}}\def\z{{}}
              \def\m{{\number\d5\d6\d7\d8 }}\def\w{{{{\m}}}}\edef\x{{{body}}}\edef\y{{y}}\def\After{{}}",
            crate::support::PRELUDE
        );
        let analysis = satex::analysis::machine::Machine::analyze(&source, None, &cfg);
        assert_eq!(crate::support::presence(&analysis, "After"), "1", "after {body}");
        assert_eq!(crate::support::last_body(&analysis, "y"), "y", "after {body}");
        let text = crate::support::last_body(&analysis, "x");
        assert_eq!(text.matches('{').count(), text.matches('}').count(), "{body} gives {text}");
        let raised = |code| !crate::support::diagnosed(&analysis, code).is_empty();
        assert!(raised("undecided-number") && !raised("too-many-braces") && !raised("file-ended"), "after {body}");
    }
}

/// A literal of a definition uses up the digit it matches: `\s1#1!` on 100 to 109 leaves the two digits after the 1, and
/// a digit that is certainly another one does not match.
#[test]
fn a_literal_uses_up_the_digit_it_matches() {
    let source = r"\def\two#1#2#3!{\ifnum#1=0 \def\zero{}\else\def\bad{}\fi
        \ifnum#2=0 \def\low{}\fi \ifnum#2=9 \def\high{}\fi}
        \def\s1#1!{\two#1!}\def\t2#1!{\def\wrong{}}\count2=\pdfuniformdeviate 10 \relax
        \expandafter\s\the\numexpr100+\count2\relax!\expandafter\t\the\numexpr100+\count2\relax!";
    let source = format!("{}{source}", crate::support::PRELUDE);
    let analysis = satex::analysis::machine::Machine::analyze(&source, None, &crate::support::bare());
    let presence = |name| crate::support::presence(&analysis, name);
    assert_eq!(["zero", "bad", "low", "high", "wrong"].map(presence), ["1", "0", "?", "?", "0"]);
}

/// A digit that cannot be the delimiter does not end an argument: of 200000005 to 14 the first is a 2. pdfTeX: `#2` is
/// `;` in every run. Bug (`\xintiiAdd`): one arm took the 2 for the 1.
#[test]
fn a_digit_that_is_no_delimiter_stays_in_the_argument() {
    let source = r"\def\d#11#2#3!#4!{\ifnum#1=2 \def\two{}\fi\ifx;#2\def\semi{}\else\def\bad{}\fi}\def\c#1#2;{\d#11;!1;!}
        \count1=\pdfuniformdeviate 10 \expandafter\c\the\numexpr200000005+\count1\relax;";
    let source = format!("{}{source}", crate::support::PRELUDE);
    let analysis = satex::analysis::machine::Machine::analyze(&source, None, &crate::support::bare());
    assert_eq!(["two", "semi", "bad"].map(|name| crate::support::presence(&analysis, name)), ["1", "1", "0"]);
}

/// A call in the operand of a test, there on some runs only, may take the `\fi`: the skip of the false arm then stays in
/// the `\edef` it stands in. Bug: it read on to the end of the file. pdfLaTeX reads both conversions and what follows.
#[test]
fn a_skip_past_an_approximation_stays_in_its_text() {
    if !installed() {
        return;
    }
    let hex = r"\int_to_Hex:n{\int_rand:n {16777215}}";
    let source = format!(
        "\\documentclass{{article}}\\ExplSyntaxOn\n\\tl_gset:Ne\\g__str_result_tl{{{hex} {hex}}}\n\\use:c{{__str_convert_decode_:}}\n\
         \\use:c{{__str_convert_encode_utf8:}}\n\\def\\After{{}}\\ExplSyntaxOff\\begin{{document}}x\\end{{document}}\n"
    );
    let analysis = crate::support::analyze_latex(&source);
    assert_eq!(crate::support::presence(&analysis, "After"), "1");
    assert_eq!(crate::support::diagnosed(&analysis, "file-ended"), Vec::<String>::new());
}

/// Calls `\g` for each digit of a number, up to `\q`. A digit `0` makes the name `\named`.
const DIGIT_WALK: &str = r"\def\q{\q}\def\n{\expandafter\ifx\csname named\endcsname\relax\fi}\def\g#1{\ifx#1\q 0 \else\ifx0#1\n\fi\expandafter\g\fi}
\count2=\pdfelapsedtime ";

/// Where a scan of digits is given up, the path that goes on stands for all its paths: for each value of the
/// number, and for a name (`\named`) one of them made. pdfTeX reaches each of the five names after either scan: `\count2`
/// 0 defines `\Z` and `\M`, 37 `\S` and `\N`, 120 `\L` and `\M`, 777 `\L` and `\N`.
#[test]
fn a_cut_scan_keeps_each_value_of_its_number() {
    let scans =
        [r"\count3=0\romannumeral0\expandafter\g\the\count2 \q\relax", r"\edef\x{\expandafter\g\the\count2 \q}"];
    for (scan, forks) in scans.into_iter().flat_map(|scan| (1..=8).map(move |n| (scan, n))) {
        let mut cfg = crate::support::bare();
        cfg.limits.scan_forks = forks;
        let tests = r"\ifnum\count2=0 \def\Z{}\else\ifnum\count2<100 \def\S{}\else\def\L{}\fi\fi \ifx\named\none\def\N{}\else\def\M{}\fi";
        let source = format!("{}{DIGIT_WALK}{scan}{tests}", crate::support::PRELUDE);
        let analysis = satex::analysis::machine::Machine::analyze(&source, None, &cfg);
        for name in ["Z", "S", "L", "N", "M"] {
            assert!(crate::support::maybe_defined(&analysis, name), "\\{name} after {scan}, {forks} choices");
        }
    }
}

/// In `\the\count2\q` TeX still reads the register's number and expands `\q`, which calls itself: pdfTeX never ends.
/// The run ends, and says so.
#[test]
fn a_register_number_read_on_into_an_endless_macro_is_said() {
    for scan in [r"\count3=\romannumeral0\expandafter\g\the\count2\q", r"\edef\x{\expandafter\g\the\count2\q}"] {
        for forks in 1..=8 {
            let mut cfg = crate::support::bare();
            cfg.limits.scan_forks = forks;
            let source = format!("{}{DIGIT_WALK}{scan}", crate::support::PRELUDE);
            let analysis = satex::analysis::machine::Machine::analyze(&source, None, &cfg);
            assert!(!analysis.stopped(), "{scan}, {forks} choices: a budget ended the run");
            let said = analysis.facts.diagnostics.iter().any(|d| d.code == Code::EndlessLoop);
            assert!(said, "{scan}, {forks} choices: the endless loop is not said");
        }
    }
}

/// `\n` counts what a loop does, and `\r` holds what it left: `(name, code)`.
const LOOPS: &[(&str, &str)] = &[
    ("a counter", r"\k=0 \a=5 \loop\ifnum\k<\n \advance\k1 \advance\a3 \repeat \edef\r{\the\k,\the\a}"),
    ("text on the right", r"\k=\n \def\t{}\loop\ifnum\k>0 \edef\t{\t\the\k}\advance\k-1 \repeat \edef\r{\t}"),
    ("text on the left", r"\k=\n \def\t{}\loop\ifnum\k>0 \edef\t{\the\k\t}\advance\k-1 \repeat \edef\r{\t}"),
    (
        "a carry",
        r"\k=\n \a=0 \b=7 \loop\ifnum\k>0 \advance\k-1 \advance\b7 \ifnum\b>9 \advance\b-10 \advance\a1 \fi\repeat \edef\r{\the\a;\the\b}",
    ),
    ("a swap", r"\k=\n \a=1 \b=2 \loop\ifnum\k>0 \advance\k-1 \c=\a \a=\b \b=\c \repeat \edef\r{\the\a;\the\b}"),
    (
        "a shift",
        r"\k=\n \def\p{1}\def\q{2}\def\s{3}\loop\ifnum\k>0 \advance\k-1 \let\p\q\let\q\s\edef\s{\s4}\repeat \edef\r{\p;\q;\s}",
    ),
    (
        "its own expansion",
        r"\k=\n \def\m{0}\loop\ifnum\k>0 \advance\k-1 \expandafter\def\expandafter\m\expandafter{\m +1}\repeat \edef\r{\the\numexpr\m\relax}",
    ),
    (
        "an exit by ifx",
        r"\edef\t{\the\n}\def\s{}\loop\edef\p{\expandafter\first\t\relax}\edef\s{\p\s}\edef\t{\expandafter\rest\t}\ifx\t\empty\else\repeat \edef\r{\s}",
    ),
    (
        "an exit by if",
        r"\k=\n \a=3 \def\s{y}\loop\ifnum\k<1 \def\s{n}\else\advance\a2 \advance\k-1 \fi\if\s y\repeat \edef\r{\the\a}",
    ),
    (
        "a late write",
        r"\k=\n \a=0 \def\p{no}\loop\ifnum\k>0 \advance\k-1 \advance\a1 \ifnum\a=7 \def\p{yes}\fi\repeat \edef\r{\p}",
    ),
    (
        "a loop in a loop",
        r"\k=\n \a=0 \loop\ifnum\k>0 \b=\k {\loop\ifnum\b>0 \global\advance\a1 \advance\b-1 \repeat}\advance\k-1 \repeat \edef\r{\the\a}",
    ),
    (
        "a call of itself",
        r"\def\go#1#2{\ifnum#1>0 \expandafter\go\expandafter{\the\numexpr#1-1\expandafter}\expandafter{\the\numexpr#2+7\expandafter}\else#2\fi}\edef\r{\go{\the\n}{3}}",
    ),
];

/// Packages that calculate by assignments, in the same form.
const CALCULATIONS: &[(&str, &str)] = &[
    ("fp", r"\FPadd\r{\the\n}{1}"),
    ("fp", r"\FPmul\r{\the\n}{2.5}"),
    ("fp", r"\FPifgt{\the\n}{5}\def\r{y}\else\def\r{n}\fi"),
    ("xlop", r"\opadd*{\the\n}{1}{r}\opexport{r}\r"),
    ("xlop", r"\opcmp{\the\n}{5}\edef\r{\ifopgt g\else\ifopeq e\else l\fi\fi}"),
    ("pgfmath", r"\pgfmathparse{\the\n+1}\let\r\pgfmathresult"),
    ("pgfmath", r"\pgfmathtruncatemacro\r{min(\the\n,9)+1}"),
];

/// What `\r` is written as after `code`, on each path, for each `\n` in turn. The `\write` has a line of its own, so a
/// message of any text there (`…`) is that one, and stands for any `\r`.
fn written(package: &str, code: &str, values: &[String]) -> Vec<String> {
    let load = if package.is_empty() { String::new() } else { format!("\\usepackage{{{package}}}") };
    let runs = (values.iter())
        .map(|n| format!("\\begingroup\\n={n}\\relax {code}%\n\\immediate\\write16{{@@\\r!}}%\n\\endgroup\n"));
    let head = format!(
        "\\documentclass{{article}}{load}\\newcount\\n \\newcount\\k \\newcount\\a \\newcount\\b \\newcount\\c\n\
         \\def\\first#1#2\\relax{{#1}}\\def\\rest#1{{}}\n\\begin{{document}}\n"
    );
    let source = format!("{head}{}\\end{{document}}\n", runs.collect::<String>());
    let writes: Vec<u64> = (1..).zip(source.lines()).filter(|(_, l)| l.contains("{@@\\r!}")).map(|(n, _)| n).collect();
    // tests run side by side: each folder is one test's
    let test = std::thread::current().name().unwrap_or("digits").replace("::", "-");
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join(test));
    std::fs::write(dir.join("main.tex"), source).unwrap();
    let args = ["query", "occurrences", "--format", "json", "-f", "main.tex"];
    let out = crate::support::satex().args(args).current_dir(&dir).output().unwrap();
    let rows: Vec<serde_json::Value> = serde_json::from_slice(&out.stdout).unwrap();
    let own = rows.iter().filter(|r| {
        r["kind"] == "message"
            && r["file"].as_str().is_some_and(|f| f.ends_with("main.tex"))
            && r["line"].as_u64().is_some_and(|l| writes.contains(&l))
    });
    let texts = own.filter_map(|r| r["key"].as_str()).filter_map(|key| match key.trim() {
        "…" => Some(key),
        _ => key.strip_prefix("@@"),
    });
    texts.map(|t| t.trim_end_matches('!').to_string()).collect()
}

/// Whether the written text `shown` may be `text`: `\0..9…` is a number in its interval, a part of one (`\0..9@2:1:2:…`)
/// any digits, `…` any text. A number may stand for unknown text behind it too, from the next space or point on.
fn may_be(shown: &str, text: &str) -> bool {
    let pattern = regex::Regex::new(r"(?s)\\?(-?\d+)\.\.(-?\d+)(@[\d:]*)?… ?|… ?|.").unwrap();
    let (mut parts, mut within) = (String::new(), Vec::new());
    for m in pattern.captures_iter(shown) {
        match (m.get(1), m.get(3)) {
            (Some(_), Some(_)) => parts.push_str("[0-9]*"),
            (Some(_), None) => {
                parts.push_str("(-?[0-9]+)(?:[ .,].*)?");
                within.push((m[1].parse::<i64>().unwrap(), m[2].parse::<i64>().unwrap()));
            }
            _ if m[0].starts_with('…') => parts.push_str(".*"),
            _ => parts.push_str(&regex::escape(&m[0])),
        }
    }
    let Some(found) = regex::Regex::new(&format!("^{parts}$")).unwrap().captures(text) else { return false };
    within.iter().zip(1..).all(|(&(lo, hi), k)| found[k].parse().is_ok_and(|n: i64| (lo..=hi).contains(&n)))
}

#[test]
fn a_written_text_covers_its_numbers_only() {
    assert!(may_be(r"\0..20… .\0..9@10:1:2:… ", "17.5") && may_be("… ", "x") && may_be(r"\0..20… ", "17.5"));
    assert!(!may_be(r"\0..5… .\0..9@10:1:2:… ", "17.5") && !may_be(r"\0..5… ", "17") && !may_be("", "1"));
}

/// The state after a loop of unknown length covers the state after each number of passes.
fn covers_each_pass(rows: &[(&str, &str, &str)]) {
    if !installed() {
        return;
    }
    let counts: Vec<String> = (0..=20).map(|n| n.to_string()).collect();
    let mut wrong = Vec::new();
    for (name, package, code) in rows {
        let each = written(package, code, &counts);
        assert_eq!(each.len(), counts.len(), "{name}: known counts take one path each: {each:?}");
        let any = written(package, code, &["\\pdfelapsedtime".to_string()]);
        let missing = each.iter().enumerate().find(|(_, text)| !any.iter().any(|shown| may_be(shown, text)));
        wrong.extend(missing.map(|(n, text)| format!("{name} after {n}: {text} is none of {any:?}")));
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

fn loops_cover_each_length(k: usize) {
    covers_each_pass(&crate::part(LOOPS, k).map(|&(name, code)| (name, "", code)).collect::<Vec<_>>());
}
parts!(a_loop_of_unknown_length_covers_each_length => loops_cover_each_length);

#[test]
fn a_calculation_with_an_unknown_number_covers_each_number() {
    covers_each_pass(&CALCULATIONS.iter().map(|&(package, code)| (code, package, code)).collect::<Vec<_>>());
}
