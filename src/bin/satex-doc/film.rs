//! A film: the run of a source text step by step, as one SVG that moves by CSS alone, so GitHub shows it as an image
//! and the site, which inlines it, can stop and step it (site.ts, `films`). It shows the parts of the architecture
//! (map.rs) at their places: the stages, the state of the path (W, E, S, C, M) and the graph.
//!
//! A `.film` template, after its `{{pick: …}}` are filled in from satex's output:
//!
//! ```text
//! source FILE             the text above the frames
//! alt TEXT                what a reader who sees no picture is told
//! show 4 10-11            only these lines, each gap one row
//! frame LINE[:FROM-TO] STAGE[,STAGE]   the next step: the line or columns it reads, the stages at work
//! step N                  its number in `satex trace`
//! in TEXT                 the input it finds
//! to TEXT                 what that becomes; several follow each other
//! set PART NAME | VALUE [| open]       a row of E, S, C, M or R from here on; M holds one
//! drop PART NAME          takes the row away
//! def ID TEXT             a definition in the graph from here on
//! use ID TEXT [| open]    a use or a test, the row below
//! edge FROM TO [if]       dashed where a test decides
//! line LINE TEXT          the line reads TEXT from here on
//! mark FROM-TO KIND       a bar beside these lines: old, new or open
//! ```
//!
//! Blue is what the step changes, orange what is undecided. The classes start with `fm-`, since the page that inlines
//! a film has styles of its own.
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;

/// Seconds a frame stays, then measures in px: a monospace character, a row, the right column, the gutter.
const HOLD: f32 = 4.0;
const CHAR: f32 = 7.5;
const ROW: usize = 20;
const SIDE: usize = 336;
const LEFT: usize = 40;
/// The stages as the architecture numbers them.
const STAGES: [&str; 12] = [
    "characters",
    "tokens",
    "expansion",
    "execution",
    "both arms",
    "unknowns",
    "loops",
    "typeset",
    "files",
    "graph",
    "results",
    "effects",
];
/// The parts of a path's state in the right column, and what the last run left.
const PARTS: [(&str, &str); 5] =
    [("E", "store"), ("S", "open groups"), ("C", "undecided tests"), ("M", "being typeset"), ("R", "the second run")];

#[derive(Clone)]
struct Row {
    part: String,
    name: String,
    value: String,
    open: bool,
    new: bool,
}

#[derive(Clone)]
struct Node {
    id: String,
    text: String,
    use_: bool,
    open: bool,
    new: bool,
}

#[derive(Clone, Default)]
struct Frame {
    line: usize,
    cols: Option<(usize, usize)>,
    stages: Vec<usize>,
    step: String,
    input: Vec<String>,
    marks: BTreeMap<usize, String>,
    lines: BTreeMap<usize, String>,
    rows: Vec<Row>,
    nodes: Vec<Node>,
    /// From, to, whether a test decides, and whether this frame drew it.
    edges: Vec<(usize, usize, bool, bool)>,
}

struct Film {
    source: Vec<String>,
    alt: String,
    /// The lines shown, none for all.
    show: Vec<usize>,
    frames: Vec<Frame>,
}

fn esc(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// Monospace text held to the grid whatever font the reader has.
fn code(x: f32, y: usize, text: &str) -> String {
    let n = text.chars().count();
    if n == 0 {
        return String::new();
    }
    let body = regex::Regex::new(r"(\\([A-Za-z@]+|.))").expect("valid regex");
    let body = body.replace_all(&esc(text), r#"<tspan class="fm-cs">$1</tspan>"#).into_owned();
    let width = n as f32 * CHAR;
    format!("<text class=\"fm-m\" x=\"{x}\" y=\"{y}\" textLength=\"{width}\" xml:space=\"preserve\">{body}</text>")
}

/// `text` cut to `max` characters.
fn cut(text: &str, max: usize) -> String {
    if text.chars().count() <= max { text.to_string() } else { text.chars().take(max - 1).chain(['…']).collect() }
}

fn parse(template: &str) -> Result<Film, String> {
    let coded = regex::Regex::new(r"#(\d+);").expect("valid regex");
    let (mut source, mut alt, mut show, mut frames) = (Vec::new(), String::new(), Vec::new(), Vec::<Frame>::new());
    let range = |t: &str| t.split_once('-').and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?)));
    for line in template.lines().filter(|l| !l.trim().is_empty()) {
        // a pick comes escaped for Mermaid
        let line = coded.replace_all(line, |c: &regex::Captures| {
            c[1].parse().ok().and_then(char::from_u32).map(String::from).unwrap_or_default()
        });
        let bad = || format!("film: bad line `{line}`");
        let (word, rest) = line.split_once(' ').ok_or_else(bad)?;
        match word {
            "source" => {
                let text = fs::read_to_string(rest).map_err(|e| format!("{rest}: {e}"))?;
                source = text.lines().map(str::to_string).collect();
                continue;
            }
            "alt" => {
                alt = rest.to_string();
                continue;
            }
            "show" => {
                for w in rest.split(' ') {
                    let (a, b) = range(w).or_else(|| w.parse().ok().map(|l| (l, l))).ok_or_else(bad)?;
                    show.extend(a..=b);
                }
                continue;
            }
            "frame" => {
                let (at, stages) = rest.split_once(' ').ok_or_else(bad)?;
                let (at, cols) = at.split_once(':').map_or((at, None), |(l, c)| (l, range(c)));
                let mut f = frames.last().cloned().unwrap_or_default();
                (f.line, f.cols) = (at.parse().map_err(|_| bad())?, cols);
                f.stages = stages.split(',').map(|s| s.parse().map_err(|_| bad())).collect::<Result<_, _>>()?;
                f.step.clear();
                f.input.clear();
                f.rows.iter_mut().for_each(|r| r.new = false);
                f.nodes.iter_mut().for_each(|n| n.new = false);
                f.edges.iter_mut().for_each(|e| e.3 = false);
                frames.push(f);
                continue;
            }
            _ => {}
        }
        let f = frames.last_mut().ok_or_else(bad)?;
        let (bare, open) = rest.strip_suffix(" | open").map_or((rest, false), |r| (r, true));
        match word {
            "step" => f.step = rest.to_string(),
            "in" => f.input = vec![rest.to_string()],
            "to" => f.input.push(rest.to_string()),
            "set" => {
                let (part, row) = bare.split_once(' ').ok_or_else(bad)?;
                let (name, value) = row.split_once(" | ").unwrap_or((row, ""));
                if !PARTS.iter().any(|p| p.0 == part) {
                    return Err(bad());
                }
                let row = Row { part: part.into(), name: name.into(), value: value.into(), open, new: true };
                match f.rows.iter_mut().find(|r| r.part == part && (part == "M" || r.name == name)) {
                    Some(old) => *old = row,
                    None => f.rows.push(row),
                }
            }
            "drop" => {
                let (part, name) = rest.split_once(' ').ok_or_else(bad)?;
                f.rows.retain(|r| r.part != part || r.name != name);
            }
            "def" | "use" => {
                let (id, text) = bare.split_once(' ').ok_or_else(bad)?;
                f.nodes.push(Node { id: id.into(), text: text.into(), use_: word == "use", open, new: true });
            }
            "edge" => {
                let words: Vec<&str> = rest.split(' ').collect();
                let at = |i: usize| f.nodes.iter().position(|n| words.get(i) == Some(&n.id.as_str())).ok_or_else(bad);
                let edge = (at(0)?, at(1)?, words.len() > 2, true);
                f.edges.push(edge);
            }
            "mark" => {
                let (lines, kind) = rest.split_once(' ').ok_or_else(bad)?;
                let (a, b) = range(lines).ok_or_else(bad)?;
                f.marks.extend((a..=b).map(|l| (l, kind.to_string())));
            }
            "line" => {
                let (l, text) = rest.split_once(' ').ok_or_else(bad)?;
                f.lines.insert(l.parse().map_err(|_| bad())?, text.to_string());
            }
            _ => return Err(bad()),
        }
    }
    if source.is_empty() || frames.is_empty() {
        Err("film: no source or no frame".into())
    } else {
        Ok(Film { source, alt, show, frames })
    }
}

/// Where each vertex begins in its row and how wide it is.
fn places(nodes: &[Node]) -> Vec<(f32, f32)> {
    let mut next = [16.0, 16.0];
    let place = |n: &Node| {
        let (x, w) = (next[usize::from(n.use_)], n.text.chars().count() as f32 * CHAR + 14.0);
        next[usize::from(n.use_)] += w + 16.0;
        (x, w)
    };
    nodes.iter().map(place).collect()
}

/// The graph of a frame from `y`: definitions above, what uses them below.
fn graph(f: &Frame, y: usize, name: &str) -> String {
    let at = places(&f.nodes);
    let top = |n: &Node| y as f32 + if n.use_ { 66.0 } else { 0.0 };
    let mut out = String::new();
    for &(a, b, decides, new) in &f.edges {
        let mid = |i: usize| at[i].0 + at[i].1 / 2.0;
        let down = f.nodes[b].use_;
        let (y1, y2) = if down { (22.0, 64.0) } else { (66.0, 24.0) };
        // two that meet at a vertex stand apart: what flows down left of the middle, what a test decides right of it
        let shift = if down { -8.0 } else { 8.0 };
        let (x1, x2, y1, y2, m) = (mid(a) + shift, mid(b) + shift, y as f32 + y1, y as f32 + y2, y as f32 + 44.0);
        let class = format!("fm-edge{}{}", if decides { " fm-if" } else { "" }, if new { " fm-fresh" } else { "" });
        let _ = write!(
            out,
            "<path class=\"{class}\" d=\"M{x1} {y1}C{x1} {m},{x2} {m},{x2} {y2}\" marker-end=\"url(#tip-{name})\"/>"
        ); // not prose
    }
    for (n, (x, w)) in f.nodes.iter().zip(&at) {
        let _ = write!(
            out,
            "<rect class=\"fm-node{}\" x=\"{x}\" y=\"{}\" width=\"{w}\" height=\"22\" rx=\"5\"/>",
            tint(n.new, n.open),
            top(n)
        ); // not prose
        out += &code(x + 7.0, top(n) as usize + 15, &n.text);
    }
    out
}

/// The classes of what a step changed or left undecided.
fn tint(new: bool, open: bool) -> &'static str {
    match (new, open) {
        (true, true) => " fm-open fm-new",
        (false, true) => " fm-open",
        (true, false) => " fm-new",
        (false, false) => "",
    }
}

/// The film of a template as SVG, named `name`: its keyframes share the page with those of other films.
pub fn svg(template: &str, name: &str) -> Result<String, String> {
    let Film { source, alt, show, frames } = parse(template)?;
    let n = frames.len();
    let total = n as f32 * HOLD;
    let shown = |l: usize| show.is_empty() || show.contains(&l);
    // the row of each line: a gap has one row for all its lines
    let mut rows = Vec::new();
    for l in 1..=source.len() {
        let gap = !shown(l) && l > 1 && !shown(l - 1);
        rows.push(rows.last().map_or(0, |r| r + usize::from(!gap)));
    }
    if let Some(f) = frames.iter().find(|f| f.line == 0 || f.line > source.len() || !shown(f.line)) {
        return Err(format!("film: a frame points at line {}, which is not shown", f.line));
    }
    let most = |of: &dyn Fn(&Frame) -> usize| frames.iter().map(of).max().unwrap_or(0);
    let top = |line: usize| 50 + rows[line - 1] * ROW;
    let widest = (1..=source.len()).filter(|l| shown(*l)).map(|l| source[l - 1].chars().count()).max().unwrap_or(0);
    let side = LEFT as f32 + widest as f32 * CHAR + 24.0;
    let width = side + SIDE as f32;
    // the right column: each part at one height in every frame
    let mut parts = Vec::new();
    let mut right = 46;
    for (part, title) in PARTS {
        let rows = most(&|f| f.rows.iter().filter(|r| r.part == part).count());
        if rows > 0 {
            parts.push((part, title, right));
            right += 20 + rows * ROW;
        }
    }
    let code_end = top(source.len()) + ROW + 4;
    let body = right.max(code_end);
    let inputs = most(&|f| f.input.len());
    let (input_top, graph_top) = (body + 8, body + if inputs > 0 { 40 + inputs * ROW } else { 8 });
    let height = graph_top + if frames.iter().any(|f| !f.nodes.is_empty()) { 128 } else { 12 };
    let place = |f: &Frame| {
        let text = f.lines.get(&f.line).unwrap_or(&source[f.line - 1]).chars().count();
        let (a, b) = f.cols.unwrap_or((1, text));
        let (x, w) = (LEFT as f32 + (a as f32 - 1.0) * CHAR - 3.0, (b + 1 - a) as f32 * CHAR + 6.0);
        format!("transform:translate({x}px,{}px);width:{w}px", top(f.line))
    };
    let share = 100.0 / n as f32;
    let mut glide = String::new();
    for (i, f) in frames.iter().enumerate() {
        let (from, to) = (i as f32 * share, (i as f32 + 0.9) * share);
        let _ = write!(glide, "{from:.2}%,{to:.2}%{{{}}}", place(f)); // not prose
    }
    let _ = write!(glide, "100%{{{}}}", place(&frames[0])); // not prose
    let mut out = format!(
        "<svg class=\"film\" id=\"film-{name}\" data-hold=\"{HOLD}\" viewBox=\"0 0 {width} {height}\" \
         xmlns=\"http://www.w3.org/2000/svg\" role=\"img\" aria-label=\"{alt}\">\n<style>\n\
         .film{{--f-bg:#fff;--f-fg:#1f2328;--f-soft:#6e7781;--f-line:#d0d7de;--f-cs:#0550ae;--f-new:#3b82f6;--f-open:#ea7a1a}}\n\
         @media(prefers-color-scheme:dark){{.film{{--f-bg:#0d1117;--f-fg:#e6edf3;--f-soft:#8b949e;--f-line:#30363d;--f-cs:#79c0ff}}}}\n\
         .film .fm-bg{{fill:var(--f-bg);stroke:var(--f-line)}}.film .fm-rule{{stroke:var(--f-line)}}.film text{{fill:var(--f-fg);font:13px system-ui,sans-serif}}.film .fm-m{{font-family:ui-monospace,SFMono-Regular,Menlo,Consolas,monospace;font-size:12.5px}}\n\
         .film .fm-cs{{fill:var(--f-cs)}}.film .fm-no,.film .fm-h,.film .fm-st{{fill:var(--f-soft);font-size:11px}}.film .fm-st{{text-anchor:middle}}.film .fm-b{{fill:var(--f-fg);font-weight:700}}.film .fm-dim{{fill:var(--f-bg);opacity:.5}}\n\
         .film :is(.fm-row,.fm-node,.fm-chip){{--k:var(--f-soft);fill:var(--k);fill-opacity:.1}}.film .fm-node,.film .fm-chip{{stroke:var(--f-line)}}.film .fm-new{{--k:var(--f-new);fill-opacity:.28}}.film .fm-open{{--k:var(--f-open);fill-opacity:.18}}.film .fm-open.fm-new{{fill-opacity:.36}}.film :is(.fm-node,.fm-chip):is(.fm-new,.fm-open){{stroke:var(--k)}}.film .fm-on{{fill:var(--f-fg)}}.film .fm-lid{{fill:var(--f-bg)}}\n\
         .film .fm-bar{{fill:var(--f-soft)}}.film .fm-bar.fm-new,.film .fm-run{{fill:var(--f-new);fill-opacity:1}}.film .fm-bar.fm-open{{fill:var(--f-open);fill-opacity:1}}.film .fm-at{{fill:var(--f-new);fill-opacity:.2;stroke:var(--f-new)}}\n\
         .film .fm-edge{{fill:none;stroke:var(--f-soft);stroke-width:1.2}}.film .fm-fresh{{stroke:var(--f-new);stroke-width:2}}.film .fm-if{{stroke-dasharray:4 3}}.film marker path{{fill:var(--f-soft)}}\n\
         .film .fm-f{{opacity:0;animation:film-{name} {total}s steps(1) infinite;animation-delay:calc(var(--i)*{HOLD}s)}}\n\
         #film-{name} .fm-at{{animation:glide-{name} {total}s ease-in-out infinite}}#film-{name} .fm-run{{transform-origin:0 0;animation:run-{name} {total}s linear infinite}}\n\
         @keyframes film-{name}{{0%{{opacity:1}}{share:.3}%,100%{{opacity:0}}}}\n\
         @keyframes glide-{name}{{{glide}}}\n\
         @keyframes run-{name}{{from{{transform:scaleX(0)}}}}\n\
         @media(prefers-reduced-motion:reduce){{.film .fm-f,#film-{name} .fm-at,#film-{name} .fm-run{{animation:none}}.film .fm-f:last-of-type{{opacity:1}}}}\n\
         </style>\n<defs><marker id=\"tip-{name}\" viewBox=\"0 0 8 8\" refX=\"7\" refY=\"4\" markerWidth=\"8\" markerHeight=\"8\" markerUnits=\"userSpaceOnUse\" orient=\"auto\"><path d=\"M0 0 8 4 0 8z\"/></marker></defs>\n\
         <rect class=\"fm-bg\" x=\".5\" y=\".5\" width=\"{w}\" height=\"{h}\" rx=\"8\"/>\n\
         <rect class=\"fm-at\" height=\"{ROW}\" rx=\"4\" style=\"{first}\"/>\n",
        alt = esc(&alt),
        w = width - 1.0,
        h = height - 1,
        first = place(&frames[n - 1]),
    );
    let title = |y: usize, x: f32, part: &str, text: &str| {
        format!("<text class=\"fm-h\" x=\"{x}\" y=\"{y}\"><tspan class=\"fm-b\">{part}</tspan> {text}</text>\n")
    };
    let rule = |y: usize| format!("<path class=\"fm-rule\" d=\"M12 {y}H{}\"/>\n", width - 12.0);
    let chip = (width - 24.0) / STAGES.len() as f32;
    let stage = |i: usize, lit: bool| {
        let (x, on) = (12.0 + i as f32 * chip, if lit { (" fm-new", " fm-on") } else { ("", "") });
        format!(
            "<rect class=\"fm-lid\" x=\"{a}\" y=\"12\" width=\"{w}\" height=\"22\"/><rect class=\"fm-chip{}\" x=\"{a}\" y=\"12\" width=\"{w}\" height=\"22\" rx=\"5\"/><text class=\"fm-st{}\" x=\"{}\" y=\"27\">{} {}</text>\n",
            on.0,
            on.1,
            x + chip / 2.0,
            i + 1,
            STAGES[i],
            a = x + 1.5,
            w = chip - 3.0
        ) // not prose
    };
    out.extend((0..STAGES.len()).map(|i| stage(i, false)));
    let _ = writeln!(out, "<path class=\"fm-rule\" d=\"M{x} 46V{}\"/>", body, x = side - 6.0); // not prose
    for (part, text, y) in &parts {
        out += &title(y + 12, side + 8.0, part, text);
    }
    if inputs > 0 {
        out += &rule(input_top - 4);
        out += &title(input_top + 14, 16.0, "W", "input");
    }
    if frames.iter().any(|f| !f.nodes.is_empty()) {
        out += &rule(graph_top - 4);
        out += &title(graph_top + 14, 16.0, "G", "graph");
    }
    let changed = |l: usize| frames.iter().any(|f| f.lines.contains_key(&l));
    for (i, text) in source.iter().enumerate() {
        let l = i + 1;
        if shown(l) {
            let _ =
                writeln!(out, "<text class=\"fm-no\" x=\"28\" y=\"{}\" text-anchor=\"end\">{l}</text>", top(l) + 14); // not prose
            if !changed(l) {
                let _ = writeln!(out, "{}", code(LEFT as f32, top(l) + 14, text));
            }
        } else if l == 1 || shown(l - 1) {
            let _ = writeln!(out, "<text class=\"fm-no\" x=\"{LEFT}\" y=\"{}\">⋯</text>", top(l) + 14); // not prose
        }
    }
    for (i, f) in frames.iter().enumerate() {
        let _ = write!(out, "<g class=\"fm-f\" style=\"--i:{i}\" data-at=\"{}\">", place(f)); // not prose
        out.extend(f.stages.iter().filter(|s| (1..=STAGES.len()).contains(*s)).map(|s| stage(s - 1, true)));
        for (l, kind) in f.marks.iter().filter(|m| shown(*m.0)) {
            let _ = write!(
                out,
                "<rect class=\"fm-bar fm-{kind}\" x=\"6\" y=\"{}\" width=\"4\" height=\"{ROW}\"/>",
                top(*l)
            ); // not prose
        }
        for l in (1..=source.len()).filter(|l| changed(*l)) {
            out += &code(LEFT as f32, top(l) + 14, f.lines.get(&l).unwrap_or(&source[l - 1]));
        }
        for (y, h) in [(48, top(f.line) - 48), (top(f.line) + ROW, code_end - top(f.line) - ROW)] {
            let _ = write!(out, "<rect class=\"fm-dim\" x=\"12\" y=\"{y}\" width=\"{}\" height=\"{h}\"/>", side - 24.0); // not prose
        }
        for (part, _, y) in &parts {
            for (k, r) in f.rows.iter().filter(|r| r.part == *part).enumerate() {
                let y = y + 18 + k * ROW;
                let _ = write!(
                    out,
                    "<rect class=\"fm-row{}\" x=\"{}\" y=\"{y}\" width=\"{}\" height=\"{}\" rx=\"4\"/>",
                    tint(r.new, r.open),
                    side + 8.0,
                    SIDE - 24,
                    ROW - 3
                ); // not prose
                let names = r.name.chars().count() as f32 * CHAR;
                let room = ((SIDE as f32 - 36.0 - names) / CHAR) as usize - 2;
                out += &code(side + 14.0, y + 13, &r.name);
                out += &code(side + 14.0 + names + 2.0 * CHAR, y + 13, &cut(&r.value, room));
            }
        }
        if !f.step.is_empty() {
            let _ =
                write!(out, "<text class=\"fm-no\" x=\"64\" y=\"{}\">at step {}</text>", input_top + 14, esc(&f.step)); // not prose
        }
        for (k, text) in f.input.iter().enumerate() {
            let y = input_top + 20 + k * ROW;
            if k + 1 == f.input.len() {
                let w = width - 32.0;
                let _ = write!(
                    out,
                    "<rect class=\"fm-row fm-new\" x=\"16\" y=\"{y}\" width=\"{w}\" height=\"{}\" rx=\"4\"/>",
                    ROW - 3
                ); // not prose
            }
            out += &code(22.0, y + 13, if k == 0 { " " } else { "⇒" });
            out += &code(22.0 + 2.0 * CHAR, y + 13, &cut(text, ((width - 64.0) / CHAR) as usize));
        }
        out += &graph(f, graph_top + 24, name);
        out += "</g>\n";
    }
    let bar = format!("x=\"16\" y=\"{}\" width=\"{}\" height=\"3\"", height - 7, width - 32.0);
    let _ = write!(
        out,
        "<g class=\"fm-prog\"><svg {bar}><rect class=\"fm-run\" width=\"100%\" height=\"3\"/></svg></g>\n</svg>\n"
    ); // not prose
    Ok(out)
}

#[cfg(test)]
mod tests {
    /// A frame starts from what the frames before it left, so a film says only what changes. The input and the step
    /// belong to one frame alone. A pick's escapes are undone, else `\x` would stand there as `#92;x`.
    #[test]
    fn a_frame_keeps_the_state_and_drops_the_input() {
        let film = "source doc/src/wiki/how/size.tex\nalt a\nframe 1:1-4 3\nstep 7\nset E #92;x | 1\nset M a | b\nin a\nto b\n\
                    frame 2 4,6\nset E y | 2 | open\nset M c | d\nframe 3 8\ndrop E y\n";
        let frames = super::parse(film).expect("a film").frames;
        let rows = |i: usize| frames[i].rows.iter().map(|r| (r.name.as_str(), r.new)).collect::<Vec<_>>();
        assert_eq!(
            rows(1),
            [("\\x", false), ("c", true), ("y", true)],
            "one list is typeset, the store keeps its rows"
        );
        assert_eq!(rows(2), [("\\x", false), ("c", false)]);
        assert_eq!((frames[0].input.len(), frames[1].input.len(), frames[1].step.as_str()), (2, 0, ""));
        let svg = super::svg(film, "t").expect("a picture");
        assert_eq!(svg.matches("<g class=\"fm-f\"").count(), 3);
        assert!(svg.contains("glide-t") && svg.contains("prefers-reduced-motion"));
        assert!(super::parse("source doc/src/wiki/how/size.tex\nstep 1\n").is_err(), "no frame yet");
        assert!(super::parse(&film.replace("set E y", "set Q y")).is_err(), "no such part");
    }

    /// The page that inlines a film styles names like `.cs` and `.open` itself, and squeezed its commands that way. Only
    /// `fm-` classes are the film's own.
    #[test]
    fn a_film_takes_no_class_of_the_page() {
        let film = "source doc/src/wiki/how/size.tex\nalt a\nshow 1 4-5\nframe 4 3,5\nmark 1-5 old\n\
                    set E \\x | 1 | open\nin t\ndef a 4 \\x\nuse b 5 | open\nedge b a if\nedge a b\n";
        let svg = super::svg(film, "t").expect("a picture");
        let classes = regex::Regex::new(r#" class="([^"]*)""#).expect("valid regex");
        for c in classes.captures_iter(&svg).flat_map(|c| c.get(1).expect("a group").as_str().split(' ')) {
            assert!(c == "film" || c.starts_with("fm-"), "{c}");
        }
        assert_eq!(svg.matches('⋯').count(), 2, "a gap is one row");
        assert!(super::svg(&film.replace("frame 4", "frame 2"), "t").is_err(), "a frame points at a shown line");
    }
}
