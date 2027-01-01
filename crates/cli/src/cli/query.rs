use crate::util::style;
use std::io::Write;
use std::path::Path;

use serde_json::{Value as Json, json};

use super::{Context, Output, parse_filter};
use crate::project::config::Config;
use crate::queries::debug;
use crate::queries::graph_view::{self, Asked};
use crate::queries::query::{self, Query, Record};
use crate::queries::request::takes;
pub use crate::queries::request::{answer_request, answer_traced, reads_arguments, run_request_value};

/// What `satex query NAME --help` prints, or nothing for a name no query has.
pub fn help(name: &str) -> Option<String> {
    let query = Query::parse(name)?;
    let name = query.name();
    let takes = takes(name);
    let about = query.about();
    let mut out = format!("{}{}\n\nExamples\n", about[..1].to_uppercase(), &about[1..]);
    for example in query.examples() {
        let file = if query.reads_document() { " -f main.tex" } else { "" };
        out += &format!("  satex query {example}{file}\n");
    }
    out += "\nOptions\n";
    let mut option = |name: &str, does: &str| out += &format!("  {name:<20} {does}\n");
    match query {
        Query::Produces => option("TEXT", "the text to look for"),
        Query::Options => option("NAME", "the command or environment that takes the options"),
        Query::Scope => {}
        _ if takes.contains(&"names") => option("NAME…", "what to ask about"),
        _ => option("NAME…", "only the rows about these commands, packages or files"),
    }
    if query == Query::Keys {
        option("/PATH", "only the keys under this path");
    }
    if takes.contains(&"at") {
        option("--at LINE:COL", "the place to ask at, also `preamble`, `document` or `after:PACKAGE`");
    }
    if takes.contains(&"all") || matches!(query, Query::Summary | Query::Recursion | Query::SideEffects) {
        option("--all", "everything, not the usual selection");
    }
    match query {
        Query::Summary => option("--depth N", "how deep the load tree goes"),
        Query::Compat => option("--texlive RANGE", "the releases, as `2019..2026`"),
        Query::Clones => {
            option("--installed", "compare with the installed packages");
            option("--against PATH", "compare with this package folder or file");
        }
        _ => {}
    }
    option("--filter EXPR", "only the rows that match, as `name~^my and file=main.tex`");
    option("--format FORMAT", "text, json, csv, markdown, …");
    if query.reads_document() {
        option("-f FILE", "the document, else the one in this folder");
    }
    out += "\nAll queries: satex query --list\nAll options: satex query --help\n";
    Some(out)
}

const LOOK_UP: &str = "Look up a command: satex query explain '\\section'";

/// All queries by group, each with what it answers and an example.
pub fn listing() -> String {
    let (mut out, mut group) = (String::new(), "");
    for (name, query) in Query::listed() {
        if query.group() != group {
            group = query.group();
            out += &format!("{}{group}\n", if out.is_empty() { "" } else { "\n" });
        }
        out += &format!("  {name:<17} {}\n  {:<17} satex query {}\n", query.about(), "", query.examples()[0]);
    }
    out + &format!("\nMore on one: satex query NAME --help\n{LOOK_UP}\n")
}

fn such_as(query: Query) -> String {
    format!("such as `satex query {}`", query.examples()[0])
}

fn next_step() -> String {
    format!("`satex query --list` names them all\n{LOOK_UP}")
}

/// For `satex query` alone.
pub fn unnamed() -> String {
    format!("no query named. {}", next_step())
}

pub fn known(name: &str, text: bool, prefix: bool, for_: Option<&str>, args: &[String]) -> Result<Query, String> {
    let query = Query::parse(name).ok_or_else(|| {
        let names: Vec<String> = Query::listed().map(|(name, _)| name.to_string()).collect();
        let near = crate::util::nearest::closest(name, &names).map(|n| format!(", did you mean `{n}`?"));
        format!("unknown query `{name}`{} {}", near.unwrap_or(".".into()), next_step())
    })?;
    let takes = takes(name);
    match (query, text, for_) {
        (Query::Produces, false, _) if args.is_empty() => {
            Err(format!("`produces` needs the text to look for, {}", such_as(query)))
        }
        (Query::Options, _, None | Some("")) if args.is_empty() => {
            Err(format!("`options` needs a command or environment, {}", such_as(query)))
        }
        (_, true, _) if !takes.contains(&"text") => {
            Err(format!("`--text` is what the `produces` query looks for, not `{name}`"))
        }
        (_, _, Some(for_)) if !takes.contains(&"name") => {
            Err(format!("`--for {for_}` is what the `options` query takes, not `{name}`"))
        }
        _ if prefix && !takes.contains(&"prefix") => Err(format!("`--prefix` narrows the `keys` query, not `{name}`")),
        _ => Ok(query),
    }
}

/// Refuses an option only other queries take, rather than answer as if it were not there.
pub fn foreign(query: Query, given: &[(&str, bool)]) -> Result<(), String> {
    let clones = (Query::Clones.name(), query == Query::Clones);
    for &(flag, _) in given.iter().filter(|g| g.1) {
        let (owner, takes_it) = match flag {
            "--at" => ("explain, scope and dependency-graph", takes(query.name()).contains(&"at")),
            "--depth" => ("summary", query == Query::Summary),
            "--texlive" => ("compat and tlver", matches!(query, Query::Compat | Query::Tlver)),
            _ => clones,
        };
        if !takes_it {
            return Err(format!("`{flag}` is for {owner}, not `{}`", query.name()));
        }
    }
    Ok(())
}

/// The rows about one of `names`: a control sequence with or without its backslash, a package with or without its `.sty`.
pub fn of_names(query: &str, rows: Vec<Record>, names: &[String]) -> Result<Vec<Record>, String> {
    const ABOUT: [&str; 4] = ["name", "package", "file", "path"];
    if names.is_empty() || rows.is_empty() {
        return Ok(rows);
    }
    if !rows.iter().any(|r| ABOUT.iter().any(|f| r.contains_key(*f))) {
        let fields: std::collections::BTreeSet<&str> = rows.iter().flat_map(|r| r.keys().map(String::as_str)).collect();
        let (first, all) = (fields.first().unwrap_or(&"kind"), fields.iter().copied().collect::<Vec<_>>().join(", "));
        return Err(format!(
            "the rows of `{query}` have no name to find `{}` by. Filter by a field, as `--filter '{first}={}'`: {all}",
            names.join(" "),
            names[0],
        ));
    }
    let bare = |s: &str| s.strip_prefix('\\').unwrap_or(s).to_string();
    let is = |value: &str, name: &str| {
        let file = Path::new(value);
        bare(value) == bare(name)
            || file.file_name().is_some_and(|f| f == name)
            || file.extension().is_some() && file.file_stem().is_some_and(|f| f == name)
    };
    let about = |r: &Record, name: &str| {
        ABOUT.iter().filter_map(|f| r.get(*f).and_then(Json::as_str)).any(|value| is(value, name))
    };
    Ok(rows.into_iter().filter(|r| names.iter().any(|name| about(r, name))).collect())
}

#[allow(clippy::too_many_arguments)]
pub fn run(
    context: &Context,
    name: Option<&str>,
    filter: Option<&str>,
    text: Option<&str>,
    prefix: Option<&str>,
    for_: Option<&str>,
    args: &[String],
    all: bool,
    at: Option<&str>,
    list: bool,
    out: &mut impl Write,
) -> Result<Output, String> {
    if list && context.format.is_text() && filter.is_none() {
        let _ = write!(out, "{}", listing());
        return Ok(Output::Done);
    }
    if list {
        let names = Query::listed().map(|(name, query)| {
            Record::from_iter([
                ("name".to_string(), json!(name)),
                ("group".to_string(), json!(query.group())),
                ("about".to_string(), json!(query.about())),
                ("since".to_string(), json!(query.since())),
                ("example".to_string(), json!(format!("satex query {}", query.examples()[0]))),
            ])
        });
        return Ok(Output::Records(names.collect()));
    }
    let name = name.ok_or_else(unnamed)?;
    let query = known(name, text.is_some(), prefix.is_some(), for_, args)?;
    let (mut text, mut prefix, mut for_, mut args) = (text, prefix, for_, args);
    if let Some((first, rest)) = args.split_first() {
        let asked = match query {
            Query::Produces => Some(&mut text),
            Query::Options => Some(&mut for_),
            Query::Keys if first.starts_with('/') => Some(&mut prefix),
            _ => None,
        };
        if let Some(asked) = asked.filter(|asked| asked.is_none()) {
            (*asked, args) = (Some(first.as_str()), rest);
        }
    }
    let filter = parse_filter(filter)?;
    let keep = |found: Vec<Record>| -> Result<Vec<Record>, String> {
        super::known_fields(&filter, &found, "record")?;
        let found: Vec<Record> = found.into_iter().filter(|r| filter.accepts(r)).collect();
        if takes(name).contains(&"names") { Ok(found) } else { of_names(name, found, args) }
    };
    match (query, text, for_) {
        (Query::Produces, Some(text), _) => {
            return keep(query::produces(context.analysis, context.source, text)).map(Output::Records);
        }
        (Query::Keys, ..) => return keep(query::all_keys(context.analysis, prefix)).map(Output::Records),
        (Query::Options, _, Some(for_)) => return keep(query::options(context.analysis, for_)).map(Output::Records),
        (Query::DependencyGraph, ..) => {
            use crate::cli::format::Format;
            let whole = matches!(context.format, Format::Json | Format::Csv);
            let asked = Asked { names: args, at, all };
            let view = graph_view::view(context.analysis, context.source, &asked, whole)?;
            let records = keep(query::dependency_graph(context.analysis, view.as_ref()))?;
            return Ok(match view.and_then(|view| graph_view::left_out(context.analysis, &view)) {
                Some(said) => Output::Partial(records, said),
                None => Output::Records(records),
            });
        }
        (Query::FeatureModel, ..) => {
            let records = keep(crate::queries::features::feature_model(context.analysis, args)?)?;
            use crate::cli::format::Format;
            if matches!(context.format, Format::Uvl | Format::Dot) {
                let _ = write!(out, "{}", crate::queries::features::render(&records, context.format == Format::Dot));
                return Ok(Output::Done);
            }
            return Ok(Output::Records(records));
        }
        _ => {}
    }
    let mut said = None;
    let found = match query {
        Query::Compat => {
            let (records, missing) = crate::queries::compat::answer(context.analysis)?;
            said = missing;
            records
        }
        _ => crate::queries::request::run(context.analysis, query),
    };
    let mut records = keep(found)?;
    if matches!(query, Query::Recursion | Query::SideEffects) && !all && context.format.is_text() {
        let before = records.len();
        records.retain(|r| !r.get("path").and_then(Json::as_str).is_some_and(query::format_file));
        let hidden = before - records.len();
        said = (hidden > 0).then(|| format!("{hidden} more in the format's files, `--all` shows them"));
    }
    if query == Query::Typeset && context.format.is_text() {
        for r in &super::render::shown(records) {
            let field = |k: &str| r.get(k).and_then(Json::as_str).unwrap_or("");
            let (kind, mut detail) = (field("kind"), field("detail").to_string());
            match r.get("covered").map(|c| c.is_boolean()) {
                Some(true) => detail.push_str("  (covered)"),
                Some(false) => detail.push_str("  (partly covered)"),
                None => {}
            }
            match (r.get("line"), r.get("col"), field("origin")) {
                (Some(l), Some(c), origin) if origin != "library" => {
                    let _ = writeln!(out, "{l}:{c}  {kind}  {detail}");
                }
                _ => {
                    let _ = writeln!(out, "{kind}  {detail}");
                }
            }
        }
        return Ok(Output::Done);
    }
    Ok(match said {
        Some(said) => Output::Partial(records, said),
        None => Output::Records(records),
    })
}

pub fn trace_compact(
    context: &Context,
    filter: Option<&str>,
    internal: bool,
    file: Option<&str>,
    out: &mut impl Write,
) -> Result<Output, String> {
    let (analysis, filter) = (context.analysis, parse_filter(filter)?);
    let rows = debug::steps(analysis, |e| internal || debug::user_code(analysis, e));
    super::known_fields(&filter, &rows, "step")?;
    let named = file.and_then(|name| {
        (0..analysis.files.len() as crate::engine::tex::FileId)
            .find(|&f| crate::project::config::names_file(analysis.file_name(f), name))
    });
    let id = named.unwrap_or(analysis.main_file);
    let source = match named.filter(|&f| f != analysis.main_file) {
        Some(f) => crate::project::overlay::read_to_string(std::path::Path::new(analysis.file_name(f)))
            .map_err(|e| format!("{}: {e}", analysis.file_name(f)))?,
        None => context.source.to_string(),
    };
    let lines = debug::compact(&rows, analysis.short_name(id), &source, |r| filter.accepts(r));
    for line in &lines {
        let _ = writeln!(out, "{line}");
    }
    Ok(if lines.is_empty() { Output::Records(Vec::new()) } else { Output::Done })
}

pub fn no_steps(analysis: &crate::analysis::machine::Analysis, cfg: &Config, source: &str, filtered: bool) -> String {
    if filtered && analysis.trace.iter().next().is_some() {
        return "no step matches the filter".into();
    }
    let range = |(a, b): (u64, u64)| match (a == b, b >= u64::from(u32::MAX)) {
        (true, _) => a.to_string(),
        (false, true) => format!("{a}:"),
        (false, false) => format!("{a}:{b}"),
    };
    let mut why = String::from("nothing ran");
    if let Some((first, last)) = cfg.trace_lines {
        let id = (0..analysis.files.len() as crate::engine::tex::FileId).find(|&f| match &cfg.trace_file {
            Some(name) => crate::project::config::names_file(analysis.file_name(f), name),
            None => f == analysis.main_file,
        });
        let Some(id) = id else {
            return format!("no file `{}` was read", cfg.trace_file.as_deref().unwrap_or_default());
        };
        let name = analysis.short_name(id);
        let text = match id == analysis.main_file {
            true => Some(source.to_string()),
            false => crate::project::overlay::read_to_string(std::path::Path::new(analysis.file_name(id))).ok(),
        };
        if let Some(count) = text.map(|t| t.lines().count() as u32).filter(|&n| first > n) {
            return format!("{name} has {count} lines");
        }
        why = format!("nothing ran on {name}:{}", range((first.into(), last.into())));
    }
    if let Some(steps) = cfg.trace_steps {
        why = match cfg.trace_lines {
            Some(_) => format!("{why} in steps {}", range(steps)),
            None => format!("the run has no step {}", range(steps)),
        };
    }
    match super::render::incomplete(analysis, 0) {
        Some(reason) => format!("{why}, incomplete: {reason}"),
        None => why,
    }
}

pub fn trace(
    context: &Context,
    filter: Option<&str>,
    interactive: bool,
    internal: bool,
    file: Option<&str>,
    out: &mut impl Write,
) -> Result<Output, String> {
    let (analysis, filter) = (context.analysis, parse_filter(filter)?);
    let keep = |e: &crate::analysis::machine::Event| internal || debug::user_code(analysis, e);
    #[cfg(not(target_os = "emscripten"))]
    if interactive && crate::cli::stepper::wanted() {
        let mut steps = debug::steps(analysis, keep);
        steps.retain(|r| filter.accepts(r));
        if steps.is_empty() {
            return Err("no step to show: the range holds none of the document's commands".into());
        }
        let inner = |from: u64, to: u64| {
            debug::steps(analysis, |e| e.index.is_some_and(|i| (from..to).contains(&u64::from(i))))
        };
        if crate::cli::stepper::run(steps, &inner) {
            return Ok(Output::Done);
        }
    }
    if interactive {
        step_through(analysis, file, keep, context.links, out);
        return Ok(Output::Done);
    }
    let mut records = debug::steps(analysis, keep);
    records.retain(|r| filter.accepts(r));
    use crate::cli::format::Format;
    for record in records.iter_mut().filter(|_| context.format != Format::Json) {
        record.remove("parameters");
        record.remove("body");
        if context.format != Format::Csv {
            record.remove("state");
        }
    }
    Ok(Output::Records(records))
}

const KEYS: &str = "Enter or [e]nter call, step [o]ver call, next [l]ine, [s] LINE to go to a line, [c]ontinue, [q]uit";

fn step_through(
    analysis: &crate::analysis::machine::Analysis,
    file: Option<&str>,
    keep: impl Fn(&crate::analysis::machine::Event) -> bool,
    links: crate::cli::render::Links,
    out: &mut impl Write,
) {
    use debug::Fields;
    let steps = debug::Steps::new(analysis);
    let total = analysis.trace.last().and_then(|e| e.index).map_or(0, |i| i + 1);
    let ansi = matches!(
        anstream::stdout().current_choice(),
        anstream::ColorChoice::Always | anstream::ColorChoice::AlwaysAnsi
    );
    let (bold, gray) = (style::STRONG, style::SECONDARY);
    let paint = |look: style::Style, text: &str| match ansi {
        true => style::paint(look, text),
        false => text.to_string(),
    };
    let mut stdin = std::io::stdin().lock();
    let mut sources: crate::fixed::HashMap<String, Option<Vec<String>>> = Default::default();
    let mut run_on = false;
    let mut hidden: Option<(u32, u32)> = None;
    let flush = |hidden: &mut Option<(u32, u32)>, out: &mut dyn Write| {
        if let Some((from, to)) = hidden.take() {
            let skipped = format!(
                "[{}/{total}] -> [{}/{total}]  {} internal steps skipped (use --include-internal)",
                from + 1,
                to + 1,
                to - from + 1
            );
            let _ = writeln!(out, "{}", paint(gray, &skipped));
        }
    };
    enum Skip {
        Over(u16),
        NextLine(u32),
        ToLine(u32),
    }
    let mut skip: Option<Skip> = None;
    let mut here = 0;
    for event in &analysis.trace {
        let main = event.span.line > 0
            && match file {
                Some(name) => crate::project::config::names_file(analysis.file_name(event.span.file), name),
                None => event.span.file == analysis.main_file,
            };
        let index = event.index.unwrap_or(event.nth);
        if !keep(event) {
            hidden = Some(hidden.map_or((index, index), |(from, _)| (from, index)));
            continue;
        }
        let skipped = match skip {
            Some(Skip::Over(depth)) => event.depth > depth,
            Some(Skip::NextLine(line)) => !(main && event.span.line != line),
            Some(Skip::ToLine(line)) => !(main && event.span.line >= line),
            None => false,
        };
        if skipped {
            continue;
        }
        skip = None;
        if main {
            here = event.span.line;
        }
        flush(&mut hidden, out);
        let r = steps.record(event);
        let (name, path) = (r.text("name"), analysis.file_name(event.span.file));
        let linked = crate::cli::render::hyperlink(name, &crate::cli::render::file_url(path), links);
        let shown = if ansi { paint(bold, &linked) } else { name.to_string() };
        let _ = writeln!(
            out,
            "[{}/{total}] {} {shown}  {}:{}:{}  depth {}",
            index + 1,
            paint(crate::cli::render::step_style(event.kind), event.kind.as_str()),
            r.text("file"),
            event.span.line,
            crate::cli::render::shown_col(path, event.span.line, event.span.col),
            event.depth
        );
        if let Some((head, tail)) = window(&mut sources, path, event.span.line, event.span.col, name.chars().count()) {
            let lead = format!("l.{} ", event.span.line);
            let pad = " ".repeat(lead.chars().count() + head.chars().count());
            let _ = writeln!(out, "  {}", paint(gray, &format!("{lead}{head}")));
            let _ = writeln!(out, "  {}", paint(gray, &format!("{pad}{tail}")));
        }
        let args: Vec<String> =
            r.list("arguments").iter().map(|a| format!("{{{}}}", a.as_str().unwrap_or(""))).collect();
        let macro_ =
            (!r.text("body").is_empty()).then(|| format!("{name}{} -> {}", r.text("parameters"), r.text("body")));
        for (label, text) in [
            ("took", r.text("detail")),
            ("macro", macro_.as_deref().unwrap_or("")),
            ("args", &args.join(" ")),
            ("inserts", r.text("inserts")),
        ] {
            if !text.is_empty() {
                let _ = writeln!(out, "  {:<9}{text}", format!("{label}:"));
            }
        }
        if run_on {
            continue;
        }
        let mut said = "";
        loop {
            let _ = write!(out, "{said}  {KEYS}\n> ");
            let _ = out.flush();
            let mut line = String::new();
            let read = std::io::BufRead::read_line(&mut stdin, &mut line);
            if !std::io::IsTerminal::is_terminal(&std::io::stdin()) {
                let _ = writeln!(out);
            } else if ansi {
                let up = style::up(2 + usize::from(!said.is_empty())) + style::FRAME_CLEAR;
                let _ = out.write_all(up.as_bytes());
            }
            let to_line = line.trim().strip_prefix('s').and_then(|n| n.trim().parse().ok());
            match (read, line.trim()) {
                (Ok(0) | Err(_), _) | (_, "c") => run_on = true,
                (_, "q") => return,
                (_, "" | "e") => {}
                (_, "o") => skip = Some(Skip::Over(event.depth)),
                (_, "l") => skip = Some(Skip::NextLine(here)),
                _ if to_line.is_some() => skip = to_line.map(Skip::ToLine),
                (_, key) => {
                    said = if matches!(key, "?" | "h") { "  keys:\n" } else { "  unknown key, one of:\n" };
                    continue;
                }
            }
            break;
        }
    }
    flush(&mut hidden, out);
    let _ = writeln!(out, "-- end of the trace: {} events --", analysis.trace.len());
    let text = analysis.typeset.split_whitespace().collect::<Vec<_>>().join(" ");
    if !text.is_empty() {
        let _ = writeln!(out, "{}\n{text}", paint(bold, "output:"));
    }
}

fn window(
    cache: &mut crate::fixed::HashMap<String, Option<Vec<String>>>,
    path: &str,
    line: u32,
    col: u32,
    width: usize,
) -> Option<(String, String)> {
    let lines = cache
        .entry(path.to_string())
        .or_insert_with(|| {
            crate::project::overlay::read_to_string(std::path::Path::new(path))
                .ok()
                .map(|t| t.lines().map(str::to_string).collect())
        })
        .as_ref()?;
    let raw = lines.get(line.checked_sub(1)? as usize)?;
    // a column counts what the engine reads, the window counts characters
    let at = raw[..crate::engine::source::byte_of_col(raw, col)].chars().count();
    let text: Vec<char> = raw.chars().collect();
    let end = at.saturating_add(width).min(text.len());
    let (from, to) = (end.saturating_sub(50), (end + 50).min(text.len()));
    let cut = |a: usize, b: usize| text[a..b].iter().collect::<String>();
    let head = format!("{}{}", if from > 0 { "…" } else { "" }, cut(from, end));
    let tail = format!("{}{}", cut(end, to), if to < text.len() { "…" } else { "" });
    Some((head, tail))
}

pub fn run_request(
    request: &str,
    cfg: &Config,
    cli_file: Option<&Path>,
    out: &mut impl Write,
) -> Result<Output, String> {
    let text = read_request(request)?;
    let body: Json = serde_json::from_str(&text).map_err(|e| format!("{request}: {e}"))?;
    let answers = run_request_value(&body, cfg, cli_file)?;
    let _ = write!(out, "{}", super::json_text(&answers)?);
    Ok(Output::Done)
}

pub fn request_file(request: &str) -> Result<Option<std::path::PathBuf>, String> {
    let body: Json = serde_json::from_str(&read_request(request)?).map_err(|e| format!("{request}: {e}"))?;
    Ok(body.get("file").and_then(Json::as_str).map(std::path::PathBuf::from))
}

fn read_request(request: &str) -> Result<String, String> {
    if request == "-" {
        // read once, as the settings need the request's document too
        static PIPED: std::sync::OnceLock<Result<String, String>> = std::sync::OnceLock::new();
        return PIPED.get_or_init(|| std::io::read_to_string(std::io::stdin()).map_err(|e| e.to_string())).clone();
    }
    crate::util::open_given(request.as_ref()).and_then(std::io::read_to_string).map_err(|e| format!("{request}: {e}"))
}
