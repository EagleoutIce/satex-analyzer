//! A film: a source's run step by step as one SVG that moves by CSS alone, so GitHub shows it as an image
//! and the site, which inlines it, can stop and step it (site.ts, `films`). It shows the architecture's parts
//! (map.rs) at their places: stages, the path's state (I, S, G, C, M) and the uses U.
//!
//! A `.film` template, after its `{{pick: …}}` are filled in from satex's output:
//!
//! ```text
//! source FILE             the text above the frames
//! alt TEXT                what a reader who sees no picture is told
//! show 4 10-11            only these lines, each gap one row
//! play                    the site plays it when it comes into view
//! key N                   the frame (counted from 1, inner ones not) the still film shows, the last one without this line
//! frame LINE[:FROM-TO] STAGE[,STAGE]   the next step: the line or columns it reads, the stages at work
//! inner LINE[:FROM-TO] STAGE[,STAGE]   a step inside the one before, in the code of the kernel or a class: passed over
//!                         until the reader steps inside
//! step N                  its number in `satex trace`
//! from FILE:LINE          where the code it runs stands
//! in TEXT                 the input it finds
//! to TEXT                 what that becomes; several follow each other
//! set PART NAME | VALUE [| open]       a row of S, G, C, M or K from here on; M holds one
//! drop PART NAME          takes the row away
//! def ID TEXT             a definition in the graph from here on
//! use ID TEXT [| open]    a use or a test, the row below
//! edge FROM TO [if]       dashed where a test decides
//! line LINE TEXT          the line reads TEXT from here on
//! mark FROM-TO KIND       a bar beside these lines: old, new or open
//! why STAGE TEXT          why the step needs this stage
//! cells                   the step's line as tokens, each over its category code
//! cs NAME … @ L:C         a line of `satex query tokens` (`{{run(999): …}}`): what the mouth made of the source
//! ```
//!
//! Every part says what it is in `data-` attributes, which the site shows as a card (site.ts, `films`).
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
/// The stages as the architecture numbers them: the name, the heading that tells more, what the stage does.
const STAGES: [(&str, &str, &str); 12] = [
    (
        "characters",
        "1-characters-and-category-codes",
        "Reads the file's characters, each with the category code it has now.",
    ),
    ("tokens", "2-tokens", "Makes tokens of the characters: control sequences, and single characters with their code."),
    ("expansion", "3-macro-expansion", "Puts a macro's body in the place of its call, with the arguments filled in."),
    ("execution", "4-commands-that-change-state", "Carries out a command that changes the state."),
    (
        "both arms",
        "5-both-arms-of-an-undecided-conditional",
        "Follows both arms of a test it cannot decide and joins their states at \\fi.",
    ),
    ("unknowns", "6-unknown-values", "Keeps a value the text does not give as the set or range it lies in."),
    ("loops", "7-loops-and-recursion", "Repeats a loop and joins its passes until one changes nothing."),
    ("typeset", "8-typesetting", "Builds lines and pages from characters and boxes."),
    ("files", "9-files-and-repeated-runs", "Reads files, and writes those the next round reads."),
    ("graph", "10-the-graph-of-definitions-and-uses", "Links each use to the definitions it can read."),
    ("results", "11-results-read-off-the-run", "Reads lints, queries and editor answers off the record."),
    ("effects", "12-caches-and-the-run-after-an-edit", "Uses kept effects again instead of running the code."),
];
/// The parts of a path's state in the right column, what the last run left, then input and uses: the letter, the
/// title, what it is, the heading that tells more.
const PARTS: [(&str, &str, &str, &str); 7] = [
    ("S", "store", "What each name, register and character code stands for.", "4-commands-that-change-state"),
    ("G", "groups", "Each end of a group puts the values from before it back.", "groups"),
    (
        "C",
        "conditionals",
        "The tests SaTeX cannot decide, and the arm this path took.",
        "5-both-arms-of-an-undecided-conditional",
    ),
    ("M", "mode", "The mode, and the text built so far.", "8-typesetting"),
    ("K", "kept", "What the run after an edit takes over from the last run.", "12-caches-and-the-run-after-an-edit"),
    (
        "I",
        "input",
        "What is read next, and where. An expansion puts the body in front of it.",
        "1-characters-and-category-codes",
    ),
    (
        "U",
        "uses",
        "Square: a definition. Round: what reads it. Dashed: runs only if the test says so. Orange: undecided.",
        "10-the-graph-of-definitions-and-uses",
    ),
];
/// The category codes (The TeXbook, chapter 7).
const CODES: [&str; 16] = [
    "escape character",
    "begins a group",
    "ends a group",
    "math shift",
    "alignment tab",
    "end of line",
    "parameter",
    "superscript",
    "subscript",
    "ignored",
    "space",
    "letter",
    "other character",
    "active character",
    "comment",
    "invalid",
];

#[derive(Clone)]
struct Row {
    part: String,
    name: String,
    value: String,
    open: bool,
    new: bool,
    /// The line that set it.
    line: usize,
}

#[derive(Clone)]
struct Node {
    id: String,
    line: String,
    name: String,
    /// The frame that drew it.
    at: usize,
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
    inner: bool,
    from: String,
    input: Vec<String>,
    why: BTreeMap<usize, String>,
    cells: bool,
    marks: BTreeMap<usize, String>,
    lines: BTreeMap<usize, String>,
    rows: Vec<Row>,
    nodes: Vec<Node>,
    /// From, to, whether a test decides, and whether this frame drew it.
    edges: Vec<(usize, usize, bool, bool)>,
}

/// A token of the source: its first column, its text, its category code unless it is a control sequence.
struct Token {
    line: usize,
    col: usize,
    text: String,
    code: Option<usize>,
}

struct Film {
    /// The source's file name, which each step shows with its line.
    file: String,
    source: Vec<String>,
    play: bool,
    alt: String,
    /// The lines shown, none for all.
    show: Vec<usize>,
    /// The frame that matters most, from 0.
    key: Option<usize>,
    frames: Vec<Frame>,
    tokens: Vec<Token>,
}

use crate::esc_attr as esc;

/// What the site's card of an element says: its title, what it is, what it does in this step, the heading with more.
fn card(title: &str, what: &str, here: &str, to: &str) -> String {
    let here = if here.is_empty() { String::new() } else { format!(" data-here=\"{}\"", esc(here)) };
    format!("data-say=\"{}\" data-what=\"{}\"{here} data-to=\"{to}\"", esc(title), esc(what))
}

/// Monospace text held to the grid whatever font the reader has.
fn code(x: f32, y: usize, text: &str) -> String {
    let n = text.chars().count();
    if n == 0 {
        return String::new();
    }
    // a command, and a choice between texts (`{even|odd}`) or text not known (`…`, `??`)
    static MARKS: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"(?P<cs>\\(?:[A-Za-z@]+|.))|\{[^{}\\|]*(?:\|[^{}\\|]*)+\}|\?\?").expect("valid regex")
    });
    let body = MARKS.replace_all(text, |c: &regex::Captures| {
        format!("\u{1}{}\u{2}{}\u{3}", if c.name("cs").is_some() { "cs" } else { "alt" }, &c[0])
    });
    let body = esc(&body).replace('\u{1}', "<tspan class=\"fm-").replace('\u{2}', "\">").replace('\u{3}', "</tspan>");
    let width = n as f32 * CHAR;
    format!("<text class=\"fm-m\" x=\"{x}\" y=\"{y}\" textLength=\"{width}\">{body}</text>")
}

/// `svg` with each part that stands in it more than twice written once and used from there. The frames share most of
/// what they show, so this is over half of a film. Coordinates keep two decimals. A browser matches a used part's
/// styles inside the part alone, so each brings its own ancestor, `fm-p`, for the film's rules.
fn shared(svg: &str, name: &str) -> String {
    static PART: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r#"(?s)<g data-say=.*?</g>|<rect data-say=[^>]*/>|<text class="fm-m".*?</text>"#)
            .expect("valid regex")
    });
    static LONG: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r#"([" MHVLC,]-?\d+\.\d{3,})(["\sMHVLCz,])"#).expect("valid regex")
    });
    let short = |c: &regex::Captures| {
        let (sign, number) = c[1].split_at(1);
        format!("{sign}{}{}", (number.parse::<f64>().unwrap_or(0.0) * 100.0).round() / 100.0, &c[2])
    };
    let (style, body) = svg.split_at(svg.find("<rect class=\"fm-bg\"").unwrap_or(0));
    // twice: the end of one number is the start of the next
    let body = LONG.replace_all(&LONG.replace_all(body, short), short).into_owned();
    let mut count: std::collections::HashMap<&str, usize> = Default::default();
    PART.find_iter(&body).for_each(|m| *count.entry(m.as_str()).or_default() += 1);
    // short, as a film names parts thousands of times: `ps1-7` of `steps-s1-tikz-ref`. A page holds several films.
    let short = name.trim_start_matches("steps-").trim_start_matches("how-").split('-').next().unwrap_or(name);
    let mut ids: std::collections::HashMap<String, usize> = Default::default();
    let mut parts = String::new();
    let uses = PART.replace_all(&body, |c: &regex::Captures| {
        let part = c.get(0).expect("the match").as_str();
        if count[part] < 3 {
            return part.to_string();
        }
        let new = ids.len();
        let id = *ids.entry(part.to_string()).or_insert_with(|| {
            let _ = write!(parts, "<g id=\"p{short}-{new}\" class=\"fm-p\">{part}</g>"); // not prose
            new
        });
        format!("<use href=\"#p{short}-{id}\"/>")
    });
    format!("{}{parts}</defs>\n{uses}", style.trim_end().trim_end_matches("</defs>"))
}

fn parse(template: &str) -> Result<Film, String> {
    let coded = regex::Regex::new(r"#(\d+);").expect("valid regex");
    let token = regex::Regex::new(r"^(?:cs|char)  ?(.*?)(?: cat (\d+) *)?@ (\d+):(\d+)$").expect("valid regex");
    let (mut source, mut alt, mut show, mut frames) = (Vec::new(), String::new(), Vec::new(), Vec::<Frame>::new());
    let (mut key, mut file, mut play) = (None, String::new(), false);
    let mut tokens: Vec<Token> = Vec::new();
    let range = |t: &str| t.split_once('-').and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?)));
    for line in template.lines().filter(|l| !l.trim().is_empty()) {
        // a pick comes escaped for Mermaid
        let line = coded.replace_all(line, |c: &regex::Captures| {
            c[1].parse().ok().and_then(char::from_u32).map(String::from).unwrap_or_default()
        });
        let bad = || format!("film: bad line `{line}`");
        if line.starts_with("```") || line.starts_with("$ ") || line.starts_with("kind ") {
            continue;
        }
        if let Some(c) = token.captures(&line) {
            let (code, name) = (c.get(2).and_then(|m| m.as_str().parse().ok()), c[1].trim());
            let (line, col) = (c[3].parse().map_err(|_| bad())?, c[4].parse().map_err(|_| bad())?);
            match tokens.last_mut() {
                // letters in a row are one word to the reader
                Some(t)
                    if code == Some(11)
                        && t.code == code
                        && t.line == line
                        && t.col + t.text.chars().count() == col =>
                {
                    t.text += name
                }
                _ => {
                    tokens.push(Token { line, col, text: if name.is_empty() { " ".into() } else { name.into() }, code })
                }
            }
            continue;
        }
        let (word, rest) = line.split_once(' ').unwrap_or((&line, ""));
        match word {
            "source" => {
                let text = fs::read_to_string(rest).map_err(|e| format!("{rest}: {e}"))?;
                source = text.lines().map(str::to_string).collect();
                file = rest.rsplit('/').next().unwrap_or(rest).to_string();
                continue;
            }
            "play" => {
                play = true;
                continue;
            }
            "alt" => {
                alt = rest.to_string();
                continue;
            }
            "key" => {
                key = Some(rest.trim().parse::<usize>().ok().filter(|k| *k > 0).ok_or_else(bad)? - 1);
                continue;
            }
            "show" => {
                for w in rest.split(' ') {
                    let (a, b) = range(w).or_else(|| w.parse().ok().map(|l| (l, l))).ok_or_else(bad)?;
                    show.extend(a..=b);
                }
                continue;
            }
            "frame" | "inner" => {
                let (at, stages) = rest.split_once(' ').ok_or_else(bad)?;
                let (at, cols) = at.split_once(':').map_or((at, None), |(l, c)| (l, range(c)));
                let mut f = frames.last().cloned().unwrap_or_default();
                (f.line, f.cols) = (at.parse().map_err(|_| bad())?, cols);
                f.stages = stages.split(',').map(|s| s.parse().map_err(|_| bad())).collect::<Result<_, _>>()?;
                f.step.clear();
                f.from.clear();
                f.inner = word == "inner";
                f.input.clear();
                f.why.clear();
                f.cells = false;
                f.rows.iter_mut().for_each(|r| r.new = false);
                f.nodes.iter_mut().for_each(|n| n.new = false);
                f.edges.iter_mut().for_each(|e| e.3 = false);
                frames.push(f);
                continue;
            }
            _ => {}
        }
        let drawn = frames.len();
        let f = frames.last_mut().ok_or_else(bad)?;
        let (bare, open) = rest.strip_suffix(" | open").map_or((rest, false), |r| (r, true));
        match word {
            "step" => f.step = rest.to_string(),
            "from" => f.from = rest.to_string(),
            "in" => f.input = vec![rest.to_string()],
            "to" => f.input.push(rest.to_string()),
            "cells" => f.cells = true,
            "why" => {
                let (stage, text) = rest.split_once(' ').ok_or_else(bad)?;
                let stage = stage.parse().ok().filter(|s| f.stages.contains(s)).ok_or_else(bad)?;
                f.why.insert(stage, text.to_string());
            }
            "set" => {
                let (part, row) = bare.split_once(' ').ok_or_else(bad)?;
                let (name, value) = row.split_once(" | ").unwrap_or((row, ""));
                if !PARTS.iter().any(|p| p.0 == part) {
                    return Err(bad());
                }
                let row =
                    Row { part: part.into(), name: name.into(), value: value.into(), open, new: true, line: f.line };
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
                let [id, line, name] = bare.splitn(3, ' ').collect::<Vec<_>>()[..] else { return Err(bad()) };
                let (id, line, name) = (id.into(), line.into(), name.into());
                f.nodes.push(Node { id, line, name, at: drawn - 1, use_: word == "use", open, new: true });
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
    // every step shows its line as the mouth reads it, where the film has the tokens
    for f in &mut frames {
        f.cells |= tokens.iter().any(|t| t.line == f.line);
    }
    if source.is_empty() || frames.is_empty() {
        Err("film: no source or no frame".into())
    } else {
        if key.is_some_and(|k| k >= frames.iter().filter(|f| !f.inner).count()) {
            return Err("film: key past the last frame".into());
        }
        Ok(Film { file, source, play, alt, show, key, frames, tokens })
    }
}

/// Places in the graph, the same in every frame: left edge, width and row of each vertex, and the edges that lead back.
struct Layout {
    at: Vec<(f32, f32, usize)>,
    back: Vec<bool>,
    /// Edges that pass a row by: they go around it.
    around: Vec<bool>,
    rows: usize,
    width: f32,
}

/// The height from one row of the graph to the next.
const STEP: f32 = 50.0;

/// The finished graph top down: each vertex below all it depends on, connected vertices side by side,
/// so no edge crosses a foreign one. Those without an edge come last, stacked.
fn layout(f: &Frame) -> Layout {
    let n = f.nodes.len();
    let (mut row, mut group, mut ahead, mut back) =
        (vec![0; n], (0..n).collect::<Vec<_>>(), Vec::<(usize, usize)>::new(), Vec::new());
    for &(a, b, ..) in &f.edges {
        let (mut seen, mut next) = (vec![b], 0);
        while next < seen.len() {
            let from = seen[next];
            let more: Vec<usize> = ahead.iter().filter(|e| e.0 == from && !seen.contains(&e.1)).map(|e| e.1).collect();
            seen.extend(more);
            next += 1;
        }
        back.push(seen.contains(&a));
        if !seen.contains(&a) {
            ahead.push((a, b));
        }
        let (keep, drop) = (group[a].min(group[b]), group[a].max(group[b]));
        group.iter_mut().filter(|g| **g == drop).for_each(|g| *g = keep);
    }
    for _ in 0..n {
        ahead.iter().for_each(|&(a, b)| row[b] = row[b].max(row[a] + 1));
    }
    let rows = row.iter().max().map_or(0, |r| r + 1);
    let alone = |i: &usize| !f.edges.iter().any(|e| e.0 == *i || e.1 == *i);
    let lone: Vec<usize> = (0..n).filter(alone).collect();
    let mut groups: Vec<Vec<usize>> = (0..n)
        .map(|g| (0..n).filter(|i| group[*i] == g && !alone(i)).collect())
        .filter(|g: &Vec<_>| !g.is_empty())
        .collect();
    for some in lone.chunks(rows.max(1)) {
        some.iter().enumerate().for_each(|(r, i)| row[*i] = r);
        groups.push(some.to_vec());
    }
    let wide =
        |i: usize| (f.nodes[i].line.len() as f32).mul_add(7.0, f.nodes[i].name.chars().count() as f32 * CHAR + 22.0);
    let around: Vec<bool> = f.edges.iter().map(|&(a, b, ..)| row[b] > row[a] + 1).collect();
    let (mut at, mut x) = (vec![(0.0, 0.0, 0); n], 16.0);
    let row = &row;
    for g in &groups {
        let line = |r: usize| g.iter().copied().filter(move |i| row[*i] == r);
        let long = |r: usize| line(r).map(|i| wide(i) + 14.0).sum::<f32>() - 14.0;
        let most = (0..rows).map(long).fold(0.0, f32::max);
        let bows = |which: &[bool]| f.edges.iter().zip(which).any(|(e, b)| *b && g.contains(&e.0));
        x += if bows(&around) { 26.0 } else { 0.0 };
        for r in 0..rows {
            let mut left = x + (most - long(r)) / 2.0;
            for i in line(r) {
                at[i] = (left, wide(i), r);
                left += wide(i) + 14.0;
            }
        }
        x += most + if bows(&back) { 52.0 } else { 26.0 };
    }
    Layout { at, back, around, rows, width: x }
}

/// The graph of a frame from `y`, and what each vertex says of itself.
fn graph(f: &Frame, y: f32, name: &str, places: &Layout) -> String {
    let mut out = String::new();
    let at = |i: usize| (places.at[i].0, places.at[i].1, y + places.at[i].2 as f32 * STEP);
    for (e, &(a, b, decides, new)) in f.edges.iter().enumerate() {
        let ((ax, aw, ay), (bx, bw, by)) = (at(a), at(b));
        let side = |x1: f32, x2: f32, far: f32| {
            let end = x2 + (far - x2).signum() * 2.0;
            format!("M{x1} {}C{far} {},{far} {},{end} {}", ay + 11.0, ay + 11.0, by + 11.0, by + 11.0)
        };
        let path = if places.back[e] {
            side(ax + aw, bx + bw, (ax + aw).max(bx + bw) + 24.0)
        } else if places.around[e] {
            side(ax, bx, ax.min(bx) - 24.0)
        } else {
            let (x1, x2, y1, y2) = (ax + aw / 2.0, bx + bw / 2.0, ay + 22.0, by - 2.0);
            format!("M{x1} {y1}C{x1} {},{x2} {},{x2} {y2}", y1 + 16.0, y2 - 16.0)
        };
        let (dash, fresh, tip) =
            (if decides { " fm-if" } else { "" }, if new { " fm-fresh" } else { "" }, if new { "new" } else { "tip" });
        let _ = write!(
            out,
            "<path class=\"fm-edge{dash}{fresh}\" data-ends=\"{a} {b}\" d=\"{path}\" marker-end=\"url(#{tip}-{name})\"/>"
        ); // not prose
    }
    for (i, n) in f.nodes.iter().enumerate() {
        let (x, w, top) = at(i);
        let tell = |j: usize| format!("{} in line {}", f.nodes[j].name, f.nodes[j].line);
        let says = f.edges.iter().filter_map(|&(a, b, decides, _)| match (a == i, b == i, decides) {
            (_, true, true) => Some(format!("Runs only if {} says so.", tell(a))),
            (_, true, false) => Some(format!("Reads {}.", tell(a))),
            (true, _, true) => Some(format!("Decides {}.", tell(b))),
            (true, _, false) => Some(format!("Read by {}.", tell(b))),
            _ => None,
        });
        let says: Vec<String> = says.collect();
        let what = match (n.use_, n.open) {
            (false, _) => "Defined",
            (true, true) if n.name.starts_with("\\if") => "Undecided test",
            (true, true) => "Has no definition to read. Used",
            (true, false) => "Used",
        };
        let card = card(&n.name, &format!("{what} in line {}.", n.line), &says.join(" "), STAGES[9].1);
        let _ = write!(
            out,
            "<g class=\"fm-vertex\" data-node=\"{i}\" data-at=\"{}\" {card}><rect class=\"fm-node{}\" x=\"{x}\" y=\"{top}\" width=\"{w}\" height=\"22\" rx=\"{}\"/><text class=\"fm-no\" x=\"{}\" y=\"{}\">{}</text>",
            n.at,
            tint(n.new, n.open),
            if n.use_ { 11 } else { 4 },
            x + 8.0,
            top + 15.0,
            n.line
        ); // not prose
        out += &code(x + 14.0 + n.line.len() as f32 * 7.0, top as usize + 15, &n.name);
        out += "</g>";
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
    let Film { file, source, play, alt, show, key, frames, tokens } = parse(template)?;
    let n = frames.len();
    let key = key.and_then(|k| (0..n).filter(|&i| !frames[i].inner).nth(k)).unwrap_or(n - 1);
    // the steps inside another wait for the reader
    let main = frames.iter().filter(|f| !f.inner).count();
    let total = main as f32 * HOLD;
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
    let head = if n > 1 { 50 } else { 14 };
    let top = |line: usize| head + rows[line - 1] * ROW;
    let widest = (1..=source.len()).filter(|l| shown(*l)).map(|l| source[l - 1].chars().count()).max().unwrap_or(0);
    let side = LEFT as f32 + widest as f32 * CHAR + 24.0;
    let places = layout(&frames[n - 1]);
    let state = frames.iter().any(|f| !f.rows.is_empty());
    let cell = |t: &Token| t.text.chars().count() as f32 * CHAR + 10.0;
    let cells = |f: &Frame| {
        let line = tokens.iter().filter(|t| f.cells && t.line == f.line);
        44.0 + line.map(|t| cell(t) + 5.0).sum::<f32>()
    };
    let cells = frames.iter().map(cells).fold(0.0, f32::max);
    // the stages need room for their names
    let least = if n > 1 { 900.0 } else { 0.0 };
    let width = (side + if state { SIDE as f32 } else { 0.0 }).max(places.width).max(cells).max(least);
    // the right column: each part at one height in every frame
    let mut parts = Vec::new();
    let mut right = head - 4;
    for (i, (part, ..)) in PARTS.iter().enumerate() {
        let rows = most(&|f| f.rows.iter().filter(|r| r.part == *part).count());
        if rows > 0 {
            parts.push((*part, i, right));
            right += 20 + rows * ROW;
        }
    }
    let code_end = top(source.len()) + ROW + 4;
    let body = right.max(code_end);
    let inputs = most(&|f| f.input.len() + if f.cells { 2 } else { 0 });
    let (input_top, graph_top) = (body + 8, body + if inputs > 0 { 40 + inputs * ROW } else { 8 });
    let height = graph_top + if places.rows > 0 { 24 + places.rows * STEP as usize } else { 12 };
    let pointer = |f: &Frame| {
        let text = f.lines.get(&f.line).unwrap_or(&source[f.line - 1]).chars().count();
        let (a, b) = f.cols.unwrap_or((1, text));
        let (x, w) = (LEFT as f32 + (a as f32 - 1.0) * CHAR - 3.0, (b + 1 - a) as f32 * CHAR + 6.0);
        format!("<rect class=\"fm-at\" x=\"{x}\" y=\"{}\" width=\"{w}\" height=\"{ROW}\" rx=\"4\"/>", top(f.line))
    };
    let share = 100.0 / main as f32;
    let marker = |id: &str, class: &str| {
        format!(
            "<marker class=\"{class}\" id=\"{id}-{name}\" viewBox=\"0 0 8 8\" refX=\"7\" refY=\"4\" markerWidth=\"8\" markerHeight=\"8\" markerUnits=\"userSpaceOnUse\" orient=\"auto\"><path d=\"M0 0 8 4 0 8z\"/></marker>"
        )
    };
    let mut out = format!(
        "<svg class=\"film\" id=\"film-{name}\"{play} data-hold=\"{HOLD}\" data-key=\"{key}\" width=\"{width}\" height=\"{height}\" style=\"--w:{width}\" viewBox=\"0 0 {width} {height}\" \
         xmlns=\"http://www.w3.org/2000/svg\" role=\"img\" aria-label=\"{alt}\">\n<style>\n\
         .film{{--f-bg:#fff;--f-fg:#1f2328;--f-soft:#565c69;--f-line:#d0d7de;--f-cs:#0b3d91;--f-data:#0b3d91;--f-new:#0b3d91;--f-open:#7b3a99}}\n\
         @media(prefers-color-scheme:dark){{.film{{--f-bg:#0d1117;--f-fg:#e6edf3;--f-soft:#8b949e;--f-line:#30363d;--f-cs:#8fb3ff;--f-data:#8fb3ff;--f-new:#8fb3ff;--f-open:#d6a2f0}}}}\n\
         :is(.film,.fm-p) .fm-bg{{fill:var(--f-bg);stroke:var(--f-line)}}:is(.film,.fm-p) .fm-rule{{stroke:var(--f-line)}}:is(.film,.fm-p) text{{fill:var(--f-fg);font:13px system-ui,sans-serif}}:is(.film,.fm-p) .fm-m{{font-family:ui-monospace,SFMono-Regular,Menlo,Consolas,monospace;font-size:12.5px;white-space:pre}}\n\
         :is(.film,.fm-p) .fm-cs{{fill:var(--f-cs)}}:is(.film,.fm-p) .fm-where{{font:600 12.5px ui-monospace,SFMono-Regular,Menlo,Consolas,monospace;fill:var(--f-cs)}}:is(.film,.fm-p) .fm-no,:is(.film,.fm-p) .fm-h,:is(.film,.fm-p) .fm-st{{fill:var(--f-soft);font-size:11px}}:is(.film,.fm-p) .fm-st{{text-anchor:middle}}:is(.film,.fm-p) .fm-b{{fill:var(--f-data);font-weight:700}}:is(.film,.fm-p) .fm-alt{{fill:var(--f-open)}}:is(.film,.fm-p) .fm-dim{{fill:var(--f-bg);opacity:.5}}\n\
         :is(.film,.fm-p) :is(.fm-row,.fm-node,.fm-chip){{--k:var(--f-soft);fill:var(--k);fill-opacity:.1}}:is(.film,.fm-p) .fm-node,:is(.film,.fm-p) .fm-chip{{stroke:var(--f-line)}}:is(.film,.fm-p) .fm-new{{--k:var(--f-new);fill-opacity:.28}}:is(.film,.fm-p) .fm-open{{--k:var(--f-open);fill-opacity:.18}}:is(.film,.fm-p) .fm-open.fm-new{{fill-opacity:.36}}:is(.film,.fm-p) .fm-row{{stroke:var(--f-over,none)}}:is(.film,.fm-p) :is(.fm-node,.fm-chip):is(.fm-new,.fm-open){{stroke:var(--k)}}:is(.film,.fm-p) .fm-on{{fill:var(--f-fg)}}:is(.film,.fm-p) .fm-lid{{fill:var(--f-bg)}}\n\
         :is(.film,.fm-p) .fm-bar{{fill:var(--f-soft)}}:is(.film,.fm-p) .fm-bar.fm-new,:is(.film,.fm-p) .fm-run{{fill:var(--f-new);fill-opacity:1}}:is(.film,.fm-p) .fm-bar.fm-open{{fill:var(--f-open);fill-opacity:1}}:is(.film,.fm-p) .fm-at{{fill:var(--f-new);fill-opacity:.2;stroke:var(--f-new)}}\n\
         :is(.film,.fm-p) .fm-edge{{fill:none;stroke:var(--f-soft);stroke-width:1.2}}:is(.film,.fm-p) .fm-fresh{{stroke:var(--f-new);stroke-width:2}}:is(.film,.fm-p) .fm-if{{stroke-dasharray:4 3}}:is(.film,.fm-p) marker path{{fill:var(--f-soft)}}:is(.film,.fm-p) .fm-tip path{{fill:var(--f-new)}}:is(.film,.fm-p) .fm-hit{{fill:transparent}}:is(.film,.fm-p) .fm-code{{text-anchor:middle;font-size:10px;fill:var(--f-soft)}}\n\
         :is(.film,.fm-p) .fm-f{{opacity:{still};animation:film-{name} {total}s steps(1) infinite;animation-delay:calc(var(--i)*{HOLD}s)}}:is(.film,.fm-p) .fm-f:is(.fm-in,:only-of-type){{animation:none}}\n\
         #film-{name} .fm-run{{transform-origin:0 0;animation:run-{name} {total}s linear infinite}}\n\
         @keyframes film-{name}{{0%{{opacity:1}}{share:.3}%,100%{{opacity:0}}}}\n\
         @keyframes run-{name}{{from{{transform:scaleX(0)}}}}\n\
         @media(prefers-reduced-motion:reduce){{:is(.film,.fm-p) .fm-f,#film-{name} .fm-run{{animation:none}}:is(.film,.fm-p) .fm-f[data-key]{{opacity:1}}}}\n\
         </style>\n<defs>{tip}{fresh}</defs>\n\
         <rect class=\"fm-bg\" x=\".5\" y=\".5\" width=\"{w}\" height=\"{h}\" rx=\"8\"/>\n",
        alt = esc(&alt),
        play = if play { " data-play=\"\"" } else { "" },
        w = width - 1.0,
        h = height - 1,
        tip = marker("tip", "fm-old"),
        still = u8::from(n == 1),
        fresh = marker("new", "fm-tip"),
    );
    let title = |y: usize, x: f32, part: usize| {
        let (letter, text, what, to) = PARTS[part];
        format!(
            "<g {}><rect class=\"fm-hit\" x=\"{x}\" y=\"{}\" width=\"110\" height=\"16\"/><text class=\"fm-h\" x=\"{x}\" y=\"{y}\"><tspan class=\"fm-b\">{letter}</tspan> {text}</text></g>\n",
            card(&format!("{letter} {text}"), what, "", to),
            y - 12
        )
    };
    let rule = |y: usize| format!("<path class=\"fm-rule\" d=\"M12 {y}H{}\"/>\n", width - 12.0);
    let chip = (width - 24.0) / STAGES.len() as f32;
    let stage = |i: usize, why: Option<&str>| {
        let (x, on) = (12.0 + i as f32 * chip, if why.is_some() { (" fm-new", " fm-on") } else { ("", "") });
        let (n, (stage, to, what)) = (i + 1, STAGES[i]);
        format!(
            "<g class=\"fm-stage\" data-stage=\"{n}\" {}><rect class=\"fm-lid\" x=\"{a}\" y=\"12\" width=\"{w}\" height=\"22\"/><rect class=\"fm-chip{}\" x=\"{a}\" y=\"12\" width=\"{w}\" height=\"22\" rx=\"5\"/><text class=\"fm-st{}\" x=\"{}\" y=\"27\">{n} {stage}</text></g>\n",
            card(&format!("{n} {stage}"), what, why.unwrap_or("Not at work in this step."), to),
            on.0,
            on.1,
            x + chip / 2.0,
            a = x + 1.5,
            w = chip - 3.0
        ) // not prose
    };
    // a picture of one step stands under a heading that names its stage
    if n > 1 {
        out.extend((0..STAGES.len()).map(|i| stage(i, None)));
    }
    if state {
        let _ = writeln!(out, "<path class=\"fm-rule\" d=\"M{x} {}V{body}\"/>", head - 4, x = side - 6.0); // not prose
    }
    for (_, i, y) in &parts {
        out += &title(y + 12, side + 8.0, *i);
    }
    if inputs > 0 {
        out += &rule(input_top - 4);
        out += &title(input_top + 14, 16.0, 5);
    }
    if frames.iter().any(|f| !f.nodes.is_empty()) {
        out += &rule(graph_top - 4);
        out += &title(graph_top + 14, 16.0, 6);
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
    let end = |l: usize| source.get(l - 1).map_or(0, |t| t.chars().count());
    let token_card = |t: &Token| {
        let (title, what) = match t.code {
            None => (t.text.clone(), "A control sequence: one token, a name to look up in the store.".to_string()),
            Some(c) => (
                if t.text == " " { "space".into() } else { t.text.clone() },
                format!("Category code {c}: {}.", CODES.get(c).copied().unwrap_or("unknown")),
            ),
        };
        card(&title, &what, "", STAGES[usize::from(t.code.is_none())].1)
    };
    for t in
        tokens.iter().filter(|t| t.line <= source.len() && shown(t.line) && !changed(t.line) && t.col <= end(t.line))
    {
        let name = if t.code.is_none() { format!(" data-cs=\"{}\"", esc(&t.text)) } else { String::new() };
        let _ = writeln!(
            out,
            "<rect class=\"fm-hit\" x=\"{}\" y=\"{}\" width=\"{}\" height=\"{ROW}\"{name} {}/>",
            LEFT as f32 + (t.col as f32 - 1.0) * CHAR,
            top(t.line),
            t.text.chars().count() as f32 * CHAR,
            token_card(t)
        ); // not prose
    }
    for (i, f) in frames.iter().enumerate() {
        let stages: Vec<String> = f.stages.iter().map(usize::to_string).collect();
        let nth = frames[..i].iter().filter(|f| !f.inner).count();
        // how many steps of the kernel and the packages lie between this step and the next one shown
        let number = |f: &Frame| f.step.parse::<usize>().ok();
        let next = frames[i + 1..].iter().filter(|f| !f.inner).find_map(number);
        let inside = number(f).zip(next).map_or(0, |(a, b)| b.saturating_sub(a + 1));
        let (class, line) = (if f.inner { "fm-f fm-in" } else { "fm-f" }, f.line);
        // where the step reads: the file and line, and inside a command the file of the code it runs
        let at = if f.from.is_empty() { format!("{file}:{line}") } else { format!("{file}:{line} › {}", f.from) };
        let _ = write!(
            out,
            "<g class=\"{class}\" style=\"--i:{nth}\" data-line=\"{line}\" data-where=\"{}\" data-inside=\"{inside}\" data-stages=\"{}\"{}>",
            esc(&at),
            stages.join(" "),
            if i == key { " data-key=\"\"" } else { "" }
        ); // not prose
        let lit = f.stages.iter().filter(|s| n > 1 && (1..=STAGES.len()).contains(*s));
        out.extend(lit.map(|s| stage(s - 1, Some(f.why.get(s).map_or("", String::as_str)))));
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
        for (y, h) in [(head - 2, top(f.line) + 2 - head), (top(f.line) + ROW, code_end - top(f.line) - ROW)] {
            let _ = write!(out, "<rect class=\"fm-dim\" x=\"12\" y=\"{y}\" width=\"{}\" height=\"{h}\"/>", side - 24.0); // not prose
        }
        out += &pointer(f);
        for (part, _, y) in &parts {
            for (k, r) in f.rows.iter().filter(|r| r.part == *part).enumerate() {
                let y = y + 18 + k * ROW;
                let when = format!(
                    "Set in line {}.{}",
                    r.line,
                    if r.open { " Not decided, so SaTeX keeps all it can be." } else { "" }
                );
                let of = PARTS[parts.iter().find(|p| p.0 == *part).map_or(0, |p| p.1)];
                let (head, what) = if r.value.is_empty() { (of.1, &r.name) } else { (r.name.as_str(), &r.value) };
                let _ = write!(
                    out,
                    "<rect {} class=\"fm-row{}\" x=\"{}\" y=\"{y}\" width=\"{}\" height=\"{}\" rx=\"4\"/>",
                    card(head, what, &when, of.3),
                    tint(r.new, r.open),
                    side + 8.0,
                    SIDE - 24,
                    ROW - 3
                ); // not prose
                let names = r.name.chars().count() as f32 * CHAR;
                let room = ((SIDE as f32 - 36.0 - names) / CHAR) as usize - 2;
                out += &code(side + 14.0, y + 13, &r.name);
                out += &code(side + 14.0 + names + 2.0 * CHAR, y + 13, &satex::util::elide(&r.value, room));
            }
        }
        let many = match (f.inner, inside) {
            (false, 10..) => format!("{inside} steps inside"),
            _ => String::new(),
        };
        let step = if f.step.is_empty() { String::new() } else { format!("step {}", f.step) };
        let place = [step, many].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" · ");
        let _ = write!(
            out,
            "<text class=\"fm-where\" x=\"72\" y=\"{y}\">{}</text><text class=\"fm-no\" x=\"{}\" y=\"{y}\" text-anchor=\"end\">{}</text>",
            esc(&at),
            width - 16.0,
            esc(&place),
            y = input_top + 14
        ); // not prose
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
            out += &code(22.0 + 2.0 * CHAR, y + 13, &satex::util::elide(text, ((width - 64.0) / CHAR) as usize));
        }
        if f.cells {
            let (mut x, y) = (24.0, input_top + 24 + f.input.len() * ROW);
            for t in tokens.iter().filter(|t| t.line == f.line && t.col <= end(f.line)) {
                let w = cell(t);
                // the step's own tokens lit, the rest of its line as it stands
                let last = t.col + t.text.chars().count().max(1) - 1;
                let lit = f.cols.is_none_or(|(a, b)| t.col <= b && last >= a);
                let _ = write!(
                    out,
                    "<g {}><rect class=\"fm-node{}\" x=\"{x}\" y=\"{y}\" width=\"{w}\" height=\"{ROW}\" rx=\"3\"/><text class=\"fm-code\" x=\"{}\" y=\"{}\">{}</text>",
                    token_card(t),
                    if lit { " fm-new" } else { "" },
                    x + w / 2.0,
                    y + ROW + 12,
                    t.code.map_or("name".into(), |c| c.to_string())
                ); // not prose
                out += &code(x + 5.0, y + 14, if t.text == " " { "␣" } else { &t.text });
                out += "</g>";
                x += w + 5.0;
            }
        }
        out += &graph(f, graph_top as f32 + 26.0, name, &places);
        out += "</g>\n";
    }
    if n == 1 {
        out += "</svg>\n";
        return Ok(shared(&out, name));
    }
    let bar = format!("x=\"16\" y=\"{}\" width=\"{}\" height=\"3\"", height - 7, width - 32.0);
    let _ = write!(
        out,
        "<g class=\"fm-prog\"><svg {bar}><rect class=\"fm-run\" width=\"100%\" height=\"3\"/></svg></g>\n</svg>\n"
    ); // not prose
    Ok(shared(&out, name))
}

#[cfg(test)]
mod tests {
    /// A frame starts from what the frames before it left, so a film says only what changes. The input and the step
    /// belong to one frame alone. A pick's escapes are undone, else `\x` would stand there as `#92;x`.
    #[test]
    fn a_frame_keeps_the_state_and_drops_the_input() {
        crate::at_root();
        let film = "source doc/src/wiki/how/size.tex\nalt a\nframe 1:1-4 3\nstep 7\nset S #92;x | 1\nset M a | b\nin a\nto b\n\
                    frame 2 4,6\nset S y | 2 | open\nset M c | d\nframe 3 8\ndrop S y\n";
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
        assert!(svg.contains("prefers-reduced-motion"));
        assert_eq!(svg.matches("data-key=\"\">").count(), 1, "without motion the key frame alone shows");
        assert!(svg.contains(">size.tex:2</text>"), "each step names the file and line it reads");
        assert!(super::parse("source doc/src/wiki/how/size.tex\nstep 1\n").is_err(), "no frame yet");
        assert!(super::parse(&film.replace("set S y", "set Q y")).is_err(), "no such part");
    }

    /// `key` counts the steps a reader sees, not those inside another: else the kernel's steps inside
    /// `\documentclass` shifted the still film of the running example off the join its author chose. A step inside
    /// names the document's line and the file of the code it runs, else a reader cannot tell where it stands.
    #[test]
    fn the_key_frame_counts_outer_steps() {
        crate::at_root();
        let film =
            "source doc/src/wiki/how/size.tex\nalt a\nkey 2\nframe 1 3\ninner 1 3\nfrom article.cls:9\nframe 2 4\n";
        let svg = super::svg(film, "t").expect("a picture");
        assert!(svg.contains(">size.tex:1 › article.cls:9</text>"), "a step inside a command names both places");
        assert!(svg.contains("data-key=\"2\""));
        assert_eq!(svg.split("<g class=\"fm-f").position(|g| g.contains("data-key=\"\">")), Some(3));
        assert!(super::parse(&film.replace("key 2", "key 3")).is_err(), "only two outer steps");
    }

    /// The marker is drawn in the frame it belongs to: one that glides is between two lines while all else has moved on.
    /// A vertex keeps its place from the first frame to the last, and stands below what it reads, a cycle or not.
    #[test]
    fn a_step_moves_at_once_and_the_graph_keeps_its_places() {
        crate::at_root();
        let film = "source doc/src/wiki/how/size.tex\nalt a\nframe 1 3\nwhy 3 a | b\ndef a 1 \\x\nframe 2 4\nuse b 2 \\x\nedge a b\n\
                    def c 2 \\y\nedge b c if\nedge c b\ndef d 2 \\z\n";
        let svg = super::svg(film, "t").expect("a picture");
        assert_eq!(svg.matches("class=\"fm-at\"").count(), 2);
        assert!(!svg.contains("ease-in-out") && svg.contains("data-here=\"a | b\""));
        let frames = super::parse(film).expect("a film").frames;
        let places = super::layout(&frames[1]);
        assert_eq!(places.at.iter().map(|p| p.2).collect::<Vec<_>>(), [0, 1, 2, 0]);
        assert_eq!(places.back, [false, false, true]);
        let vertex = |frame: usize| {
            svg.split("<g class=\"fm-f\"")
                .nth(frame + 1)
                .and_then(|f| f.split("fm-vertex").nth(1))
                .and_then(|v| v.split(" x=").nth(1))
                .map(|v| v[..8].to_string())
        };
        assert_eq!(vertex(0), vertex(1));
        assert!(super::parse(&film.replace("why 3", "why 5")).is_err(), "a reason for a stage that is not at work");
    }

    /// Each token of the source carries the category code `satex query tokens` gives it, and letters in a row are one word.
    #[test]
    fn the_source_tells_its_category_codes() {
        crate::at_root();
        let film = "source doc/src/wiki/how/size.tex\nalt a\n```text\n$ satex query tokens\nkind name\ncs    \\x      @ 1:1\nchar  a   cat 11  @ 1:3\n\
                    char  b   cat 11  @ 1:4\nchar      cat 10  @ 1:5\n```\nframe 1 1\ncells\n";
        let tokens = super::parse(film).expect("a film").tokens;
        let read: Vec<_> = tokens.iter().map(|t| (t.text.as_str(), t.code, t.col)).collect();
        assert_eq!(read, [("\\x", None, 1), ("ab", Some(11), 3), (" ", Some(10), 5)]);
        assert!(super::svg(film, "t").expect("a picture").contains("Category code 11: letter."));
    }

    /// Frames repeat most of what they show: what stands in three of them is written once, and the rest as it was.
    /// Bug pinned: the films took 13 MB, one row of the state written anew in every step.
    #[test]
    fn a_part_the_frames_share_is_written_once() {
        crate::at_root();
        let film =
            "source doc/src/wiki/how/size.tex\nalt a\nframe 1 3\nset S #92;kept | 1\nframe 2 4\nframe 3 5\nframe 4 6\n";
        let svg = super::svg(film, "t").expect("a picture");
        assert_eq!(
            svg.matches("data-say=\"\\kept\"").count(),
            2,
            "the row where it is new, and the one the others use"
        );
        let uses = regex::Regex::new(r##"<use href="#([^"]+)"/>"##).expect("valid regex");
        let used: Vec<&str> = uses.captures_iter(&svg).map(|c| c.get(1).expect("a group").as_str()).collect();
        assert!(
            used.len() >= 3 && used.iter().all(|id| svg.matches(&format!(" id=\"{id}\"")).count() == 1),
            "{used:?}"
        );
        assert!(
            !regex::Regex::new(r#"="\d+\.\d{3,}""#).expect("valid regex").is_match(&svg),
            "two decimals are enough"
        );
    }

    /// The page inlining a film styles `.cs` and `.open` itself. Only `fm-` classes are the film's own.
    #[test]
    fn a_film_takes_no_class_of_the_page() {
        crate::at_root();
        let film = "source doc/src/wiki/how/size.tex\nalt a\nshow 1 4-5\nframe 4 3,5\nmark 1-5 old\n\
                    set S \\x | 1 | open\nin t\ndef a 4 \\x\nuse b 5 \\x | open\nedge b a if\nedge a b\n";
        let svg = super::svg(film, "t").expect("a picture");
        let classes = regex::Regex::new(r#" class="([^"]*)""#).expect("valid regex");
        for c in classes.captures_iter(&svg).flat_map(|c| c.get(1).expect("a group").as_str().split(' ')) {
            assert!(c == "film" || c.starts_with("fm-"), "{c}");
        }
        assert_eq!(svg.matches('⋯').count(), 2, "a gap is one row");
        assert!(super::svg(&film.replace("frame 4", "frame 2"), "t").is_err(), "a frame points at a shown line");
    }
}
