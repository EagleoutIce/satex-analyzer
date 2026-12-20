use std::io::Write;
use std::path::Path;

use serde_json::{Value as Json, json};

use super::{Context, Output, parse_filter};
use crate::analysis::machine::Machine;
use crate::project::config::Config;
use crate::queries::query::{self, Query, Record};

/// The query `name` names, with the flags only some queries take checked against it: what
/// `satex query` tells before any analysis runs.
pub fn known(name: &str, text: bool, prefix: bool, for_: Option<&str>) -> Result<Query, String> {
    let query =
        Query::parse(name).ok_or_else(|| format!("unknown query `{name}`. `satex query --list` names them all"))?;
    match (query, text, for_) {
        (Query::Produces, false, _) => Err("the `produces` query needs the text to look for: --text TEXT".into()),
        (Query::Options, _, None) => Err("the `options` query needs a name: --for NAME".into()),
        (q, true, _) if q != Query::Produces => {
            Err(format!("`--text` is what the `produces` query looks for, not `{name}`"))
        }
        (q, _, Some(for_)) if q != Query::Options => {
            Err(format!("`--for {for_}` is what the `options` query takes, not `{name}`"))
        }
        (q, _, _) if prefix && q != Query::Pgfkeys => {
            Err(format!("`--prefix` narrows the `pgfkeys` query, not `{name}`"))
        }
        _ => Ok(query),
    }
}

#[allow(clippy::too_many_arguments)]
pub fn run(
    context: &Context,
    name: Option<&str>,
    filter: Option<&str>,
    text: Option<&str>,
    prefix: Option<&str>,
    for_: Option<&str>,
    list: bool,
    out: &mut impl Write,
) -> Result<Output, String> {
    if list {
        let names = Query::ALL.iter().map(|(name, query)| {
            Record::from_iter([
                ("name".to_string(), json!(*name)),
                ("group".to_string(), json!(query.group())),
                ("about".to_string(), json!(query.about())),
                ("since".to_string(), json!(query.since())),
            ])
        });
        return Ok(Output::Records(names.collect()));
    }
    let name = name.ok_or("expected a query name. Try --list")?;
    let query = known(name, text.is_some(), prefix.is_some(), for_)?;
    let filter = parse_filter(filter)?;
    let kept = |found: Vec<Record>| {
        super::known_fields(&filter, &found, "record")?;
        Ok(Output::Records(found.into_iter().filter(|r| filter.accepts(r)).collect()))
    };
    match (query, text, for_) {
        (Query::Produces, Some(text), _) => return kept(query::produces(context.analysis, context.source, text)),
        (Query::Pgfkeys, ..) => return kept(query::pgfkeys(context.analysis, prefix)),
        (Query::Options, _, Some(for_)) => return kept(query::options(context.analysis, for_)),
        _ => {}
    }
    let all = query::run(context.analysis, query, &crate::queries::query::Filter::Always);
    super::known_fields(&filter, &all, "record")?;
    let records: Vec<Record> = all.into_iter().filter(|r| filter.accepts(r)).collect();
    if query == Query::Typeset && context.format.is_text() {
        for r in &records {
            let field = |k: &str| r.get(k).and_then(Json::as_str).unwrap_or("");
            let (kind, detail) = (field("kind"), field("detail"));
            // A library's own line says nothing about the document.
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
    Ok(Output::Records(records))
}

/// `trace --compact`: [`query::compact_trace`] of the whole run, as text.
pub fn trace_compact(context: &Context, out: &mut impl Write) -> Result<Output, String> {
    let analysis = context.analysis;
    let rows = query::run(analysis, Query::Trace, &parse_filter(None)?);
    let file = analysis.short_name(analysis.main_file);
    for line in query::compact_trace(&rows, file, context.source) {
        let _ = writeln!(out, "{line}");
    }
    Ok(Output::Done)
}

pub fn trace(
    context: &Context,
    filter: Option<&str>,
    interactive: bool,
    internal: bool,
    file: Option<&str>,
    out: &mut impl Write,
) -> Result<Output, String> {
    #[cfg(not(target_os = "emscripten"))]
    if interactive && crate::cli::stepper::wanted() {
        let (analysis, filter) = (context.analysis, parse_filter(filter)?);
        let mut steps = query::trace(analysis, |e| internal || user_code(analysis, e));
        steps.retain(|r| filter.accepts(r));
        if steps.is_empty() {
            return Err("no step to show: the range holds none of the document's commands".into());
        }
        let inner = |from: u64, to: u64| query::trace(analysis, |e| (from..to).contains(&u64::from(e.index)));
        if crate::cli::stepper::run(steps, &inner) {
            return Ok(Output::Done);
        }
    }
    if interactive {
        step_through(context.analysis, file, internal, context.links, out);
        return Ok(Output::Done);
    }
    let analysis = context.analysis;
    let mut records = query::run(analysis, Query::Trace, &parse_filter(filter)?);
    if !internal {
        records.retain(|r| of_document(analysis, r));
    }
    // A table has no room for a call's definition; `--interactive` and JSON show it.
    // A dev-mode state goes to JSON and CSV (one JSON cell), not to a table.
    use crate::plugins::format::Format;
    for record in records.iter_mut().filter(|_| context.format != Format::Json) {
        record.remove("parameters");
        record.remove("body");
        if context.format != Format::Csv {
            record.remove("state");
        }
    }
    Ok(Output::Records(records))
}

fn of_document(analysis: &crate::analysis::machine::Analysis, record: &Record) -> bool {
    let event = record.get("index").and_then(Json::as_u64).and_then(|i| analysis.trace.get(i as usize));
    event.is_some_and(|e| user_code(analysis, e))
}

/// Whether a trace event belongs to the document's own files, and is no
/// bookkeeping on an internal register (`\^^Bcount188`, named by a control
/// character) the kernel's allocators keep.
fn user_code(analysis: &crate::analysis::machine::Analysis, event: &crate::analysis::machine::Event) -> bool {
    query::origin(analysis, event.span.file) == "document"
        && !analysis.interner.name(event.name).starts_with(|c: char| c.is_control())
}

/// `trace --interactive`: one event at a time, with the macro's definition,
/// the arguments it took and the tokens the call put back in the stream.
fn step_through(
    analysis: &crate::analysis::machine::Analysis,
    file: Option<&str>,
    internal: bool,
    links: crate::cli::render::Links,
    out: &mut impl Write,
) {
    use crate::analysis::facts::MeaningKind;
    use crate::analysis::machine::Step;
    use crate::engine::tex::detokenize;
    let show = |toks: &[crate::engine::tex::Token]| detokenize(toks, &analysis.interner);
    let total = analysis.trace.len();
    let ansi = matches!(
        anstream::stdout().current_choice(),
        anstream::ColorChoice::Always | anstream::ColorChoice::AlwaysAnsi
    );
    let bold = anstyle::Style::new().bold();
    let mut stdin = std::io::stdin().lock();
    let mut sources: crate::fixed::HashMap<String, Option<Vec<String>>> = Default::default();
    let mut run_on = false;
    // The events the default view hides since the last one shown.
    let mut hidden: Option<(u32, u32)> = None;
    let gray = anstyle::Style::new().dimmed();
    let flush = |hidden: &mut Option<(u32, u32)>, out: &mut dyn Write| {
        if let Some((from, to)) = hidden.take() {
            let (on, off) = if ansi { (format!("{gray}"), format!("{gray:#}")) } else { Default::default() };
            let _ = writeln!(
                out,
                "{on}[{}/{total}] -> [{}/{total}]  {} internal steps skipped (use --include-internal){off}",
                from + 1,
                to + 1,
                to - from + 1
            );
        }
    };
    // What the last command skips: the events inside a call, or up to a line
    // of the main file.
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
        if !internal && !user_code(analysis, event) {
            hidden = Some(hidden.map_or((event.index, event.index), |(from, _)| (from, event.index)));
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
        let name = analysis.interner.cs(event.name);
        flush(&mut hidden, out);
        let file = analysis.short_name(event.span.file);
        let linked = crate::cli::render::hyperlink(
            &name,
            &crate::cli::render::file_url(analysis.file_name(event.span.file)),
            links,
        );
        let shown = if ansi { format!("{bold}{linked}{bold:#}") } else { name.to_string() };
        let step = event.kind.as_str();
        let style = crate::cli::render::step_style(event.kind);
        let step = if ansi { format!("{style}{step}{style:#}") } else { step.to_string() };
        let _ = writeln!(
            out,
            "[{}/{total}] {step} {shown}  {file}:{}:{}  depth {}",
            event.index + 1,
            event.span.line,
            event.span.col,
            event.depth
        );
        if let Some((head, tail)) = window(
            &mut sources,
            analysis.file_name(event.span.file),
            event.span.line,
            event.span.col,
            name.chars().count(),
        ) {
            let gray = anstyle::Style::new().dimmed();
            let (on, off) = if ansi { (format!("{gray}"), format!("{gray:#}")) } else { Default::default() };
            let lead = format!("l.{} ", event.span.line);
            let pad = " ".repeat(lead.chars().count() + head.chars().count());
            let _ = writeln!(out, "  {on}{lead}{head}{off}");
            let _ = writeln!(out, "  {on}{pad}{tail}{off}");
        }
        if let Some(detail) = &event.detail {
            let _ = writeln!(out, "  took: {detail}");
        }
        let defined = |node| analysis.facts.defs.iter().find(|d| d.node == node);
        match event.kind {
            Step::Expand => {
                let call = analysis.facts.expansions.iter().find(|e| e.span == event.span && e.name == event.name);
                if let Some(call) = call {
                    let def = match call.meaning {
                        MeaningKind::Macro(n) => defined(n),
                        _ => None,
                    };
                    if let Some(def) = def {
                        let _ = writeln!(
                            out,
                            "  because: {} defined by {} at {}:{}",
                            name,
                            analysis.interner.cs(def.by),
                            analysis.short_name(def.span.file),
                            def.span.line
                        );
                        if let Some(m) = &def.mac {
                            let _ = writeln!(
                                out,
                                "  macro:   {name}{} -> {}",
                                m.parameter_text.render(&analysis.interner),
                                show(&m.replacement_text)
                            );
                            let args: Vec<Vec<_>> = call.arguments.iter().map(|a| a.to_vec()).collect();
                            if !args.is_empty() {
                                let joined: Vec<String> = args.iter().map(|a| format!("{{{}}}", show(a))).collect();
                                let _ = writeln!(out, "  args:    {}", joined.join(" "));
                            }
                            if let Some(body) = crate::analysis::machine::substitute(m, &args, usize::MAX) {
                                let _ = writeln!(out, "  inserts: {}", show(&body));
                            }
                        }
                    } else {
                        let _ = writeln!(out, "  because: {name} is {}", call.meaning.as_str());
                    }
                }
            }
            Step::Define | Step::Assign => {
                if let Some(def) = analysis.facts.defs.iter().find(|d| d.span == event.span && d.name == event.name) {
                    let body = def.mac.as_ref().map(|m| show(&m.replacement_text)).unwrap_or_default();
                    let _ = writeln!(
                        out,
                        "  now:     {name} := {body}  ({} scope)",
                        if def.global { "global" } else { "local" }
                    );
                }
            }
            Step::Branch => {
                let _ = writeln!(
                    out,
                    "  because: the test decided the {} arm",
                    event.detail.as_deref().unwrap_or("undecided")
                );
            }
            _ => {}
        }
        if run_on {
            continue;
        }
        let _ = write!(
            out,
            "  [e]nter call, step [o]ver call, goto next [l]ine, [s]kip to <LINE>, [c]ontinue,  [q]uit\n> "
        );
        let _ = out.flush();
        let mut line = String::new();
        let read = std::io::BufRead::read_line(&mut stdin, &mut line);
        if !std::io::IsTerminal::is_terminal(&std::io::stdin()) {
            let _ = writeln!(out);
        } else if ansi {
            // Wipe the legend and the typed key: only the latest one shows.
            let _ = write!(out, "\x1b[2A\r\x1b[J");
        }
        match read {
            Ok(0) | Err(_) => run_on = true,
            Ok(_) => match line.trim() {
                "q" => return,
                "c" => run_on = true,
                "o" => skip = Some(Skip::Over(event.depth)),
                "l" => skip = Some(Skip::NextLine(here)),
                other => {
                    if let Some(line) = other.strip_prefix('s').and_then(|n| n.trim().parse().ok()) {
                        skip = Some(Skip::ToLine(line));
                    }
                }
            },
        }
    }
    flush(&mut hidden, out);
    let _ = writeln!(out, "-- end of the trace: {total} events --");
    let text = analysis.typeset.split_whitespace().collect::<Vec<_>>().join(" ");
    if !text.is_empty() {
        let (on, off) = if ansi { (format!("{bold}"), format!("{bold:#}")) } else { Default::default() };
        let _ = writeln!(out, "{on}output:{off}\n{text}");
    }
}

/// What TeX shows of an error's place: the source line up to the end of the
/// token at `col` (1-based, `width` characters), and the rest of the line.
/// Long lines are cut around the token.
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
    // A column counts what the engine reads; the window counts characters.
    let at = raw[..crate::engine::source::byte_of_col(raw, col)].chars().count();
    let text: Vec<char> = raw.chars().collect();
    let end = at.saturating_add(width).min(text.len());
    let (from, to) = (end.saturating_sub(50), (end + 50).min(text.len()));
    let cut = |a: usize, b: usize| text[a..b].iter().collect::<String>();
    let head = format!("{}{}", if from > 0 { "…" } else { "" }, cut(from, end));
    let tail = format!("{}{}", cut(end, to), if to < text.len() { "…" } else { "" });
    Some((head, tail))
}

/// `satex query --request`: every query a JSON request names, run against
/// one analysis, printed as a JSON array of answers in the same order.  See
/// `doc/wiki/queries.md` for the request shape and examples.
pub fn run_request(
    request: &str,
    cfg: &Config,
    cli_file: Option<&Path>,
    out: &mut impl Write,
) -> Result<Output, String> {
    let text = read_request(request)?;
    let body: Json = serde_json::from_str(&text).map_err(|e| format!("{request}: {e}"))?;
    let answers = run_request_value(&body, cfg, cli_file)?;
    let _ = writeln!(out, "{}", serde_json::to_string_pretty(&answers).map_err(|e| e.to_string())?);
    Ok(Output::Done)
}

/// [`run_request`]'s body, taking the request already parsed rather than
/// read from a file: `satex lsp`'s `workspace/executeCommand` runs a
/// request an editor sent as an object, with no file of its own to read it
/// from.
pub fn run_request_value(body: &Json, cfg: &Config, cli_file: Option<&Path>) -> Result<Vec<Json>, String> {
    let mut cfg = cfg.clone();
    if let Some(overrides) = body.get("config").and_then(Json::as_object) {
        for (path, value) in overrides {
            cfg.set(path, &scalar(value))?;
        }
    }
    let file = body
        .get("file")
        .and_then(Json::as_str)
        .map(std::path::PathBuf::from)
        .or_else(|| cli_file.map(Path::to_path_buf))
        .ok_or("the request names no `file`, and none was given with -f")?;
    let mut source = crate::project::overlay::read_to_string(&file).map_err(|e| format!("{}: {e}", file.display()))?;
    let queries = body.get("queries").and_then(Json::as_array).cloned().unwrap_or_default();
    if queries.is_empty() {
        return Err("the request has no `queries` to run".into());
    }
    let mut restore = None;
    // `"inject": {"text", "at": "LINE[:COL]"}`: the text read there as if it
    // stood in the main file, as `--inject` does; the trace covers just it.
    if let Some(inject) = body.get("inject") {
        let text = inject.get("text").and_then(Json::as_str).ok_or("`inject` has no `text`")?;
        let at = inject.get("at").and_then(Json::as_str).ok_or("`inject` has no `at`")?;
        let (line, col) = at.split_once(':').unwrap_or((at, "0"));
        let bad = || format!("`{at}` is no position: use LINE or LINE:COL");
        let (line, col): (u32, u32) = (line.trim().parse().map_err(|_| bad())?, col.trim().parse().map_err(|_| bad())?);
        let (with, to) = super::inject_text(&source, line, col, text)?;
        restore = Some(std::mem::replace(&mut source, with.clone()));
        crate::project::overlay::set(&file, with);
        cfg.trace_lines = Some((line, to.0));
        (cfg.trace_col, cfg.trace_end_col) = (col.max(1), to.1);
    }
    // The `options` query reads a key family out of a `\setkeys`-family
    // call's argument, which is only kept when this is on (see
    // `Command::wants_arguments`); a `trace` step names its call's arguments.
    if queries.iter().any(|q| matches!(q.get("type").and_then(Json::as_str), Some("options" | "trace"))) {
        cfg.record_arguments = true;
    }
    let analysis = Machine::analyze(&source, Some(&file), &cfg);
    // The file reads as before for whatever runs next in this process.
    if let Some(original) = restore {
        crate::project::overlay::set(&file, original);
    }
    Ok(queries.iter().map(|entry| answer(&analysis, &source, entry)).collect())
}

/// [`run_request_value`] of a request that only sets what a trace of lines keeps (`trace*`),
/// run from the last checkpoint of `checkpoints` before those lines: the language server's
/// trace widget, without a run from the start. `None` where that does not apply.
pub fn answer_traced(
    body: &Json,
    cfg: &Config,
    checkpoints: &crate::analysis::machine::Checkpoints<'_>,
) -> Option<Vec<Json>> {
    let overrides = body.get("config").and_then(Json::as_object)?;
    let queries = body.get("queries").and_then(Json::as_array).filter(|q| !q.is_empty())?;
    if body.get("inject").is_some() || !overrides.keys().all(|k| k.starts_with("trace")) {
        return None;
    }
    let mut cfg = cfg.clone();
    for (path, value) in overrides {
        cfg.set(path, &scalar(value)).ok()?;
    }
    cfg.record_arguments = true;
    let file = Path::new(body.get("file").and_then(Json::as_str)?);
    let source = crate::project::overlay::read_to_string(file).ok()?;
    let whole = queries.iter().any(|q| q.get("type").and_then(Json::as_str) != Some("trace"));
    let analysis = checkpoints.trace_from(&source, &cfg, whole)?;
    Some(queries.iter().map(|entry| answer(&analysis, &source, entry)).collect())
}

/// [`run_request_value`] from an analysis already made of `source` with
/// arguments recorded, as the language server holds one. `None` only when
/// the request asks for another configuration, which is another analysis.
pub fn answer_request(body: &Json, analysis: &crate::analysis::machine::Analysis, source: &str) -> Option<Vec<Json>> {
    let queries = body.get("queries").and_then(Json::as_array)?;
    (body.get("config").is_none() && body.get("inject").is_none() && !queries.is_empty())
        .then(|| queries.iter().map(|entry| answer(analysis, source, entry)).collect())
}

/// The document `request` names as its `file`, if it does.
pub fn request_file(request: &str) -> Result<Option<std::path::PathBuf>, String> {
    let body: Json = serde_json::from_str(&read_request(request)?).map_err(|e| format!("{request}: {e}"))?;
    Ok(body.get("file").and_then(Json::as_str).map(std::path::PathBuf::from))
}

fn read_request(request: &str) -> Result<String, String> {
    if request == "-" {
        // read once, asked for twice: the settings are its document's
        static PIPED: std::sync::OnceLock<Result<String, String>> = std::sync::OnceLock::new();
        return PIPED.get_or_init(|| std::io::read_to_string(std::io::stdin()).map_err(|e| e.to_string())).clone();
    }
    std::fs::read_to_string(request).map_err(|e| format!("{request}: {e}"))
}

/// A JSON value read the way `--set path=value` reads its own value: a
/// string used as written (no quotes to strip), anything else its JSON
/// spelling, which is valid YAML too — `Config::set` parses either.
fn scalar(value: &Json) -> String {
    match value {
        Json::String(s) => s.clone(),
        other => other.to_string(),
    }
}

/// One request query answered: `{"type": …, "records": […]}`, or
/// `{"type": …, "error": …}` when it named something wrong — a bad query
/// keeps the rest of the batch running rather than failing all of it.
fn answer(analysis: &crate::analysis::machine::Analysis, source: &str, entry: &Json) -> Json {
    let kind = entry.get("type").and_then(Json::as_str).unwrap_or_default();
    let error = |message: String| json!({ "type": kind, "error": message });
    let strings = |key: &str| -> Vec<String> {
        match entry.get(key) {
            Some(Json::Array(items)) => items.iter().filter_map(|v| v.as_str().map(str::to_string)).collect(),
            Some(Json::String(s)) => vec![s.clone()],
            _ => Vec::new(),
        }
    };
    let filter = match parse_filter(entry.get("filter").and_then(Json::as_str)) {
        Ok(filter) => filter,
        Err(message) => return error(message),
    };
    let flag = |key: &str| entry.get(key).and_then(Json::as_bool).unwrap_or(false);
    let records = match kind {
        "explain" => {
            let at = match entry.get("at").and_then(Json::as_str).map(query::parse_explain_at).transpose() {
                Ok(at) => at,
                Err(message) => return error(message),
            };
            return match query::explain_at(analysis, &strings("names"), flag("all"), at.as_ref()) {
                Ok((records, hints)) => json!({ "type": kind, "records": records, "hints": hints }),
                Err(message) => error(message),
            };
        }
        "controls" => query::controls_of(analysis, &strings("names"), flag("all")),
        // Every name in force at the document's end, as `satex scope` lists them.
        "scope" if flag("lean") => query::scope_lean(analysis, flag("all")),
        "scope" => query::scope(analysis, None, flag("all")),
        "slice" => {
            let at = match entry.get("at").and_then(Json::as_str).map(super::parse_place) {
                Some(Ok(at)) => Some(at),
                Some(Err(message)) => return error(message),
                None => None,
            };
            let names = strings("names");
            if names.is_empty() && at.is_none() {
                return error("`slice` needs `names` or `at`".into());
            }
            let direction = if flag("forward") { query::Direction::Forward } else { query::Direction::Backward };
            query::slice(analysis, &names, at.as_ref(), direction)
        }
        "options" => match entry.get("name").and_then(Json::as_str) {
            Some(name) => query::options(analysis, name),
            None => return error("`options` needs `name`".into()),
        },
        "produces" => match entry.get("text").and_then(Json::as_str) {
            Some(text) => query::produces(analysis, source, text),
            None => return error("`produces` needs `text`".into()),
        },
        "pgfkeys" => query::pgfkeys(analysis, entry.get("prefix").and_then(Json::as_str)),
        "providers" => query::providers(analysis, &strings("names")),
        "docs" => query::docs(analysis),
        other => match Query::parse(other) {
            Some(query) => query::run(analysis, query, &query::Filter::Always),
            None => return error(format!("unknown query type `{other}`")),
        },
    };
    let records: Vec<Record> = records.into_iter().filter(|r| filter.accepts(r)).collect();
    json!({ "type": kind, "records": records })
}
