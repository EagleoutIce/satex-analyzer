//! Completion pictures. A key's line width or dash pattern is drawn as SVG from the argument its code
//! hands pgf's setter. Arrow tips and fill patterns are drawn by TeX and cached in `previews.json`.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;

use crate::analysis::machine::Analysis;
use crate::engine::builtins::LoadKind;
use crate::engine::tex::{Meaning, Sym};
use crate::util::ends::Ends as _;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Stroke {
    Width,
    Dash,
    Arrows,
    Pattern,
    Color,
    Node,
    NodeOf,
    Shape,
}

impl Stroke {
    const SETTERS: [(&'static str, Stroke); 12] = [
        ("pgfsetlinewidth", Stroke::Width),
        ("pgfsetdash", Stroke::Dash),
        ("pgfsetarrows", Stroke::Arrows),
        ("pgfsetfillpattern", Stroke::Pattern),
        ("pgfsetcolor", Stroke::Color),
        ("pgfsetstrokecolor", Stroke::Color),
        ("pgfsetfillcolor", Stroke::Color),
        ("pgfutil@colorlet", Stroke::Color),
        ("pgfutil@doifcolorelse", Stroke::Color),
        ("tikz@textcolor", Stroke::Color),
        ("tikz@of", Stroke::Node),
        ("tikz@lib@place@handle@", Stroke::NodeOf),
    ];
}

const DEPTH: usize = 3;
const PX: f64 = 2.0;
const MAX_PX: f64 = 96.0;
const INK: &str = "#888888";
pub const SAMPLE_W: f64 = 1.0;
pub const SAMPLE_H: f64 = 0.5;
const ARROW_W: f64 = 0.9;
const TIP_ROOM: f64 = 0.3;
const UNKNOWN_WIDTH: f64 = 0.4;

pub struct Preview {
    pub text: String,
    pub svg: String,
}

impl Preview {
    pub fn markdown(&self) -> String {
        let uri = percent_encoding::utf8_percent_encode(&self.svg, percent_encoding::NON_ALPHANUMERIC);
        format!("{}\n\n![preview](data:image/svg+xml;utf8,{uri})", crate::util::markdown::prose(&self.text))
    }
}

fn body(analysis: &Analysis, sym: Sym) -> Option<std::rc::Rc<crate::engine::tex::MacroDef>> {
    analysis.env.meaning(sym).as_macro().cloned()
}

fn reaches<T: Copy>(
    analysis: &Analysis,
    toks: &[crate::engine::tex::Token],
    depth: usize,
    seen: &mut BTreeSet<Sym>,
    table: &[(&str, T)],
) -> Vec<T> {
    let mut out = Vec::new();
    for sym in toks.iter().filter_map(|t| t.cs()) {
        if !seen.insert(sym) {
            continue;
        }
        let name = analysis.interner.name(sym);
        match table.iter().find(|(n, _)| *n == name) {
            Some((_, found)) => out.push(*found),
            None if depth > 0 => {
                if let Some(m) = body(analysis, sym) {
                    out.extend(reaches(analysis, &m.replacement_text, depth - 1, seen, table));
                }
            }
            None => {}
        }
    }
    out
}

fn code(analysis: &Analysis, path: &str) -> Option<std::rc::Rc<crate::engine::tex::MacroDef>> {
    body(analysis, analysis.interner.lookup(&format!("pgfk@{path}/.@cmd"))?)
}

pub fn sets(analysis: &Analysis, path: &str) -> Vec<Stroke> {
    let reached = |m: std::rc::Rc<crate::engine::tex::MacroDef>| {
        reaches(analysis, &m.replacement_text, DEPTH, &mut BTreeSet::new(), &Stroke::SETTERS)
    };
    code(analysis, path).map_or(Vec::new(), reached)
}

pub fn strokes(analysis: &Analysis, path: &str, value: Option<&str>, depth: usize) -> Vec<(Stroke, String)> {
    let Some(m) = code(analysis, path) else { return Vec::new() };
    let text = crate::engine::tex::detokenize(&m.replacement_text, &analysis.interner);
    let default = analysis
        .interner
        .lookup(&format!("pgfk@{path}/.@def"))
        .and_then(|s| body(analysis, s))
        .map(|d| crate::engine::tex::detokenize(&d.replacement_text, &analysis.interner));
    let first = m.replacement_text.first().and_then(|t| t.cs()).map(|s| analysis.interner.name(s));
    let style = first == Some("pgfkeysalso");
    let Some(value) = value.map(str::to_string).or(default).or_else(|| style.then(String::new)) else {
        return Vec::new();
    };
    if style {
        if depth == 0 {
            return Vec::new();
        }
        let text = text.replace("#1", &value);
        let list = text.split_once('{').map_or("", |(_, rest)| rest.rsplit_once('}').map_or(rest, |(l, _)| l));
        let dir = path.rsplit_once('/').map_or("", |(d, _)| d);
        return items(list)
            .into_iter()
            .flat_map(|item| {
                let (key, v) = item.split_once('=').map_or((item, None), |(k, v)| (k, Some(v.trim())));
                let key = key.trim();
                let sub = if key.starts_with('/') { key.to_string() } else { format!("{dir}/{key}") };
                strokes(analysis, &sub, v, depth - 1)
            })
            .collect();
    }
    let reached = reaches(analysis, &m.replacement_text, DEPTH, &mut BTreeSet::new(), &Stroke::SETTERS);
    reached.into_iter().map(|s| (s, value.clone())).collect()
}

fn items(list: &str) -> Vec<&str> {
    let (mut out, mut depth, mut from) = (Vec::new(), 0u32, 0);
    for (i, c) in list.char_indices() {
        match c {
            '{' => depth += 1,
            '}' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                out.push(&list[from..i]);
                from = i + 1;
            }
            _ => {}
        }
    }
    out.push(&list[from..]);
    out.into_iter().filter(|s| !s.trim().is_empty()).collect()
}

fn line_width(analysis: &Analysis) -> Option<f64> {
    let sym = analysis.interner.lookup("pgflinewidth")?;
    let Meaning::Register(kind, n) = analysis.env.meaning(sym) else { return None };
    let reg = analysis.interner.lookup(&format!("\u{2}{}{n}", kind.as_str()))?;
    let (_, num) = analysis.env.num(reg)?;
    (num.lo == num.hi).then(|| num.lo as f64 / crate::engine::value::UNIT as f64)
}

fn points(analysis: &Analysis, s: &str) -> Option<f64> {
    let s = s.trim().trim_start_matches("\\the").trim();
    match s {
        "\\pgflinewidth" => line_width(analysis),
        _ => crate::engine::value::parse_dimen(s).map(|sp| sp as f64 / crate::engine::value::UNIT as f64),
    }
}

fn pt(x: f64) -> String {
    format!("{}pt", (x * 100.0).round() / 100.0)
}

fn line(w: f64, dash: &[f64]) -> String {
    let dash = match dash.is_empty() {
        true => String::new(),
        false => {
            let px: Vec<String> = dash.iter().map(|d| format!("{:.2}", d * PX)).collect();
            format!(r#" stroke-dasharray="{}""#, px.join(" "))
        }
    };
    const W: u32 = 64;
    const H: u32 = 12;
    const PAD: u32 = 2;
    let (mid, end) = (H / 2, W - PAD);
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{W}" height="{H}" viewBox="0 0 {W} {H}"><line x1="{PAD}" y1="{mid}" x2="{end}" y2="{mid}" stroke="{INK}" stroke-width="{:.2}"{dash}/></svg>"#,
        (w * PX).max(0.1)
    )
}

pub struct KeyPictures<'a> {
    analysis: &'a Analysis,
    shown: std::cell::OnceCell<BTreeMap<String, Shown>>,
}

impl<'a> KeyPictures<'a> {
    pub fn new(analysis: &'a Analysis) -> Self {
        KeyPictures { analysis, shown: std::cell::OnceCell::new() }
    }

    pub fn analysis(&self) -> &'a Analysis {
        self.analysis
    }

    pub fn paths(&self) -> impl Iterator<Item = &str> {
        self.shown().keys().map(String::as_str)
    }

    fn shown(&self) -> &BTreeMap<String, Shown> {
        self.shown.get_or_init(|| shown_keys(self.analysis))
    }

    pub fn of_key(&self, path: &str, value: Option<&str>) -> Option<Preview> {
        if let Some(shown) = self.shown().get(path) {
            let svg = sprite_of(self.analysis, &sheet_key(KEY, &key_sprite(path, shown)))?;
            return Some(Preview { text: format!("\\{}[{}]", shown.command, shown.key), svg });
        }
        computed(self.analysis, path, value)
    }
}

fn computed(analysis: &Analysis, path: &str, value: Option<&str>) -> Option<Preview> {
    let found = strokes(analysis, path, value, DEPTH);
    let width = found.iter().find(|(s, _)| *s == Stroke::Width).and_then(|(_, v)| Some((v, points(analysis, v)?)));
    let dash = found.iter().find(|(s, _)| *s == Stroke::Dash).map(|(_, v)| v.clone());
    if let Some((s, v)) = found.iter().find(|(s, _)| matches!(s, Stroke::Arrows | Stroke::Pattern)) {
        return drawn(analysis, *s, v);
    }
    let w = width.as_ref().map(|(_, w)| *w);
    let mut text = Vec::new();
    if let Some((v, w)) = &width {
        text.push(format!("line width {}", if v.trim().ends_with("pt") { v.trim().to_string() } else { pt(*w) }));
    }
    let mut lengths = Vec::new();
    if let Some(dash) = &dash {
        let words = dash.split("phase").next().unwrap_or_default();
        for part in words.split("on").flat_map(|p| p.split("off")).map(str::trim).filter(|p| !p.is_empty()) {
            lengths.push(points(analysis, part).or(w).or_else(|| line_width(analysis))?);
        }
        text.push(match dash.trim() {
            "" => "solid".into(),
            d => format!("dash pattern {d}"),
        });
    }
    if text.is_empty() {
        return None;
    }
    let w = w.or_else(|| line_width(analysis)).unwrap_or(UNKNOWN_WIDTH);
    Some(Preview { text: text.join(", "), svg: line(w, &lengths) })
}

pub fn arrow_specs(analysis: &Analysis) -> Vec<String> {
    tips(analysis).iter().map(Tip::to_string).collect()
}

fn tips(analysis: &Analysis) -> Vec<Tip> {
    let mut ends = BTreeSet::new();
    let mut starts = BTreeMap::new();
    for index in 0..analysis.interner.len() as u32 {
        let sym = Sym(index);
        let name = analysis.interner.name(sym);
        let Some(m) = (name.starts_with("pgf@ar@")).then(|| body(analysis, sym)).flatten() else { continue };
        if let Some(end) = name.strip_prefix("pgf@ar@code@").or_else(|| name.strip_prefix("pgf@ar@means@")) {
            ends.insert(end.to_string());
        } else if let Some(start) = name.strip_prefix("pgf@ar@start@") {
            starts.insert(start.to_string(), crate::engine::tex::detokenize(&m.replacement_text, &analysis.interner));
        }
    }
    let mut out: Vec<Tip> = ends.iter().filter_map(|e| Some(Tip(None, Some(Plain::of(e)?)))).collect();
    for (start, end) in starts.iter().filter(|(_, e)| ends.contains(*e)) {
        let Some(from) = Plain::of(start) else { continue };
        out.push(Tip(Some(from.clone()), None));
        if start != end {
            out.extend(Plain::of(end).map(|end| Tip(Some(from), Some(end))));
        }
    }
    out
}

use plain::Plain;

mod plain {
    /// Previews run without the user's trust, so only [`Plain::of`] may make one: document names must say nothing else
    /// to TeX.
    #[derive(Clone, PartialEq, Eq, Debug)]
    pub struct Plain(String);

    const MARKS: &str = " -_.'*|<>()+:";

    impl Plain {
        pub fn of(name: &str) -> Option<Plain> {
            let plain = |c: char| c.is_ascii_alphanumeric() || MARKS.contains(c);
            (!name.trim().is_empty() && name.chars().all(plain)).then(|| Plain(name.into()))
        }

        pub fn as_str(&self) -> &str {
            &self.0
        }
    }

    impl std::fmt::Display for Plain {
        fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
            f.write_str(&self.0)
        }
    }
}

struct Tip(Option<Plain>, Option<Plain>);

impl std::fmt::Display for Tip {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let name = |n: &Option<Plain>| {
            let name = n.as_ref().map(Plain::to_string).unwrap_or_default();
            if name.contains(' ') { format!("{{{name}}}") } else { name }
        };
        write!(f, "{}-{}", name(&self.0), name(&self.1))
    }
}

fn declared_names(analysis: &Analysis, prefix: &str, strip: &str) -> Vec<String> {
    let names = (0..analysis.interner.len() as u32).map(Sym).filter_map(|sym| {
        let name = analysis.interner.name(sym).strip_prefix(prefix)?;
        let name = name.strip_prefix(strip).unwrap_or(name);
        (analysis.env.is_defined(sym) && !name.is_empty() && !name.contains('@')).then(|| name.to_string())
    });
    names.collect::<BTreeSet<_>>().into_iter().collect()
}

pub fn pattern_names(analysis: &Analysis) -> Vec<String> {
    declared_names(analysis, "pgf@pattern@name@", "meta@")
}

pub fn shape_names(analysis: &Analysis) -> Vec<String> {
    declared_names(analysis, "pgf@sh@s@", "")
}

pub fn library_shapes(analysis: &Analysis) -> Vec<(String, String)> {
    let have = shape_names(analysis);
    let usable = |n: &str| !n.is_empty() && !n.contains(['#', '\\', '@']);
    let mut out = crate::linter::shared::library_declared(analysis, "shape");
    out.retain(|(n, _)| usable(n) && !have.contains(n));
    out.sort();
    out
}

const ARROW: &str = "arrow";
const PATTERN: &str = "pattern";
const SHAPE: &str = "shape";
const KEY: &str = "key";
const FONT: &str = "font";
const MATH_FONT: &str = "mathfont";
const BARE: &str = "bare";

fn sheet_key(kind: &str, name: &str) -> String {
    format!("{kind}:{}", name.trim())
}

fn kind_of(key: &str) -> &str {
    key.split_once(':').map_or("", |(kind, _)| kind)
}

#[derive(Default)]
struct Sheet {
    svgs: BTreeMap<String, String>,
    loaded: Option<Option<std::path::PathBuf>>,
    busy: bool,
    failed: bool,
}

static SHEET: Mutex<Sheet> = Mutex::new(Sheet { svgs: BTreeMap::new(), loaded: None, busy: false, failed: false });

/// TeX draws the sprites, so another release's or `dvisvgm`'s sheet must not be reused.
fn sheet_path(analysis: &Analysis) -> Option<std::path::PathBuf> {
    sheet_in(&analysis.settings, installation_key(analysis))
}

fn sheet_in(cfg: &crate::project::config::Config, key: u64) -> Option<std::path::PathBuf> {
    crate::caches::format::enabled_cache_dir(cfg).map(|d| d.join(format!("previews-v4-{key:016x}.json")))
}

/// A cut-off arrow is neither kept nor read back.
fn whole(key: &str, svg: &str) -> bool {
    if svg.is_empty() || kind_of(key) != ARROW {
        return !svg.is_empty();
    }
    let view = svg.split("viewBox=").nth(1).and_then(|v| v.get(1..)?.split(['\'', '"']).next()).unwrap_or_default();
    let size: Vec<f64> = view.split_whitespace().skip(2).filter_map(|n| n.parse().ok()).collect();
    const BOX_SLACK: f64 = 0.98;
    let bp = |cm: f64| cm * 72.0 / 2.54 * BOX_SLACK;
    matches!(size[..], [w, h] if w >= bp(ARROW_W + 2.0 * TIP_ROOM) && h >= bp(TIP_ROOM))
}

fn installation_key(analysis: &Analysis) -> u64 {
    static DVISVGM: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    let dvisvgm = DVISVGM.get_or_init(|| {
        let out = std::process::Command::new("dvisvgm").arg("--version").output();
        out.map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default()
    });
    let d = &analysis.distribution;
    installation_hash(&d.roots, d.year, d.format_version.as_deref(), dvisvgm)
}

fn installation_hash(roots: &[std::path::PathBuf], year: Option<u32>, format: Option<&str>, dvisvgm: &str) -> u64 {
    let roots: Vec<String> = roots.iter().map(|r| r.display().to_string()).collect();
    let text = format!("{}\n{year:?}\n{format:?}\n{dvisvgm}", roots.join("\n"));
    fnv(text.as_bytes())
}

fn fnv(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3))
}

fn load(sheet: &mut Sheet, analysis: &Analysis) {
    let path = sheet_path(analysis);
    if sheet.loaded.as_ref() != Some(&path) {
        *sheet = Sheet { loaded: Some(path.clone()), ..Sheet::default() };
    }
    if sheet.svgs.is_empty() {
        // No TeX draws in the browser: it reads the sheet the site build drew, which may arrive after the first ask.
        let read = |p: std::path::PathBuf| {
            Some(read_sheet(&p))
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| read_sheet(&p.with_file_name("previews.json")))
        };
        sheet.svgs = path.map(read).unwrap_or_default();
    }
}

fn read_sheet(path: &std::path::Path) -> BTreeMap<String, String> {
    let read = crate::util::read(path).ok();
    let svgs = read.and_then(|b| serde_json::from_slice::<BTreeMap<String, String>>(&b).ok()).unwrap_or_default();
    svgs.into_iter().filter(|(key, svg)| whole(key, svg)).collect()
}

pub fn drawn(analysis: &Analysis, stroke: Stroke, name: &str) -> Option<Preview> {
    let (kind, what) = match stroke {
        Stroke::Arrows => (ARROW, "arrows"),
        Stroke::Shape => (SHAPE, "shape"),
        _ => (PATTERN, "pattern"),
    };
    let svg = sprite_of(analysis, &sheet_key(kind, name))?;
    Some(Preview { text: format!("{what}={}", name.trim()), svg })
}

pub fn font_sample(analysis: &Analysis, name: &str) -> Option<String> {
    sprite_of(analysis, &sheet_key(FONT, name))
}

pub fn math_font_sample(analysis: &Analysis, name: &str) -> Option<String> {
    sprite_of(analysis, &sheet_key(MATH_FONT, name))
}

fn sprite_of(analysis: &Analysis, key: &str) -> Option<String> {
    let mut sheet = crate::util::lock(&SHEET);
    load(&mut sheet, analysis);
    match sheet.svgs.get(key) {
        Some(svg) if !svg.is_empty() => Some(svg.clone()),
        Some(_) => None,
        None => {
            if !cfg!(target_os = "emscripten") && !sheet.busy && !sheet.failed {
                sheet.busy = true;
                let mut plan = wanted(analysis);
                let math = |w: &str| kind_of(w) == MATH_FONT;
                if !math(key) {
                    plan.sprites.retain(|w, _| !math(w));
                }
                plan.sprites.retain(|w, _| !sheet.svgs.contains_key(w));
                let path = sheet.loaded.clone().flatten();
                std::thread::spawn(move || {
                    let svgs = crate::util::guard::caught(|| render(&plan, path.as_deref())).ok().flatten();
                    let mut sheet = crate::util::lock(&SHEET);
                    if sheet.loaded.as_ref() == Some(&path) {
                        sheet.busy = false;
                        sheet.failed = svgs.is_none();
                        sheet.svgs.extend(svgs.unwrap_or_default());
                        save(path.as_deref(), &sheet.svgs);
                    }
                });
            }
            None
        }
    }
}

/// A failed sprite is this process's failure and is never saved.
fn save(path: Option<&std::path::Path>, svgs: &BTreeMap<String, String>) {
    let drawn: BTreeMap<&String, &String> = svgs.iter().filter(|(key, svg)| whole(key, svg)).collect();
    if let (Some(path), Ok(json)) = (path, serde_json::to_vec(&drawn)) {
        let _ = crate::util::write_atomic(path, &json);
    }
}

struct Plan {
    sprites: BTreeMap<String, Sample>,
    timeout: u32,
}

#[derive(Clone, PartialEq, Eq, Debug)]
struct Origin {
    command: Plain,
    name: Plain,
    options: Vec<Plain>,
}

impl Origin {
    fn of(load: &str) -> Option<Origin> {
        let (command, name) = crate::linter::shared::load_parts(load)?;
        Origin::new(command, name, &[])
    }

    fn new(command: &str, name: &str, options: &[&str]) -> Option<Origin> {
        let options = options.iter().filter_map(|o| Plain::of(o)).collect();
        Some(Origin { command: Plain::of(command)?, name: Plain::of(name)?, options })
    }
}

impl std::fmt::Display for Origin {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "\\{}", self.command)?;
        let options: Vec<String> = self.options.iter().map(Plain::to_string).collect();
        if !options.is_empty() {
            write!(f, "[{}]", options.join(","))?;
        }
        write!(f, "{{{}}}", self.name)
    }
}

struct Sample {
    origins: Vec<Origin>,
    setup: String,
    body: String,
    engine: Engine,
    bare: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Engine {
    Latex,
    Xetex,
}

impl Sample {
    fn of(origins: Vec<Origin>, body: String) -> Sample {
        Sample { origins, setup: String::new(), body, engine: Engine::Latex, bare: None }
    }

    fn preamble(&self) -> String {
        let driver = match self.engine {
            Engine::Latex => "\\def\\pgfsysdriver{pgfsys-dvisvgm.def}",
            Engine::Xetex => "",
        };
        let loads: String = self.origins.iter().map(|o| format!("{o}\n")).collect();
        format!("{driver}\\documentclass{{article}}\n{loads}{}", self.setup)
    }
}

type Samples = Vec<(String, Sample)>;
type Renderer = fn(&Analysis) -> Samples;

const TYPESET: [(&str, Renderer); 6] = [
    (ARROW, arrow_samples),
    (PATTERN, pattern_samples),
    (SHAPE, shape_samples),
    (KEY, key_samples),
    (FONT, font_samples),
    (MATH_FONT, math_font_samples),
];

fn tikz(analysis: &Analysis) -> Vec<Origin> {
    let more = library_shapes(analysis);
    let loads = libraries(analysis);
    let mut out: Vec<Origin> = Origin::of("\\usepackage{tikz}").into_iter().collect();
    for origin in loads.iter().chain(more.iter().map(|(_, l)| l)).filter_map(|l| Origin::of(l)) {
        if !out.contains(&origin) {
            out.push(origin);
        }
    }
    out
}

fn arrow_samples(analysis: &Analysis) -> Samples {
    let origins = tikz(analysis);
    let sample = |tip: Tip| {
        // A tip declared by `\pgfarrowsdeclare` adds nothing to the bounding box, so the points around the line must
        // leave room.
        let body = format!(
            "\\tikz{{\\path (-{TIP_ROOM}cm,-{h}cm) ({}cm,{h}cm);\\draw[ink,thick,{tip}] (0,0) -- ({ARROW_W}cm,0);}}", // not prose
            ARROW_W + TIP_ROOM,
            h = TIP_ROOM / 2.0
        );
        (tip.to_string(), Sample::of(origins.clone(), body))
    };
    tips(analysis).into_iter().map(sample).collect()
}

fn named_samples(analysis: &Analysis, names: Vec<String>, body: impl Fn(&Plain) -> String) -> Samples {
    let origins = tikz(analysis);
    let sample = |name: String| {
        let body = body(&Plain::of(&name)?);
        Some((name, Sample::of(origins.clone(), body)))
    };
    names.into_iter().filter_map(sample).collect()
}

fn pattern_samples(analysis: &Analysis) -> Samples {
    named_samples(analysis, pattern_names(analysis), |name| {
        format!("\\tikz\\path[pattern={{{name}}},pattern color=ink] (0,0) rectangle (0.9,0.45);") // not prose
    })
}

fn shape_samples(analysis: &Analysis) -> Samples {
    let names = shape_names(analysis).into_iter().chain(library_shapes(analysis).into_iter().map(|(n, _)| n));
    named_samples(analysis, names.collect(), |name| {
        format!(
            "\\tikz\\node[draw=ink,fill=ink,fill opacity=.15,shape={{{name}}},inner sep=0pt] {{\\rule{{{SAMPLE_W}cm}}{{0pt}}\\rule{{0pt}}{{{SAMPLE_H}cm}}}};" // not prose
        )
    })
}

const FONT_SAMPLE: &str = "\\mbox{\\color{ink}Aa Bb 123}";

const MATH_SAMPLE: &str = "\\mbox{\\color{ink}$\\displaystyle\\sum_{i}\\prod_{k}\\int f\\,dx\\; \\alpha+\\Gamma x$}"; // not prose

fn font_samples(analysis: &Analysis) -> Samples {
    let fonts = analysis.settings.type_plugins.font.fonts.iter();
    let samples = fonts.filter_map(|(name, spec)| {
        let package = spec.first().filter(|p| crate::linter::shared::installed_package(analysis, p))?;
        let origins = [
            Origin::of("\\usepackage{xcolor}")?,
            Origin::new("usepackage", "fontenc", &["T1"])?,
            Origin::new("usepackage", package, &[])?,
        ];
        let mut sample = Sample::of(origins.into(), FONT_SAMPLE.into());
        if spec.get(2).is_some_and(|s| s == "sans") {
            sample.setup = "\\renewcommand\\familydefault\\sfdefault".into();
        }
        Some((name.clone(), sample))
    });
    samples.collect()
}

fn math_font_samples(analysis: &Analysis) -> Samples {
    let declared = crate::linter::shared::declared(analysis, "mathfont");
    let samples = declared.into_iter().filter_map(|(name, files)| {
        let file = files.first()?;
        let mut origins = vec![Origin::of("\\usepackage{xcolor}")?];
        let mut sample = Sample::of(Vec::new(), MATH_SAMPLE.into());
        if file.ends_with(".otf") {
            origins.push(Origin::of("\\usepackage{unicode-math}")?);
            sample.setup = format!("\\setmathfont{{{}}}", Plain::of(file)?);
            sample.engine = Engine::Xetex;
        } else {
            origins.push(Origin::new("usepackage", file.without_sty(), &[])?);
        }
        sample.origins = origins;
        Some((name, sample))
    });
    samples.collect()
}

fn wanted(analysis: &Analysis) -> Plan {
    let sprites = TYPESET
        .iter()
        .flat_map(|(kind, samples)| samples(analysis).into_iter().map(move |(n, s)| (sheet_key(kind, &n), s)))
        .collect();
    Plan { sprites, timeout: analysis.settings.compile.preview_timeout }
}

#[derive(Clone, Copy, PartialEq)]
enum Draws {
    InPicture,
    Picture,
}

const DRAWING: [(&str, Draws); 5] = [
    ("path", Draws::InPicture),
    ("scope", Draws::InPicture),
    ("pgfusepath", Draws::InPicture),
    ("tikz", Draws::Picture),
    ("pgfpicture", Draws::Picture),
];

struct Painter {
    command: String,
    family: String,
    sym: Sym,
    draws: Draws,
}

fn group(text: &str) -> Option<(&str, &str)> {
    let rest = text.trim_start().strip_prefix('{')?;
    let mut depth = 0u32;
    for (i, c) in rest.char_indices() {
        match c {
            '{' => depth += 1,
            '}' if depth == 0 => return Some((&rest[..i], &rest[i + 1..])),
            '}' => depth -= 1,
            _ => {}
        }
    }
    None
}

fn handed(text: &str) -> Option<&str> {
    let after = |command: &'static str| text.match_indices(command).map(move |(i, _)| &text[i + command.len()..]);
    let quick = after("\\pgfqkeys").find_map(|rest| {
        let (family, rest) = group(rest)?;
        group(rest)?.0.contains("#1").then_some(family)
    });
    let listed = || {
        after("\\pgfkeys").find_map(|rest| {
            let (list, _) = group(rest)?;
            let (family, rest) = list.split_once("/.cd")?;
            rest.contains("#1").then_some(family)
        })
    };
    quick.or_else(listed).map(str::trim).filter(|f| f.starts_with('/'))
}

fn painters(analysis: &Analysis) -> Vec<Painter> {
    let mut found = Vec::new();
    for sym in (0..analysis.interner.len() as u32).map(Sym) {
        let name = analysis.interner.name(sym);
        let Some(command) = name.strip_prefix('\\').or_else(|| name.strip_suffix(" code")) else { continue };
        if command.is_empty() || !command.chars().all(|c| c.is_ascii_alphabetic()) {
            continue;
        }
        let Some(m) = body(analysis, sym).filter(|m| m.arity() == 1) else { continue };
        let text = crate::engine::tex::detokenize(&m.replacement_text, &analysis.interner);
        let Some(family) = handed(&text) else { continue };
        let reached = reaches(analysis, &m.replacement_text, DEPTH, &mut BTreeSet::new(), &DRAWING);
        let environment = text.contains("{tikzpicture}") || text.contains("{pgfpicture}");
        let draws = if environment { Some(Draws::Picture) } else { reached.first().copied() };
        if let Some(draws) = draws {
            found.push(Painter { command: command.into(), family: family.into(), sym, draws });
        }
    }
    let alone = |p: &Painter| found.iter().filter(|q| q.family == p.family).count() == 1;
    let keep: Vec<bool> = found.iter().map(alone).collect();
    found.into_iter().zip(keep).filter_map(|(p, keep)| keep.then_some(p)).collect()
}

fn package_of(analysis: &Analysis, sym: Sym) -> Option<Origin> {
    let package = analysis.facts.defs.iter().rev().find(|d| d.name == sym)?.package?;
    let name = analysis.interner.name(package);
    let load = analysis.facts.loads.iter().find(|l| l.kind == LoadKind::Package && l.name == name)?;
    let options: Vec<&str> = load.options.iter().map(String::as_str).collect();
    Origin::new("usepackage", name, &options)
}

struct Shown {
    command: String,
    key: String,
    origin: Origin,
    draws: Draws,
    print: u64,
}

fn key_sprite(path: &str, shown: &Shown) -> String {
    format!("{path}@{:016x}", shown.print)
}

fn package_print(analysis: &Analysis, origin: &Origin, package: Option<Sym>) -> u64 {
    let defining = analysis.facts.defs.iter().filter(|d| d.package == package).map(|d| usize::from(d.span.file));
    let mut text = origin.to_string().into_bytes();
    for file in defining.collect::<BTreeSet<_>>() {
        if let Some(info) = analysis.files.get(file) {
            text.extend(crate::util::read(&info.path).unwrap_or_default());
        }
    }
    fnv(&text)
}

fn stands_alone(record: &crate::queries::query::Record) -> bool {
    let text = |f: &str| record.get(f).and_then(|v| v.as_str()).unwrap_or_default();
    match text("kind") {
        "is if" => true,
        "style" | "code" => !text("value").contains("#1") || record.get("default").is_some_and(|d| !d.is_null()),
        _ => false,
    }
}

fn shown_keys(analysis: &Analysis) -> BTreeMap<String, Shown> {
    let mut out = BTreeMap::new();
    for painter in painters(analysis) {
        let Some(origin) = package_of(analysis, painter.sym) else { continue };
        let package = analysis.interner.lookup(origin.name.as_str());
        let defined: BTreeSet<Sym> =
            analysis.facts.defs.iter().filter(|d| d.package == package).map(|d| d.name).collect();
        let family = format!("{}/", painter.family);
        let print = package_print(analysis, &origin, package);
        for record in crate::queries::query::pgfkeys(analysis, Some(&family)) {
            let text = |f: &str| record.get(f).and_then(|v| v.as_str()).unwrap_or_default();
            let path = text("key");
            let Some(key) = path.strip_prefix(&family) else { continue };
            let stored = analysis.interner.lookup(&format!("pgfk@{path}/.@cmd"));
            if !stands_alone(&record) || key.contains(['@', '/', '.']) || !stored.is_some_and(|s| defined.contains(&s))
            {
                continue;
            }
            let shown = Shown {
                command: painter.command.clone(),
                key: key.into(),
                origin: origin.clone(),
                draws: painter.draws,
                print,
            };
            out.insert(path.to_string(), shown);
        }
    }
    out
}

fn key_samples(analysis: &Analysis) -> Samples {
    let loads = tikz(analysis);
    let sample = |(path, shown): (&String, &Shown)| {
        let command = format!("\\{}", Plain::of(&shown.command)?);
        let call = |options: String| match shown.draws {
            Draws::Picture => format!("{command}{options}"),
            Draws::InPicture => format!("\\tikz{{{command}{options};}}"),
        };
        let body = call(format!("[{}]", Plain::of(&shown.key)?));
        let mut origins = loads.clone();
        origins.push(shown.origin.clone());
        let mut sample = Sample::of(origins, body);
        sample.bare = Some(call(String::new()));
        Some((key_sprite(path, shown), sample))
    };
    shown_keys(analysis).iter().filter_map(sample).collect()
}

pub fn libraries(analysis: &Analysis) -> Vec<String> {
    let mut out = BTreeSet::new();
    for info in &analysis.files {
        let file = info.path.rsplit(['/', '\\']).next().unwrap_or_default();
        let Some(stem) = file.strip_suffix(".code.tex") else { continue };
        if let Some(lib) = stem.strip_prefix("tikzlibrary") {
            out.insert(format!("\\usetikzlibrary{{{lib}}}"));
        } else if let Some(lib) = stem.strip_prefix("pgflibrary") {
            out.insert(format!("\\usepgflibrary{{{lib}}}"));
        }
    }
    out.into_iter().collect()
}

pub fn sheet(analysis: &Analysis) -> BTreeMap<String, String> {
    let mut plan = wanted(analysis);
    let mut sheet = crate::util::lock(&SHEET);
    load(&mut sheet, analysis);
    let wanted: Vec<String> = plan.sprites.keys().cloned().collect();
    plan.sprites.retain(|w, _| !sheet.svgs.contains_key(w));
    if !plan.sprites.is_empty() {
        let path = sheet.loaded.clone().flatten();
        sheet.svgs.extend(render(&plan, path.as_deref()).unwrap_or_default());
        save(path.as_deref(), &sheet.svgs);
    }
    wanted.into_iter().filter_map(|w| Some((w.clone(), with_end(&w, sheet.svgs.get(&w)?)))).collect()
}

fn with_end(key: &str, svg: &str) -> String {
    let at = |s: &str| -> Option<f64> { s.split("translate(").nth(1)?.split([',', ')']).next()?.parse().ok() };
    let scale = svg.split("scale(").nth(1).and_then(|s| s.split([',', ')']).next()?.parse::<f64>().ok()).unwrap_or(1.0);
    match (kind_of(key) == ARROW, at(svg), svg.find("<svg")) {
        (true, Some(x), Some(i)) if !svg.contains("data-end") => {
            let end = x + ARROW_W * 72.27 / 2.54 * scale;
            format!("{}<svg data-end='{end}'{}", &svg[..i], &svg[i + 4..])
        }
        _ => svg.to_string(),
    }
}

fn render(plan: &Plan, sheet: Option<&std::path::Path>) -> Option<BTreeMap<String, String>> {
    let sheet = sheet?;
    crate::util::private_dir(sheet.parent()?).ok()?;
    let dir = crate::util::fresh_dir(&sheet.with_file_name("previews")).ok()?;
    let mut docs: BTreeMap<(String, Engine), BTreeMap<String, String>> = BTreeMap::new();
    for (key, sample) in &plan.sprites {
        let pages = docs.entry((sample.preamble(), sample.engine)).or_default();
        pages.insert(key.clone(), sample.body.clone());
        if let Some(bare) = &sample.bare {
            pages.insert(sheet_key(BARE, bare), bare.clone());
        }
    }
    let mut svgs = BTreeMap::new();
    let mut started = docs.is_empty();
    for (i, ((preamble, engine), pages)) in docs.iter().enumerate() {
        let (keys, bodies): (Vec<String>, Vec<String>) = pages.clone().into_iter().unzip();
        match draw(&dir.join(format!("doc-{i}")), preamble, &keys, &bodies, *engine, plan.timeout) {
            Drawing::Ran(mut drawn) => {
                blank_unchanged(&mut drawn, &plan.sprites);
                svgs.extend(drawn);
                started = true;
            }
            Drawing::NotStarted => {}
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
    started.then_some(svgs)
}

fn blank_unchanged(svgs: &mut BTreeMap<String, String>, sprites: &BTreeMap<String, Sample>) {
    for (key, sample) in sprites {
        let Some(bare) = &sample.bare else { continue };
        let same = svgs.get(key).zip(svgs.get(&sheet_key(BARE, bare))).is_some_and(|(a, b)| same_picture(a, b));
        if same {
            svgs.insert(key.clone(), String::new());
        }
    }
    svgs.retain(|key, _| kind_of(key) != BARE);
}

fn same_picture(a: &str, b: &str) -> bool {
    renumbered(a) == renumbered(b)
}

/// dvisvgm numbers ids by page, pgf's driver by document, so both are renumbered before comparing.
fn renumbered(svg: &str) -> String {
    static ID: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let id = ID.get_or_init(|| regex::Regex::new(r#"\bid=['"]([^'"]*)['"]"#).unwrap());
    static NAME: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let name = NAME.get_or_init(|| regex::Regex::new(r#"(\bid=['"]|#)([^'")]*)"#).unwrap());
    let places: BTreeMap<&str, usize> =
        id.captures_iter(svg).enumerate().filter_map(|(place, c)| Some((c.get(1)?.as_str(), place))).collect();
    let renamed = name.replace_all(svg, |c: &regex::Captures| match places.get(&c[2]) {
        Some(place) => format!("{}{place}", &c[1]),
        None => c[0].to_string(),
    });
    renamed.into_owned()
}

#[allow(clippy::disallowed_methods)] // no kept answer stands on it
fn files(dir: &std::path::Path) -> impl Iterator<Item = std::path::PathBuf> {
    std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path())
}

enum Drawing {
    Ran(BTreeMap<String, String>),
    NotStarted,
}

impl Drawing {
    fn stopped(error: &std::io::Error, wanted: &[String]) -> Drawing {
        match error.kind() {
            std::io::ErrorKind::Interrupted => Drawing::empty(wanted),
            _ => Drawing::NotStarted,
        }
    }

    fn empty(wanted: &[String]) -> Drawing {
        Drawing::Ran(wanted.iter().map(|w| (w.clone(), String::new())).collect())
    }
}

fn draw(
    dir: &std::path::Path,
    preamble: &str,
    wanted: &[String],
    pictures: &[String],
    engine: Engine,
    timeout: u32,
) -> Drawing {
    let tex = format!(
        "{preamble}\n\\pagestyle{{empty}}\\definecolor{{ink}}{{HTML}}{{{}}}\n\\begin{{document}}\n{}\n\\end{{document}}\n",
        INK.trim_start_matches('#'),
        pictures
            .iter()
            .enumerate()
            .map(|(i, p)| format!("\\clearpage\\mbox{{\\special{{dvisvgm:raw <!--sprite {i}-->}}{p}}}"))
            .collect::<Vec<_>>()
            .join("\n")
    );
    if crate::util::write_atomic(&dir.join("previews.tex"), tex.as_bytes()).is_err() {
        return Drawing::NotStarted;
    }
    let run = |program: &str, args: &[&str]| {
        let start = std::time::Instant::now();
        let late = || (timeout > 0 && start.elapsed().as_secs() >= timeout.into()).then(|| "out of time".to_string());
        let mut command = std::process::Command::new(program);
        command.args(args).current_dir(dir).envs([("openin_any", "p"), ("openout_any", "p")]);
        crate::util::process::output_unless(&mut command, late)
    };
    let quiet = ["-no-shell-escape", "-interaction=batchmode", "previews.tex"];
    let (output, ran) = match engine {
        Engine::Xetex => ("previews.xdv", run("xelatex", &[&["-no-pdf"][..], &quiet].concat())),
        Engine::Latex => ("previews.dvi", run("latex", &quiet)),
    };
    if let Err(error) = ran {
        return Drawing::stopped(&error, wanted);
    }
    let drawn = || files(dir).any(|f| f.extension() == Some("svg".as_ref()));
    let mut converted = false;
    for exact in [&["--exact-bbox"][..], &[]] {
        let args = [exact, &["--no-fonts", "--page=1-", "--output=p%p.svg", output]].concat();
        match run("dvisvgm", &args) {
            Ok(out) if out.status.success() && drawn() => {
                converted = true;
                break;
            }
            Ok(_) => {}
            Err(error) => return Drawing::stopped(&error, wanted),
        }
    }
    if !converted {
        return Drawing::empty(wanted);
    }
    static MARK: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let mark = MARK.get_or_init(|| regex::Regex::new(r"<!--sprite (\d+)-->").unwrap());
    static SIZE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let size = SIZE.get_or_init(|| regex::Regex::new(r"(width|height)='([0-9.]+)pt'").unwrap());
    let mut svgs: BTreeMap<String, String> = wanted.iter().map(|w| (w.clone(), String::new())).collect();
    for file in files(dir) {
        let Ok(svg) = crate::util::read_to_string(file) else { continue };
        let n = mark.captures(&svg).and_then(|c| c[1].parse::<usize>().ok());
        let (Some(at), Some(w)) = (svg.find("<svg"), n.and_then(|n| wanted.get(n))) else { continue };
        let svg = mark.replace(svg[at..].trim(), "");
        let points = |c: &regex::Captures| c[2].parse::<f64>().unwrap_or_default();
        let tall = size.captures_iter(&svg).find(|c| &c[1] == "height").map_or(0.0, |c| points(&c));
        let scale = if tall * PX > MAX_PX { MAX_PX / tall } else { PX };
        let svg = size.replace_all(&svg, |c: &regex::Captures| format!("{}='{:.2}'", &c[1], points(c) * scale));
        svgs.insert(w.clone(), Some(svg.into_owned()).filter(|svg| whole(w, svg)).unwrap_or_default());
    }
    Drawing::Ran(svgs)
}

const FORMULA_PX: f64 = 18.0;

pub fn formula(
    analysis: &Analysis,
    file: crate::engine::tex::FileId,
    from: (u32, u32),
    to: (u32, u32),
) -> Option<Preview> {
    use crate::analysis::facts::Align;
    use std::fmt::Write;
    let text = &analysis.facts.text;
    let n = text.site.len().min(text.at.len());
    let inside =
        |i: &usize| text.site[*i].file == file && (from..=to).contains(&(text.site[*i].line, text.site[*i].col));
    let mut own: Vec<usize> = (0..n).filter(inside).collect();
    let (on_page, lost) = super::query::reach(text);
    own.retain(|&i| !lost[i]);
    if own.iter().any(|&i| on_page[i]) {
        own.retain(|&i| on_page[i]);
    }
    let is_math = |i: usize| text.math.binary_search_by_key(&(i as u32), |m| m.0).is_ok();
    let (mut lo, mut hi) = (*own.first()?, *own.last()?);
    while lo > 0 && is_math(lo - 1) && is_math(lo) {
        lo -= 1;
    }
    while hi + 1 < n && is_math(hi + 1) && is_math(hi) {
        hi += 1;
    }
    let own: Vec<usize> = (lo..=hi).filter(|&i| !lost[i] && on_page[i] == on_page[own[0]]).collect();
    let math = own.iter().filter(|&&i| is_math(i)).count();
    if math == 0 || math * 2 < own.len() {
        return None;
    }
    let (first, last) = (own[0], own[own.len() - 1]);
    let atoms = super::query::math_atoms(text, &analysis.settings.conventions.math_symbols, first..last + 1);
    let chars: Vec<char> = text.chars.chars().skip(first).take(last + 1 - first).collect();
    let arms: BTreeSet<u32> = text.arms.iter().map(|a| a.0).collect();
    let mut marks = text.align.iter().skip_while(|(at, _)| (*at as usize) < first).peekable();
    let (mut plain, mut spans, mut scripts) = (String::new(), String::new(), Vec::<(bool, usize)>::new());
    let close = |plain: &mut String, scripts: &mut Vec<(bool, usize)>| {
        let Some((_, at)) = scripts.pop() else { return };
        match plain[at..].chars().count() == 1 {
            true => _ = plain.remove(at - 1),
            false => plain.push('}'),
        }
    };
    for &i in &own {
        while let Some((_, mark)) = marks.next_if(|(at, _)| *at as usize <= i) {
            match mark {
                Align::Script(sup) => {
                    plain.push_str(if *sup { "^{" } else { "_{" });
                    scripts.push((*sup, plain.len()));
                }
                Align::ScriptEnd => close(&mut plain, &mut scripts),
                _ => {}
            }
        }
        let c = chars[i - first];
        // math sets no spaces (tex.web § 1045)
        if c == ' ' && is_math(i) {
            continue;
        }
        let (tag, glyph) = atoms.get(&i).copied().unwrap_or(('0', None));
        let unknown = crate::engine::tex::is_unknown_char(c);
        let shown = if unknown { "?".to_string() } else { super::query::public(glyph.unwrap_or(c)) };
        plain.push_str(if unknown { "⟨?⟩" } else { &shown });
        let size = FORMULA_PX * 0.7f64.powi(scripts.len().min(2) as i32);
        let rise: f64 = scripts.iter().map(|&(sup, _)| if sup { 0.4 } else { -0.25 }).sum::<f64>() * FORMULA_PX;
        let faint = unknown || arms.contains(&(i as u32));
        let _ = write!(
            spans,
            "<tspan y=\"{:.1}\" font-size=\"{size:.1}\"{}{}>{}</tspan>",
            FORMULA_PX * 1.6 - rise,
            if tag == 'i' { " font-style=\"italic\"" } else { "" },
            if faint { " opacity=\"0.45\"" } else { "" },
            shown.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
        );
    }
    while !scripts.is_empty() {
        close(&mut plain, &mut scripts);
    }
    const GLYPH_ADVANCE: f64 = 0.62;
    let width = 8.0 + FORMULA_PX * GLYPH_ADVANCE * plain.chars().count() as f64;
    let height = FORMULA_PX * 2.4;
    let svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{width:.0}\" height=\"{height:.0}\"><text x=\"4\" fill=\"{INK}\" font-family=\"Latin Modern Math, STIX Two Math, Cambria Math, serif\" xml:space=\"preserve\">{spans}</text></svg>"
    );
    Some(Preview { text: plain, svg })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_installation_has_its_own_sheet() {
        let roots = [std::path::PathBuf::from("/texlive/2022/texmf-dist")];
        let key = |year, dvisvgm| installation_hash(&roots, Some(year), Some("2022-06-01"), dvisvgm);
        assert_eq!(key(2022, "dvisvgm 2.13"), key(2022, "dvisvgm 2.13"));
        assert_ne!(key(2022, "dvisvgm 2.13"), key(2025, "dvisvgm 2.13"));
        assert_ne!(key(2022, "dvisvgm 2.13"), key(2022, "dvisvgm 3.4"));
    }

    #[test]
    fn an_undrawn_sprite_is_not_kept() {
        let dir = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
            .join("target/scratch/preview-sheet-test");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(format!("sheet-{}.json", std::process::id()));
        let svgs =
            BTreeMap::from([("pattern:a".to_string(), "<svg/>".to_string()), ("pattern:b".to_string(), String::new())]);
        save(Some(&path), &svgs);
        assert_eq!(read_sheet(&path).keys().collect::<Vec<_>>(), ["pattern:a"]);
        std::fs::write(&path, r#"{"pattern:a":"<svg/>","pattern:c":""}"#).unwrap();
        assert_eq!(read_sheet(&path).keys().collect::<Vec<_>>(), ["pattern:a"]);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn the_sheet_is_in_the_run_s_cache() {
        let mut cfg = crate::project::config::Config::default();
        cfg.cache.dir = Some(std::path::PathBuf::from("/project/cache"));
        let path = sheet_in(&cfg, 1).unwrap();
        assert!(path.starts_with("/project/cache"), "{}", path.display());
        cfg.cache.enabled = false;
        assert_eq!(sheet_in(&cfg, 1), None);
    }

    #[test]
    fn a_family_is_read_off_the_command_s_text() {
        assert_eq!(handed("\\begingroup \\pgfqkeys {/pingu}{defaults, #1}\\path ;"), Some("/pingu"));
        assert_eq!(handed("\\pgfkeys {/demo/.cd,#1}"), Some("/demo"));
        assert_eq!(handed("\\pgfqkeys {/pingu}{fixed}"), None);
        assert_eq!(handed("\\tikzset {#1}"), None);
    }

    #[test]
    fn pictures_that_differ_in_id_numbers_are_the_same() {
        let page = |a: u32, b: u32, used: u32| {
            format!("<g id='page{a}'><clipPath id=\"pgfcp{b}\"/><path clip-path='url(#pgfcp{used})' fill='#888'/></g>")
        };
        assert!(same_picture(&page(1, 2, 2), &page(7, 9, 9)));
        assert!(!same_picture(&page(1, 2, 2), &page(7, 9, 7)));
    }

    fn rendered(name: &str, samples: Vec<(&str, Sample)>) -> Option<Option<BTreeMap<String, String>>> {
        let installed = |p: &str| std::process::Command::new(p).arg("--version").output().is_ok();
        if !installed("latex") || !installed("dvisvgm") {
            return None;
        }
        let sheet = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
            .join(format!("target/scratch/preview-{name}-{}/sheet.json", std::process::id()));
        let sprites = samples.into_iter().map(|(key, sample)| (key.to_string(), sample)).collect();
        Some(render(&Plan { sprites, timeout: 120 }, Some(&sheet)))
    }

    #[test]
    fn a_document_that_yields_no_page_is_not_a_failure() {
        let origins = vec![Origin::new("usepackage", "satexnosuchpackage", &[]).unwrap()];
        if let Some(svgs) = rendered("no-page", vec![("key:x", Sample::of(origins, "x".into()))]) {
            assert_eq!(svgs, Some(BTreeMap::from([("key:x".to_string(), String::new())])));
        }
    }

    #[test]
    fn a_clipped_and_shaded_picture_is_its_bare_one() {
        let origins = vec![Origin::of("\\usepackage{tikz}").unwrap()];
        let body = "\\tikz{\\clip (0,0) circle (1); \\shade (0,0) rectangle (1,1);}";
        let mut compared = Sample::of(origins.clone(), body.into());
        compared.bare = Some(format!("{body}{{}}"));
        let samples = vec![("key:compared", compared), ("key:alone", Sample::of(origins, body.into()))];
        if let Some(svgs) = rendered("shaded", samples) {
            let svgs = svgs.unwrap();
            assert!(svgs["key:alone"].contains("<clipPath"), "{svgs:?}");
            assert_eq!(svgs["key:compared"], "");
        }
    }

    #[test]
    fn only_a_plain_name_enters_the_source() {
        for name in
            ["Stealth", "to reversed", "Rays_1", "|<", "<->", "north east lines", "a.b-c", "Computer Modern Rightarrow"]
        {
            assert_eq!(Plain::of(name).map(|n| n.to_string()).as_deref(), Some(name));
        }
        for name in
            ["", " ", "a\\b", "a}b", "a{b", "a]b", "a,b", "a=b", "a^^b", "a%b", "a#b", "a$b", "a~b", "a\nb", "ä"]
        {
            assert_eq!(Plain::of(name), None, "`{name}`");
        }
        let load = "\\usetikzlibrary{arrows.meta}";
        assert_eq!(Origin::of(load).map(|o| o.to_string()).as_deref(), Some(load));
        let options = Origin::new("usepackage", "demo", &["draft", "a}b"]).map(|o| o.to_string());
        assert_eq!(options.as_deref(), Some("\\usepackage[draft]{demo}"));
        let tip = |a: &str, b: &str| Tip(Plain::of(a), Plain::of(b)).to_string();
        assert_eq!((tip("", "Stealth"), tip("to reversed", "")), ("-Stealth".into(), "{to reversed}-".into()));
    }

    #[test]
    fn a_cut_arrow_is_not_whole() {
        let svg = |w: f64, h: f64| format!("<svg width='1' viewBox='76.7 61.9 {w} {h}'></svg>");
        assert!(!whole("arrow:diamond-", &svg(26.308613, 0.797001)));
        assert!(whole("arrow:diamond-", &svg(42.5, 8.5)));
        assert!(!whole("arrow:diamond-", "<svg/>"));
        assert!(whole("shape:circle", "<svg/>"));
        assert!(!whole("shape:circle", ""));
    }

    #[test]
    fn an_arrow_sprite_names_its_line_end() {
        let svg =
            "<svg viewBox='76.7 54.2 42.5 8.5'><g transform='translate(85.2,58.5)scale(0.996264,-0.996264)'/></svg>";
        let out = with_end("arrow:->", svg);
        let end: f64 = out.split("data-end='").nth(1).unwrap().split('\'').next().unwrap().parse().unwrap();
        assert!((end - (85.2 + 0.9 / 2.54 * 72.27 * 0.996264)).abs() < 1e-9, "{out}");
        assert_eq!(with_end("arrow:->", &out), out, "once");
        assert_eq!(with_end("shape:circle", svg), svg);
    }
}
