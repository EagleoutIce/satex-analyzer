use std::io::Write;
use std::path::Path;

use super::{Context, Format, Output, parse_filter, parse_place};
use crate::queries::query;

pub fn scope(context: &Context, at: Option<&str>, filter: Option<&str>, all: bool) -> Result<Output, String> {
    let filter = parse_filter(filter)?;
    let mut records = query::scope_asked(context.analysis, context.source, at, all)?;
    super::known_fields(&filter, &records, "record")?;
    records.retain(|record| filter.accepts(record));
    Ok(Output::Records(records))
}

pub fn explain(context: &Context, names: &[String], all: bool, at: Option<&str>) -> Result<Output, String> {
    // the manuals are mined here once: the usage line takes its argument names from them
    for name in names {
        crate::queries::said::said(context.analysis, crate::engine::tex::bare_name(name), None, true);
    }
    let (records, hints) = query::explain_asked(context.analysis, context.source, names, all, at)?;
    Ok(match hints.is_empty() {
        true => Output::Detail(records),
        false => Output::DetailPartial(records, hints.join(". ")),
    })
}

/// Query knobs for [`slice`], bundled to keep the function's argument count down.
pub struct SliceQuery<'a> {
    pub at: Option<&'a str>,
    pub where_: Option<&'a str>,
    pub forward: bool,
    pub list: bool,
}

pub fn slice(
    context: &Context,
    names: &[String],
    query: SliceQuery,
    out_dir: Option<&Path>,
    out: &mut impl Write,
) -> Result<Output, String> {
    let position = query.at.map(parse_place).transpose()?;
    if let Some(place) = &position {
        place.placed(context.analysis, context.source)?;
    }
    let filter = query.where_.map(query::Filter::parse).transpose()?;
    if names.is_empty() && position.is_none() && filter.is_none() {
        return Err("give a name to slice on, --at [FILE:]LINE:COL, or --where EXPR".into());
    }
    let direction = if query.forward { query::Direction::Forward } else { query::Direction::Backward };
    let records = match &filter {
        Some(filter) => query::slice_matching(context.analysis, filter, direction),
        None => query::slice(context.analysis, names, position.as_ref(), direction),
    };
    if records.is_empty() {
        let what = match (names.is_empty(), &position, &filter) {
            (false, ..) => format!("`{}`", names.join("`, `")),
            (true, Some(position), _) => format!("position {position}"),
            (true, None, Some(_)) => format!("`--where {}`", query.where_.unwrap_or_default()),
            (true, None, None) => "the criterion".into(),
        };
        let why = format!("{what} names nothing the run reached, so the slice is empty");
        // `--out` asked for a project: none written is a failure, not a hint.
        return match out_dir {
            Some(dir) => Err(format!("{why}: nothing written to {}", dir.display())),
            None => Ok(Output::Partial(records, why)),
        };
    }
    if let Some(dir) = out_dir {
        return write_project(context, &records, dir, out);
    }
    if !query.list && context.format == Format::Text {
        let _ = write!(out, "{}", query::reconstruct(context.analysis, &records, context.source));
        return Ok(Output::Done);
    }
    Ok(Output::Records(records))
}

/// `slice --out DIR`: the reconstruction as the sliced main file, plus every
/// local package, class, graphics or bibliography file it names, with paths
/// preserved relative to the main file's own directory.
fn write_project(
    context: &Context,
    records: &[query::Record],
    dir: &Path,
    out: &mut impl Write,
) -> Result<Output, String> {
    let text = query::reconstruct(context.analysis, records, context.source);
    std::fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    let main_path = context.analysis.main_path();
    let main_name = main_path.file_name().map(std::path::PathBuf::from).unwrap_or_else(|| "main.tex".into());
    // The slice is a copy beside the project: written over the document it was cut from, the document would be gone.
    if crate::project::paths::same_file(&dir.join(&main_name), main_path) {
        return Err(format!("{} holds the document itself: name another folder", dir.display()));
    }
    // A folder the document lies in holds more of the project: nothing there is written over.
    let ours = crate::project::paths::holds(dir, main_path);
    let put = |relative: &Path, bytes: &[u8]| -> Result<(), String> {
        let dest = dir.join(relative);
        // a pipe is never read: the read may never end
        let there = dest.is_file().then(|| std::fs::read(&dest)).unwrap_or(Err(std::io::ErrorKind::NotFound.into()));
        match there {
            Ok(there) if there == bytes => Ok(()),
            Ok(_) if ours => Err(format!("{} is a file of the project: name another folder", dest.display())),
            _ => crate::util::write_within(dir, relative, bytes)
                .map_err(|e| format!("cannot write {}: {e}", dest.display())),
        }
    };
    put(&main_name, text.as_bytes())?;
    // A standalone slice carries its files inside.
    let files = match context.analysis.settings.slice.standalone {
        true => Vec::new(),
        false => query::project_files(context.analysis, &text),
    };
    for (source, relative) in &files {
        let bytes = std::fs::read(source).map_err(|e| format!("cannot copy {}: {e}", source.display()))?;
        put(relative, &bytes)?;
    }
    let _ = writeln!(
        out,
        "wrote {} and {} to {}",
        main_name.display(),
        crate::util::plural(files.len(), "project file"),
        dir.display()
    );
    Ok(Output::Done)
}

pub fn controls(context: &Context, names: &[String], all: bool) -> Result<Output, String> {
    if names.iter().any(|n| crate::engine::tex::bare_name(n).is_empty()) {
        return Err("an empty name names no switch or option".into());
    }
    let records = query::controls_of(context.analysis, names, all);
    let more = match (names.is_empty(), all) {
        (_, true) => 0,
        (true, false) => {
            let why = "`--all` adds the switches and options the kernel and the packages bring".into();
            return Ok(Output::Partial(records, why));
        }
        (false, false) => query::controls_of(context.analysis, names, true).len() - records.len(),
    };
    if more > 0 {
        return Ok(Output::Partial(records, format!("`--all` adds {more} in the kernel and the packages")));
    }
    if records.is_empty() && !names.is_empty() {
        let why = format!("`{}` is no switch or option the run reached, and governs nothing", names.join("`, `"));
        return Ok(Output::Partial(records, why));
    }
    Ok(Output::Records(records))
}
