//! The font the run set text in at a place, for echoing letters typed into a command argument before a build sets them.

use super::Facts;
use crate::analysis::machine::{Analysis, macro_text};
use serde_json::{Value as Json, json};

pub fn answer(facts: &mut Facts, path: &str, params: &Json) -> Json {
    let a = facts.analysis;
    let at = |k: &str| params["position"][k].as_u64().and_then(|v| u32::try_from(v).ok());
    let (Some(line), Some(col)) = (at("line"), at("character")) else { return Json::Null };
    let want = params["char"].as_str().and_then(|c| c.chars().next());
    let named = params["path"].as_str().map(crate::util::url::path_of);
    let path = named.as_deref().and_then(std::path::Path::to_str).unwrap_or(path);
    let same =
        |f| a.file_name(f) == path || std::path::Path::new(path).ends_with(a.file_name(f).trim_start_matches("./"));
    let text = &a.facts.text;
    let hit = (text.chars.chars().zip(&text.at)).rfind(|(c, s)| {
        (s.span.line, s.span.col) == (line + 1, col)
            && s.font_state != 0
            && want.is_none_or(|w| w == *c)
            && same(s.span.file)
    });
    let Some((_, spot)) = hit else { return Json::Null };
    let Some(state) = a.font_states.get(usize::from(spot.font_state)) else { return Json::Null };
    let styles = font_styles(a);
    let style = styles.get(usize::from(spot.font_state)).map_or("", String::as_str);
    json!({ "style": style, "family": &*state.family, "series": &*state.series, "shape": &*state.shape })
}

/// fntguide § 2.5
pub fn font_styles(analysis: &Analysis) -> Vec<String> {
    let axis = |names: &[&'static str]| -> Vec<(&'static str, String)> {
        let text = |n| Some(macro_text(analysis, n)?.split('\\').next()?.trim().to_string());
        names.iter().filter_map(|n| Some((&n[..2], text(n)?))).collect()
    };
    let (family, series, shape) = (
        axis(&["sfdefault", "ttdefault"]),
        axis(&["bfdefault", "bfseries@rm", "bfseries@sf", "bfseries@tt"]),
        axis(&["itdefault", "sldefault", "scdefault"]),
    );
    let pick = |axis: &[(&'static str, String)], value: &str| axis.iter().find(|(_, d)| d == value).map(|(k, _)| *k);
    let weight = |value: &str| series.iter().find(|(_, d)| d.chars().next() == value.chars().next()).map(|(k, _)| *k);
    analysis
        .font_states
        .iter()
        .map(|s| {
            [pick(&family, &s.family), pick(&series, &s.series).or_else(|| weight(&s.series)), pick(&shape, &s.shape)]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(" ")
        })
        .collect()
}
