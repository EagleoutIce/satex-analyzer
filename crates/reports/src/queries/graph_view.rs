//! The dependency graph cut down to what can be read: the user's own files, or one slice of it,
//! with the rest summed into one node per package.

use crate::analysis::graph::View;
use crate::analysis::machine::Analysis;
use crate::engine::builtins::LoadKind;
use crate::engine::tex::{FileId, bare_name};
use crate::queries::query::At;

/// What is asked of the graph.
#[derive(Default)]
pub struct Asked<'a> {
    /// Names of nodes or files the slice is of.
    pub names: &'a [String],
    /// `[FILE:]LINE[:COL]`: the slice is of the nodes on those lines.
    pub at: Option<&'a str>,
    /// Sum nothing into packages.
    pub all: bool,
}

/// The view of `asked`, `None` for the whole graph: without a slice that is `all`, or a reader that
/// `whole` says is a tool. `source` is the main file's text.
pub fn view(analysis: &Analysis, source: &str, asked: &Asked, whole: bool) -> Result<Option<View>, String> {
    let slice = !asked.names.is_empty() || asked.at.is_some();
    if !slice && (asked.all || whole) {
        return Ok(None);
    }
    let vertices = &analysis.graph.vertices;
    let count = analysis.files.len().max(1);
    let own: Vec<bool> = (0..count).map(|f| analysis.project_file(f as FileId)).collect();
    let is_own = |i: usize| own.get(usize::from(vertices[i].span.file)).copied().unwrap_or(false);
    let focus = match slice {
        true => focus(analysis, source, asked)?,
        false => (0..vertices.len()).map(is_own).collect(),
    };
    // a slice holds its nodes and what they touch, either way
    let mut beside = vec![!slice; vertices.len()];
    if slice {
        let all = analysis
            .graph
            .view_edges(None)
            .into_keys()
            .chain((0..vertices.len()).flat_map(|i| vertices[i].cds.iter().map(move |cd| (i, cd.on.index()))));
        for (from, to) in all {
            if focus[from] {
                beside[to] = true;
            }
            if focus[to] {
                beside[from] = true;
            }
        }
    }
    let owners = owners(analysis, &own);
    let mut groups: Vec<(String, usize)> = Vec::new();
    let mut numbered: crate::fixed::HashMap<&str, usize> = Default::default();
    let node = (0..vertices.len())
        .map(|i| {
            if focus[i] || beside[i] && (asked.all || is_own(i)) {
                return Some(i);
            }
            if !beside[i] {
                return None;
            }
            let owner = owners.get(usize::from(vertices[i].span.file)).map_or(FORMAT, String::as_str);
            let group = *numbered.entry(owner).or_insert_with(|| {
                groups.push((owner.to_string(), 0));
                groups.len() - 1
            });
            groups[group].1 += 1;
            Some(vertices.len() + group)
        })
        .collect();
    Ok(Some(View { node, groups }))
}

/// The nodes a slice is of.
fn focus(analysis: &Analysis, source: &str, asked: &Asked) -> Result<Vec<bool>, String> {
    let vertices = &analysis.graph.vertices;
    let mut focus = vec![false; vertices.len()];
    for name in asked.names {
        let file = (0..analysis.files.len() as FileId)
            .find(|&f| crate::project::config::names_file(analysis.file_name(f), name));
        // a file the run read may hold no node: an empty slice, which says what it left out
        let mut found = file.is_some();
        for (i, v) in vertices.iter().enumerate() {
            let hit = match file {
                Some(file) => v.span.file == file,
                None => bare_name(&v.render(&analysis.interner)) == bare_name(name),
            };
            focus[i] |= hit;
            found |= hit;
        }
        if !found {
            return Err(format!("the dependency graph has no node or file called `{name}`"));
        }
    }
    if let Some(at) = asked.at {
        let at = At::parse(at, 1)?;
        let file = at.placed(analysis, source)?;
        let last = at.end.map_or(at.line, |end| end.0);
        let mut found = false;
        for (i, v) in vertices.iter().enumerate() {
            let hit = v.span.file == file && (at.line..=last).contains(&v.span.line);
            focus[i] |= hit;
            found |= hit;
        }
        if !found {
            return Err(format!("the dependency graph has no node at {at}"));
        }
    }
    Ok(focus)
}

/// What the format itself holds, loaded by no package.
const FORMAT: &str = "format";

/// Per file, what its nodes are summed under: the package or class that is the file, or that read it.
fn owners(analysis: &Analysis, own: &[bool]) -> Vec<String> {
    let mut loaded = vec![None; own.len()];
    for load in &analysis.facts.loads {
        if let Some(at) = load.file.and_then(|f| loaded.get_mut(usize::from(f))) {
            at.get_or_insert(load);
        }
    }
    (0..own.len())
        .map(|file| {
            let mut at = file;
            // no longer than there are files: two that read each other end there
            for _ in 0..own.len() {
                if own[at] {
                    // the user's `\input` of a file from outside the project
                    let name = analysis.short_name(file as FileId);
                    return if at == file { name.to_string() } else { format!("file {name}") };
                }
                let Some(load) = loaded[at] else { break };
                if matches!(load.kind, LoadKind::Package | LoadKind::Class) {
                    return format!("{} {}", load.kind.as_str(), load.name);
                }
                at = usize::from(load.span.file).min(own.len() - 1);
            }
            FORMAT.to_string()
        })
        .collect()
}

/// The line that says what `view` of the graph does not show, `None` where it shows all of it.
pub fn left_out(analysis: &Analysis, view: &View) -> Option<String> {
    let vertices = view.node.len();
    let summed: usize = view.groups.iter().map(|g| g.1).sum();
    let outside = view.node.iter().filter(|n| n.is_none()).count();
    if summed + outside == 0 {
        return None;
    }
    let shown = |i: usize| view.node[i] == Some(i);
    let edges = analysis.graph.view_edges(None).into_keys().filter(|&(a, b)| !shown(a) && !shown(b)).count();
    let mut said = format!("{summed} of {vertices} nodes are summed into {} package nodes", view.groups.len());
    if outside > 0 {
        said += &format!(", {outside} outside the slice are left out");
    }
    Some(format!("{said}, {edges} edges among them are not drawn: `--all` shows them"))
}
