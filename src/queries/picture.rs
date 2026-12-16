//! A picture as the run drew it. pgf's driver draws through `\pdfliteral`,
//! so the run holds the picture's PDF content operators (PDF 1.7 § 8.5),
//! read here the way a viewer reads them: the graphics state stack
//! (`q`, `Q`, `cm`, `w`, `d`, the colors `g`/`G`, `rg`/`RG`, `k`/`K`, `gs` where its name holds an
//! opacity), path construction (`m`, `l`, `c`, `v`, `y`, `re`, `h`), clipping (`W`, `W*`) and painting
//! (`S`, `s`, `f`, `F`, `f*`, `B`, `B*`, `b`, `b*`, `n`).
//! pgf typesets a node's text before it draws the node's frame, so text
//! stands at the middle of the next shape painted after it, else where
//! the drawing stands at the end. A box the run put while drawing ([`PLACE`]) moves the
//! text in it there, its baseline's left end, and a box placing it again moves it on.
//! What a box drew while it was made for a register ([`BOXED`]) moves with it the same way.
//! A literal with a number the run did not know is left out, and the picture says it is approximate.

use serde_json::{Value, json};

use crate::analysis::facts::Literal;
use crate::analysis::machine::Analysis;
use crate::analysis::observe::{BOXED, PLACE, USED};
use crate::engine::tex::Span;

/// A color's operands as `#rrggbb`: one gray, three RGB or four CMYK values in 0..1.
fn hex(c: &[f64]) -> String {
    let byte = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    let [r, g, b] = match c {
        [g] => [*g; 3],
        [r, g, b] => [*r, *g, *b],
        [c, m, y, k] => [(1.0 - c) * (1.0 - k), (1.0 - m) * (1.0 - k), (1.0 - y) * (1.0 - k)],
        _ => [0.0; 3],
    };
    format!("#{:02x}{:02x}{:02x}", byte(r), byte(g), byte(b))
}

/// A transformation `[a b c d e f]` (PDF 1.7 § 8.3.4).
type Matrix = [f64; 6];

const IDENTITY: Matrix = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

fn times(m: Matrix, n: Matrix) -> Matrix {
    [
        m[0] * n[0] + m[1] * n[2],
        m[0] * n[1] + m[1] * n[3],
        m[2] * n[0] + m[3] * n[2],
        m[2] * n[1] + m[3] * n[3],
        m[4] * n[0] + m[5] * n[2] + n[4],
        m[4] * n[1] + m[5] * n[3] + n[5],
    ]
}

fn apply(m: Matrix, x: f64, y: f64) -> (f64, f64) {
    (m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5])
}

/// The lengths `m` gives a unit, both axes' mean.
fn scale(m: Matrix) -> f64 {
    (m[0] * m[3] - m[1] * m[2]).abs().sqrt()
}

/// `m`'s inverse, the identity where it flattens the plane.
fn inverse(m: Matrix) -> Matrix {
    let det = m[0] * m[3] - m[1] * m[2];
    if det.abs() < 1e-12 {
        return IDENTITY;
    }
    let [a, b, c, d] = [m[3] / det, -m[1] / det, -m[2] / det, m[0] / det];
    [a, b, c, d, -(m[4] * a + m[5] * c), -(m[4] * b + m[5] * d)]
}

/// Where something drawn stands: its transformation, and the one in force where the list holding it began.
/// A box made earlier is placed under another: it leaves its frame for the one in force there.
#[derive(Clone, Copy)]
struct Pose {
    matrix: Matrix,
    frame: Matrix,
    /// The literal it was drawn at, a text's the one before it.
    literal: usize,
}

impl Pose {
    /// Moved by `by` with the box begun at literal `began` under `outer`, `now` in force where it ends.
    fn move_with(&mut self, began: usize, outer: Matrix, now: Matrix, by: (f64, f64)) {
        if self.literal < began {
            self.matrix = times(self.matrix, times(inverse(self.frame), now));
        }
        (self.matrix[4], self.matrix[5]) = (self.matrix[4] + by.0, self.matrix[5] + by.1);
        self.frame = outer;
    }
}

/// A text's characters, where its baseline begins and its color.
struct Placed {
    range: (u32, u32),
    pose: Pose,
    color: Option<String>,
    /// The middle of the shape painted after it, until a box places it.
    spot: Option<(f64, f64)>,
}

/// What `q` saves and `Q` brings back (PDF 1.7 § 8.4.1).
#[derive(Clone, Default)]
struct State {
    ctm: Matrix,
    width: f64,
    /// The stroke and the fill color, `#rrggbb`, `None` for the default black.
    colors: [Option<String>; 2],
    /// The stroke's and the fill's opacity.
    opacity: [Option<f64>; 2],
    dash: Vec<f64>,
    /// The paths drawing is clipped to, SVG path data and whether even-odd, all of them at once.
    clips: Vec<(String, bool)>,
}

/// A painted path, what it is clipped to, its bounds and how boxes placed moved it.
struct Drawn {
    path: Value,
    clips: Vec<(String, bool)>,
    bounds: [f64; 4],
    pose: Pose,
}

/// The text ranges `x:y …` counted back from `chars`.
fn ranges<'a>(words: impl Iterator<Item = &'a str>, chars: u32) -> Vec<(u32, u32)> {
    words
        .filter_map(|w| w.split_once(':'))
        .filter_map(|(a, b)| Some((chars.checked_sub(a.parse().ok()?)?, chars.checked_sub(b.parse().ok()?)?)))
        .collect()
}

/// SVG path data `d` under `m` (points, y up): its numbers are x, y pairs.
fn under(d: &str, m: Matrix) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut x = None;
    for w in d.split(' ') {
        match (w.parse::<f64>(), x.take()) {
            (Ok(v), None) => x = Some(v),
            (Ok(v), Some(px)) => {
                let (px, py) = apply(m, px, -v);
                out.push(format!("{px:.2} {:.2}", -py));
            }
            (Err(_), _) => out.push(w.to_string()),
        }
    }
    out.join(" ")
}

/// A box made for a register: its text ranges, the literals it holds and those where it was used.
struct RegisterBox {
    register: String,
    /// The call that made it.
    call: Span,
    ranges: Vec<(u32, u32)>,
    held: std::ops::Range<usize>,
    used: Vec<usize>,
    /// `\box` took it out of its register.
    taken: bool,
}

/// What one picture draws: its painted paths and placed texts, in points
/// with y growing downwards as SVG has it.
#[derive(Default)]
struct Canvas {
    now: State,
    /// The colors `\pdfcolorstack` pushes saved.
    color_stack: Vec<[Option<String>; 2]>,
    saved: Vec<State>,
    /// The transformation each literal was read under, from the picture's first.
    ctms: Vec<Matrix>,
    first: usize,
    /// A clip the next painting operator sets, and whether even-odd.
    clip: Option<bool>,
    path: String,
    /// The bounding box of the path being built.
    bounds: Option<[f64; 4]>,
    paths: Vec<Drawn>,
    /// The boxes made for registers, in order.
    boxes: Vec<RegisterBox>,
    /// The literal being read.
    at: usize,
    texts: Vec<Placed>,
    /// Text typeset that waits for the shape it goes into.
    pending: Vec<Placed>,
    approximate: bool,
}

impl Canvas {
    fn point(&mut self, x: f64, y: f64) -> String {
        let (x, y) = apply(self.now.ctm, x, y);
        let b = self.bounds.get_or_insert([x, y, x, y]);
        *b = [b[0].min(x), b[1].min(y), b[2].max(x), b[3].max(y)];
        format!("{x:.2} {:.2}", -y)
    }

    /// Paints the path built and, where `W` asked, clips what follows to it.
    fn paint(&mut self, stroke: bool, fill: bool, evenodd: bool) {
        let (d, clip) = (self.path.trim().to_string(), self.clip.take());
        self.path.clear();
        let Some(b) = self.bounds.take() else { return };
        if stroke || fill {
            let [s, f] = self.now.colors.clone();
            let mut path = json!({ "d": d, "stroke": stroke, "fill": fill, "width": self.now.width * scale(self.now.ctm), "strokeColor": s, "fillColor": f });
            if evenodd {
                path["evenodd"] = json!(true);
            }
            if !self.now.dash.is_empty() && stroke {
                path["dash"] = json!(self.now.dash);
            }
            for (key, opacity) in ["strokeOpacity", "fillOpacity"].into_iter().zip(self.now.opacity) {
                if let Some(v) = opacity {
                    path[key] = json!(v);
                }
            }
            let clips = self.now.clips.clone();
            let pose = Pose { matrix: IDENTITY, frame: self.now.ctm, literal: self.at };
            self.paths.push(Drawn { path, clips, bounds: b, pose });
            self.place((b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0);
        }
        if let Some(evenodd) = clip {
            self.now.clips.push((d, evenodd));
        }
    }

    /// One literal's operators, operands before each. A color stack's
    /// push saves the colors before its operators set new ones, its pop
    /// brings them back.
    fn run(&mut self, &Literal { at: call, ref text, chars, .. }: &Literal, at: usize) {
        let text = text.as_str();
        self.at = at;
        self.ctms.resize(at - self.first + 1, self.now.ctm);
        self.ctms[at - self.first] = self.now.ctm;
        if let Some(boxed) = text.strip_prefix(BOXED) {
            let mut words = boxed.split_whitespace();
            let n = words.next().and_then(|w| w.parse::<usize>().ok());
            if let Some((n, register)) = n.zip(words.next()) {
                let (ranges, held) = (ranges(words, chars), at.saturating_sub(n)..at);
                let frame = self.under_at(held.start);
                let texts = self.texts.iter_mut().chain(&mut self.pending).map(|t| &mut t.pose);
                for p in texts.chain(self.paths.iter_mut().map(|p| &mut p.pose)) {
                    if held.contains(&p.literal) {
                        p.frame = frame;
                    }
                }
                self.boxes.push(RegisterBox {
                    register: register.to_string(),
                    call,
                    ranges,
                    held,
                    used: Vec::new(),
                    taken: false,
                });
            }
            return;
        }
        if let Some(used) = text.strip_prefix(USED) {
            // the newest box of the register this call made and did not take out yet: one set again in a
            // group holds its older box after (another call's box is not noted where it drew nothing)
            let (register, copy) = used.trim().split_once(' ').map_or((used.trim(), false), |(r, _)| (r, true));
            let mut boxes = self.boxes.iter_mut().rev();
            if let Some(b) = boxes.find(|b| !b.taken && b.call == call && b.register == register) {
                b.used.push(at);
                b.taken = !copy;
            }
            return;
        }
        if let Some(place) = text.strip_prefix(PLACE) {
            return self.place_box(place, chars);
        }
        if text == crate::analysis::observe::POP_COLOR {
            self.now.colors = self.color_stack.pop().unwrap_or_default();
            return;
        }
        let text = match text.strip_prefix(crate::analysis::observe::PUSH_COLOR) {
            Some(ops) => {
                self.color_stack.push(self.now.colors.clone());
                ops
            }
            None => text,
        };
        let mut operands: Vec<f64> = Vec::new();
        for word in text.split(|c: char| c.is_whitespace() || "[]".contains(c)).filter(|w| !w.is_empty()) {
            match word.parse::<f64>() {
                Ok(n) => operands.push(n),
                // a name is the operand of the operator after it: pgf's graphics states hold their opacity
                Err(_) if word.starts_with('/') => {
                    for (k, name) in ["/pgf@CA", "/pgf@ca"].iter().enumerate() {
                        if let Some(v) = word.strip_prefix(name).and_then(|v| v.parse().ok()) {
                            self.now.opacity[k] = Some(v);
                        }
                    }
                }
                Err(_) => {
                    if !self.op(word, &operands) {
                        self.approximate = true;
                    }
                    operands.clear();
                }
            }
        }
    }

    /// Whether `op` was read: an unknown operator or wrong operands are not.
    fn op(&mut self, op: &str, a: &[f64]) -> bool {
        let take = |n: usize| (a.len() >= n).then(|| &a[a.len() - n..]);
        match op {
            "q" => self.saved.push(self.now.clone()),
            "Q" => {
                self.now = self.saved.pop().unwrap_or(State { ctm: IDENTITY, clips: Vec::new(), ..self.now.clone() })
            }
            // Gray, RGB and CMYK (PDF 1.7 § 8.6.8): upper case strokes, lower case fills.
            "G" | "g" | "RG" | "rg" | "K" | "k" => {
                let n = match op.to_ascii_lowercase().as_str() {
                    "g" => 1,
                    "rg" => 3,
                    _ => 4,
                };
                let Some(c) = take(n) else { return false };
                self.now.colors[usize::from(op.chars().all(|c| c.is_ascii_lowercase()))] = Some(hex(c));
            }
            "cm" => match take(6) {
                Some(m) => self.now.ctm = times([m[0], m[1], m[2], m[3], m[4], m[5]], self.now.ctm),
                None => return false,
            },
            "w" => match take(1) {
                Some(w) => self.now.width = w[0],
                None => return false,
            },
            // `[on off …] phase d`: the lengths, the phase left out
            "d" => {
                let k = scale(self.now.ctm);
                self.now.dash = a[..a.len().saturating_sub(1)].iter().map(|v| v * k).collect();
            }
            "m" | "l" => match take(2) {
                Some(p) => {
                    let at = self.point(p[0], p[1]);
                    self.path.push_str(&format!("{} {at} ", if op == "m" { "M" } else { "L" }));
                }
                None => return false,
            },
            "c" | "v" | "y" => match take(if op == "c" { 6 } else { 4 }) {
                Some(p) if op == "c" => {
                    let (p1, p2, p3) = (self.point(p[0], p[1]), self.point(p[2], p[3]), self.point(p[4], p[5]));
                    self.path.push_str(&format!("C {p1} {p2} {p3} "));
                }
                Some(p) => {
                    let (p1, p2) = (self.point(p[0], p[1]), self.point(p[2], p[3]));
                    self.path.push_str(&format!("Q {p1} {p2} "));
                }
                None => return false,
            },
            "re" => match take(4) {
                Some(r) => {
                    let corners = [(r[0], r[1]), (r[0] + r[2], r[1]), (r[0] + r[2], r[1] + r[3]), (r[0], r[1] + r[3])];
                    let points: Vec<String> = corners.iter().map(|&(x, y)| self.point(x, y)).collect();
                    self.path.push_str(&format!("M {} L {} L {} L {} Z ", points[0], points[1], points[2], points[3]));
                }
                None => return false,
            },
            "h" => self.path.push_str("Z "),
            "S" => self.paint(true, false, false),
            "s" => {
                self.path.push_str("Z ");
                self.paint(true, false, false)
            }
            "f" | "F" | "f*" => self.paint(false, true, op == "f*"),
            "B" | "B*" => self.paint(true, true, op == "B*"),
            "b" | "b*" => {
                self.path.push_str("Z ");
                self.paint(true, true, op == "b*")
            }
            "n" => self.paint(false, false, false),
            "W" | "W*" => self.clip = Some(op == "W*"),
            // Other colors, line caps and joins and the like change no geometry.
            "J" | "j" | "M" | "cs" | "CS" | "sc" | "SC" | "scn" | "SCN" | "gs" | "ri" | "i" => {}
            _ => return false,
        }
        true
    }

    fn text(&mut self, from: u32, to: u32, literal: usize) {
        if from < to {
            let pose = Pose { matrix: self.now.ctm, frame: self.now.ctm, literal: literal.saturating_sub(1) };
            self.pending.push(Placed { range: (from, to), pose, color: self.now.colors[1].clone(), spot: None });
        }
    }

    /// The waiting text, in the middle of a shape at `(x, y)`.
    fn place(&mut self, x: f64, y: f64) {
        for t in std::mem::take(&mut self.pending) {
            self.texts.push(Placed { spot: Some((x, y)), ..t });
        }
    }

    /// The transformation in force before literal `k`.
    fn under_at(&self, k: usize) -> Matrix {
        k.checked_sub(self.first).and_then(|k| self.ctms.get(k)).copied().unwrap_or(IDENTITY)
    }

    /// `x y n a:b …`: a box at `(x, y)` holding the last `n` literals and the text in the ranges (counted
    /// back from `chars`). It moves what it holds by `(x, y)` as the drawing stood where the box began
    /// ([`Pose::move_with`]). An unknown shift leaves all where it was and the picture approximate.
    fn place_box(&mut self, place: &str, chars: u32) {
        let mut words = place.split_whitespace();
        let mut number = || words.next().and_then(|w| w.parse::<f64>().ok());
        let (dx, dy, Some(n)) = (number(), number(), number()) else { return };
        let began = self.at.saturating_sub(n as usize);
        let ranges = ranges(words, chars);
        let within = |r: (u32, u32)| ranges.iter().any(|&(a, b)| a <= r.0 && r.1 <= b);
        // what it drew itself and what the boxes used in it or holding its text drew, theirs made before them
        let mut held: Vec<_> = std::iter::once(began..self.at).collect();
        for b in self.boxes.iter().rev() {
            let text = !b.ranges.is_empty() && b.ranges.iter().all(|&r| within(r));
            if text || b.used.iter().any(|u| held.iter().any(|h| h.contains(u))) {
                held.push(b.held.clone());
            }
        }
        let (inside, rest) = std::mem::take(&mut self.pending).into_iter().partition(|t| within(t.range));
        self.pending = rest;
        self.texts.extend(inside);
        let drew = |p: &Drawn| held.iter().any(|h| h.contains(&p.pose.literal));
        let (Some(dx), Some(dy)) = (dx, dy) else {
            self.approximate |= self.paths.iter().any(drew) || self.texts.iter().any(|t| within(t.range));
            return;
        };
        let (m, now) = (self.under_at(began), self.now.ctm);
        let by = (m[0] * dx + m[2] * dy, m[1] * dx + m[3] * dy);
        for p in self.paths.iter_mut().filter(|p| drew(p)) {
            p.pose.move_with(began, m, now, by);
        }
        for t in self.texts.iter_mut().filter(|t| within(t.range)) {
            t.pose.move_with(began, m, now, by);
            t.spot = None;
        }
    }
}

/// What the picture from `from` to `to` drew: `{paths, texts, box, approximate}`,
/// lengths in points, `None` when it drew nothing the run knew. A path holds the place of the call
/// that drew it (`at`, line and column) where that place is in the same file.
pub fn draw(analysis: &Analysis, from: Span, to: Span) -> Option<Value> {
    let key = |s: Span| (s.line, s.col);
    let inside = |s: Span| s.file == from.file && key(s) >= key(from) && key(s) <= key(to);
    let literals: Vec<_> = analysis.facts.literals.iter().enumerate().filter(|(_, l)| inside(l.at)).collect();
    of_literals(analysis, &literals)
}

/// The pictures without text drawn at no place `covered` says is a picture's already (an inline `\tikz`),
/// each where its call begins: the literals from a `q` to its `Q`.
pub fn inline(analysis: &Analysis, covered: impl Fn(Span) -> bool) -> Vec<(Span, Value)> {
    let literals: Vec<_> =
        analysis.facts.literals.iter().enumerate().filter(|(_, l)| !l.page && !covered(l.at)).collect();
    let (mut out, mut depth, mut began) = (Vec::new(), 0u32, 0);
    for (k, (_, l)) in literals.iter().enumerate() {
        for word in l.text.split_whitespace() {
            match word {
                "q" => {
                    began = if depth == 0 { k } else { began };
                    depth += 1;
                }
                "Q" if depth == 1 => {
                    depth = 0;
                    let drawn = &literals[began..=k];
                    if drawn[0].1.chars == l.chars
                        && let Some(sketch) = of_literals(analysis, drawn)
                    {
                        out.push((drawn[0].1.at, sketch));
                    }
                }
                "Q" => depth = depth.saturating_sub(1),
                _ => {}
            }
        }
    }
    out
}

/// The picture the `literals` (each with its index in the run's) draw.
fn of_literals(analysis: &Analysis, literals: &[(usize, &Literal)]) -> Option<Value> {
    let first = literals.first()?.0;
    let mut canvas =
        Canvas { now: State { ctm: IDENTITY, width: 0.4, ..State::default() }, first, ..Canvas::default() };
    // A box placed after the drawing's last literal moves all of it (pgf puts the picture
    // so): no text of its own.
    let last = literals.iter().rposition(|(_, l)| ![PLACE, BOXED, USED].iter().any(|p| l.text.starts_with(p)));
    let mut before = literals.first().map_or(0, |l| l.1.chars);
    for &(at, literal) in literals.iter().take(last.unwrap_or(0) + 1) {
        if literal.text.contains(|c: char| crate::engine::tex::is_unknown_char(c) || c == '\u{2}') {
            canvas.approximate = true;
            before = literal.chars;
            continue;
        }
        // What was typeset since the literal before goes into the next shape.
        if !literal.text.starts_with(BOXED) {
            canvas.text(before, literal.chars, at);
            before = literal.chars;
        }
        canvas.run(literal, at);
    }
    let (x, y) = apply(canvas.now.ctm, 0.0, 0.0);
    canvas.place(x, y);
    let mut extent: Option<[f64; 4]> = None;
    let mut hold = |(x, y): (f64, f64)| {
        let b = extent.get_or_insert([x, y, x, y]);
        *b = [b[0].min(x), b[1].min(y), b[2].max(x), b[3].max(y)];
    };
    for p in &canvas.paths {
        let [x0, y0, x1, y1] = p.bounds;
        [(x0, y0), (x1, y0), (x0, y1), (x1, y1)].iter().for_each(|&(x, y)| hold(apply(p.pose.matrix, x, y)));
    }
    // a placed text stands inside the picture, from its baseline up about a 10pt line's ascent
    for t in canvas.texts.iter().filter(|t| t.spot.is_none()) {
        hold(apply(t.pose.matrix, 0.0, 0.0));
        hold(apply(t.pose.matrix, 0.0, 7.0));
    }
    let b = extent?;
    let round = |v: f64| (v * 100.0).round() / 100.0;
    let paths: Vec<Value> = (canvas.paths.into_iter())
        .map(|mut p| {
            let m = p.pose.matrix;
            let here = |d: &str| if m == IDENTITY { d.to_string() } else { under(d, m) };
            p.path["d"] = json!(here(p.path["d"].as_str().unwrap_or("")));
            if let Some(w) = p.path["width"].as_f64() {
                p.path["width"] = json!(round(w * scale(m)));
            }
            if !p.clips.is_empty() {
                p.path["clips"] =
                    p.clips.iter().map(|(d, evenodd)| json!({ "d": here(d), "evenodd": evenodd })).collect();
            }
            let at = literals[literals.partition_point(|l| l.0 < p.pose.literal)].1.at;
            p.path["at"] = json!([at.line, at.col]);
            p.path
        })
        .collect();
    // a box placed with text that never reached the page (forest's calibration node) drew nothing
    let mut shipped = vec![false; canvas.texts.len()];
    // a picture without text reads none of the document's
    let text = (!canvas.texts.is_empty()).then_some(&analysis.facts.text);
    let chars: Vec<char> = text.map(|t| t.chars.chars().collect()).unwrap_or_default();
    for r in text.iter().flat_map(|t| &t.placed) {
        for (k, t) in canvas.texts.iter().enumerate() {
            shipped[k] |= r.0 < t.range.1 && t.range.0 < r.1;
        }
    }
    let texts: Vec<Value> = (canvas.texts.iter().zip(shipped))
        .filter(|(t, shipped)| *shipped || t.spot.is_some())
        .filter_map(|(t, _)| {
            let text: String = chars.get(t.range.0 as usize..t.range.1 as usize)?.iter().collect();
            let text = text.trim();
            let m = t.pose.matrix;
            let (x, y) = t.spot.unwrap_or((m[4], m[5]));
            let mut at = json!({ "text": text, "x": round(x), "y": round(-y), "color": t.color });
            if t.spot.is_none() {
                at["base"] = json!(true);
            }
            // a node turned, scaled or mirrored: its text with it (the whole picture too), `a b c d` of PDF's `cm`
            let linear = [m[0], m[1], m[2], m[3]].map(|v| (v * 1000.0).round() / 1000.0);
            if linear != [1.0, 0.0, 0.0, 1.0] {
                at["matrix"] = json!(linear);
            }
            at["at"] = json!(analysis.facts.text.site.get(t.range.0 as usize).map(|s| [s.line, s.col]));
            (!text.is_empty()).then_some(at)
        })
        .collect();
    Some(json!({
        "paths": paths,
        "texts": texts,
        "box": [b[0], -b[3], b[2] - b[0], b[3] - b[1]],
        "approximate": canvas.approximate,
    }))
}
