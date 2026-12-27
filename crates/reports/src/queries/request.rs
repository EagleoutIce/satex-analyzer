//! A JSON request of queries answered from an analysis: `satex query --request` and the server's `satex.query`.

use std::path::Path;

use serde_json::{Value as Json, json};

use crate::analysis::machine::{Analysis, Machine};
use crate::project::config::Config;
use crate::queries::graph_view::{self, Asked};
use crate::queries::query::{self, Query, Record, line_in};

/// The rows of the editor's plugins, where the program has an editor ([`Query::TypePlugins`]).
pub static TYPE_PLUGINS: std::sync::OnceLock<fn(&Analysis) -> Vec<Record>> = std::sync::OnceLock::new();

/// Every row of `query`, those of the editor's plugins too.
pub fn run(analysis: &Analysis, query: Query) -> Vec<Record> {
    match query {
        Query::TypePlugins => TYPE_PLUGINS.get().map(|list| list(analysis)).unwrap_or_default(),
        _ => query::run(analysis, query, &query::Filter::Always),
    }
}

/// Whether the query `name` reads what calls were given, kept only when `record_arguments` is on: `options`
/// a key family out of a `\setkeys`-family call, `controls` the options `\ExecuteOptions` ran (the defaults),
/// `keys` the value a key's code first ran with (its `initial`). A `trace` step names its call's arguments too.
pub fn reads_arguments(name: &str) -> bool {
    matches!(Query::parse(name), Some(Query::Options | Query::Controls | Query::Keys | Query::FeatureModel))
}

/// What a query takes besides `filter`: the fields of a request entry, on the command line `--for`
/// is `name` and ARG is `names`.
pub fn takes(kind: &str) -> &'static [&'static str] {
    match Query::parse(kind) {
        Some(Query::Produces) => &["text"],
        Some(Query::Keys) => &["prefix"],
        Some(Query::Options) => &["name"],
        Some(Query::Explain) => &["names", "all", "at"],
        Some(Query::Controls) => &["names", "all"],
        Some(Query::DependencyGraph) => &["names", "all", "at"],
        Some(Query::Scope) => &["all", "lean", "at"],
        Some(Query::FeatureModel | Query::Clones | Query::Tlver) => &["names"],
        Some(_) => &[],
        // request types that are no query
        None => match kind {
            "slice" => &["names", "at", "forward"],
            "providers" => &["names"],
            _ => &[],
        },
    }
}

/// The request's own shape, before anything is read: an object whose `queries` are objects.
fn check_request(body: &Json) -> Result<&[Json], String> {
    let object = body.as_object().ok_or("the request is no JSON object with a `queries` array")?;
    if let Some(key) = object.keys().find(|k| !["file", "config", "inject", "queries"].contains(&k.as_str())) {
        return Err(format!("the request has no field `{key}`: it takes file, config, inject and queries"));
    }
    if object.get("file").is_some_and(|f| !f.is_string()) {
        return Err("`file` is a string".into());
    }
    if object.get("config").is_some_and(|c| !c.is_object()) {
        return Err("`config` is an object".into());
    }
    let queries = match object.get("queries") {
        Some(Json::Array(queries)) if !queries.is_empty() => queries,
        None | Some(Json::Array(_)) => return Err("the request has no `queries` to run".into()),
        Some(_) => return Err("`queries` is an array of query objects".into()),
    };
    match queries.iter().all(Json::is_object) {
        true => Ok(queries),
        false => Err("`queries` is an array of query objects".into()),
    }
}

/// A request entry's fields: only those its type takes, each of its JSON type.
fn check_entry(kind: &str, entry: &Json) -> Result<(), String> {
    let takes = takes(kind);
    for (key, value) in entry.as_object().into_iter().flatten() {
        let key = key.as_str();
        if !["type", "filter"].contains(&key) && !takes.contains(&key) {
            return Err(format!("`{kind}` takes no `{key}`"));
        }
        let (fits, want) = match key {
            "all" | "lean" | "forward" => (value.is_boolean(), "true or false"),
            "names" => {
                let listed = value.as_array().is_some_and(|a| a.iter().all(Json::is_string));
                (listed || value.is_string(), "a list of strings")
            }
            _ => (value.is_string(), "a string"),
        };
        if !fits {
            return Err(format!("`{key}` is {want}"));
        }
    }
    Ok(())
}

/// [`run_request`]'s body, taking the request already parsed: `satex lsp`'s `workspace/executeCommand`
/// runs a request an editor sent as an object, with no file to read it from.
pub fn run_request_value(body: &Json, cfg: &Config, cli_file: Option<&Path>) -> Result<Vec<Json>, String> {
    let queries = check_request(body)?;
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
    let mut injected = None;
    // `"inject": {"text", "at": "LINE[:COL]"}`: the text read there as if it
    // stood in the main file, as `--inject` does; the trace covers just it.
    if let Some(inject) = body.get("inject") {
        let text = inject.get("text").and_then(Json::as_str).ok_or("`inject` has no `text`")?;
        let at = inject.get("at").and_then(Json::as_str).ok_or("`inject` has no `at`")?;
        let (line, col) = query::parse_position(at, 0)?;
        let (with, to) = inject_text(&source, line, col, text)?;
        // The file reads as before for whatever runs next in this process.
        injected =
            Some(crate::project::overlay::placed(crate::project::overlay::set, [(file.as_path(), with.clone())]));
        source = with;
        cfg.trace_lines = Some((line, to.0));
        (cfg.trace_col, cfg.trace_end_col) = (col.max(1), to.1);
    }
    if queries.iter().any(|q| q.get("type").and_then(Json::as_str).is_some_and(|t| t == "trace" || reads_arguments(t)))
    {
        cfg.record_arguments = true;
    }
    let analysis = Machine::analyze(&source, Some(&file), &cfg);
    drop(injected);
    Ok(queries.iter().map(|entry| answer(&analysis, &source, entry)).collect())
}

/// [`run_request_value`] of a request that only sets what a trace of lines keeps (`trace*`), run
/// from the last checkpoint of `checkpoints` before those lines: the language server's trace widget.
/// `None` where that does not apply.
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

/// [`run_request_value`] from an analysis already made of `source` with arguments recorded, as the
/// language server holds one. `None` only when the request asks for another configuration.
pub fn answer_request(body: &Json, analysis: &Analysis, source: &str) -> Option<Vec<Json>> {
    let queries = body.get("queries").and_then(Json::as_array)?;
    (body.get("config").is_none() && body.get("inject").is_none() && !queries.is_empty())
        .then(|| queries.iter().map(|entry| answer(analysis, source, entry)).collect())
}

/// A JSON value read the way `--set path=value` reads it: a string as written (no quotes to strip),
/// anything else its JSON spelling, which is valid YAML too. `Config::set` parses either.
fn scalar(value: &Json) -> String {
    match value {
        Json::String(s) => s.clone(),
        other => other.to_string(),
    }
}

/// One request query answered: `{"type": …, "records": […]}`, or `{"type": …, "error": …}` for a
/// bad query, which keeps the rest of the batch running.
fn answer(analysis: &Analysis, source: &str, entry: &Json) -> Json {
    let kind = entry.get("type").and_then(Json::as_str).unwrap_or_default();
    match answered(analysis, source, kind, entry) {
        Ok((records, None)) => json!({ "type": kind, "records": records }),
        Ok((records, Some(hints))) => json!({ "type": kind, "records": records, "hints": hints }),
        Err(message) => json!({ "type": kind, "error": message }),
    }
}

/// The records of one entry, and the `hints` of an `explain`.
fn answered(
    analysis: &Analysis,
    source: &str,
    kind: &str,
    entry: &Json,
) -> Result<(Vec<Record>, Option<Vec<String>>), String> {
    if Query::parse(kind).is_none() && !["slice", "providers", "docs"].contains(&kind) {
        return Err(format!("unknown query type `{kind}`"));
    }
    check_entry(kind, entry)?;
    let string = |key: &str| entry.get(key).and_then(Json::as_str);
    let strings = |key: &str| -> Vec<String> {
        match entry.get(key) {
            Some(Json::Array(items)) => items.iter().filter_map(|v| v.as_str().map(str::to_string)).collect(),
            Some(Json::String(s)) => vec![s.clone()],
            _ => Vec::new(),
        }
    };
    let filter = parse_filter(string("filter"))?;
    let flag = |key: &str| entry.get(key).and_then(Json::as_bool).unwrap_or(false);
    let needed = |key: &str| string(key).filter(|v| !v.is_empty()).ok_or_else(|| format!("`{kind}` needs `{key}`"));
    let mut hints = None;
    let mut records = match kind {
        "explain" => {
            let (records, said) = query::explain_asked(analysis, source, &strings("names"), flag("all"), string("at"))?;
            hints = Some(said);
            records
        }
        "controls" => query::controls_of(analysis, &strings("names"), flag("all")),
        "feature-model" => crate::queries::features::feature_model(analysis, &strings("names"))?,
        // Every name in force at the document's end, as `satex query scope` lists them.
        "scope" if flag("lean") && string("at").is_none() => {
            query::probe_offered(analysis, false);
            crate::analysis::answers::save(analysis, true);
            query::scope_lean(analysis, flag("all"))
        }
        "scope" => query::scope_asked(analysis, source, string("at"), flag("all"), &query::Filter::Always)?,
        "slice" => {
            let at = string("at").map(parse_place).transpose()?;
            if let Some(at) = &at {
                at.placed(analysis, source)?;
            }
            let names = strings("names");
            if names.is_empty() && at.is_none() {
                return Err("`slice` needs `names` or `at`".into());
            }
            let direction = if flag("forward") { query::Direction::Forward } else { query::Direction::Backward };
            query::slice(analysis, &names, at.as_ref(), direction)
        }
        "options" => query::options(analysis, needed("name")?),
        "dependency-graph" => {
            let names = strings("names");
            let asked = Asked { names: &names, at: string("at"), all: flag("all") };
            let view = graph_view::view(analysis, source, &asked, true)?;
            query::dependency_graph(analysis, view.as_ref())
        }
        "produces" => query::produces(analysis, source, needed("text")?),
        "providers" => query::providers(analysis, &strings("names")),
        "docs" => query::docs(analysis),
        other => match Query::parse(other) {
            Some(Query::Keys) => query::all_keys(analysis, string("prefix")),
            Some(query) => run(analysis, query),
            None => return Err(format!("unknown query type `{other}`")),
        },
    };
    known_fields(&filter, &records, "record")?;
    records.retain(|r| filter.accepts(r));
    Ok((records, hints))
}

pub fn parse_filter(text: Option<&str>) -> Result<crate::queries::query::Filter, String> {
    text.map_or(Ok(crate::queries::query::Filter::Always), crate::queries::query::Filter::parse)
}

/// A field no record has selects nothing: `rule=…` for `code=…` would read as "none found".
pub fn known_fields(filter: &crate::queries::query::Filter, found: &[Record], what: &str) -> Result<(), String> {
    let Some(field) =
        filter.fields().into_iter().find(|f| !found.is_empty() && !found.iter().any(|r| r.contains_key(*f)))
    else {
        return Ok(());
    };
    let mut fields: Vec<&str> = found.iter().flat_map(|r| r.keys()).map(String::as_str).collect();
    fields.sort_unstable();
    fields.dedup();
    Err(format!("no {what} has the field `{field}`. They have: {}", fields.join(", ")))
}

/// A place as every `--at` reads it ([`crate::queries::query::At::parse`]), a bare line from its first column.
pub fn parse_place(text: &str) -> Result<crate::queries::query::At, String> {
    crate::queries::query::At::parse(text, 1)
}

/// `text` with `inject` put before the character at `line` and `col`
/// (both from 1; `col` 0 is the start of the line), and the position just
/// after it: what `--inject` reads.
pub fn inject_text(text: &str, line: u32, col: u32, inject: &str) -> Result<(String, (u32, u32)), String> {
    line_in(text, line, None)?;
    let start =
        (line as usize).checked_sub(2).and_then(|n| text.match_indices('\n').nth(n)).map_or(0, |(at, _)| at + 1);
    let row = text[start..].split('\n').next().unwrap_or_default();
    let at = start + row.char_indices().nth(col.saturating_sub(1) as usize).map_or(row.len(), |(i, _)| i);
    let mut out = String::with_capacity(text.len() + inject.len());
    out.push_str(&text[..at]);
    out.push_str(inject);
    out.push_str(&text[at..]);
    let lines = inject.matches('\n').count() as u32;
    let last = inject.rsplit('\n').next().unwrap_or_default().chars().count() as u32;
    let end_col = if lines == 0 { col.max(1) + last } else { last + 1 };
    Ok((out, (line + lines, end_col)))
}
