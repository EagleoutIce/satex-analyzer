//! The architecture as boxes and the data that flows between them, and each stage as a step of its own: what it reads,
//! what it writes. One SVG holds every step, and `how-stages.svg#s3` shows that of stage 3: an `<img>` by the fragment
//! alone (`:target`), and the site, which inlines it, by leaving out the others.
//!
//! ```text
//! size W H              what the whole picture measures
//! alt TEXT              what a reader who sees no picture is told
//! zone X Y W H TITLE    a frame around boxes
//! box ID KIND X Y W H #ANCHOR TITLE | SUB | SUB    KIND is data, work, or chip for a small one; `-` for no anchor
//! arrow X Y X Y [| LABEL [| DX DY]]   the label beside its middle, or that far from it
//! step ID READ,READ WRITTEN,WRITTEN   what `#ID` shows: the box lit, arrows from what it reads and to what it writes
//! ```
use std::collections::BTreeMap;
use std::fmt::Write as _;

use crate::esc_attr as esc;

pub fn svg(template: &str) -> Result<String, String> {
    let (mut size, mut alt, mut body, mut steps) = (None, String::new(), String::new(), String::new());
    // the targets stand before the drawing, since `~` reaches only what follows
    let (mut views, mut focus) = (String::new(), String::new());
    let mut boxes: BTreeMap<&str, (f32, f32, f32, f32)> = BTreeMap::new();
    for line in template.lines().filter(|l| !l.trim().is_empty()) {
        let bad = || format!("map: bad line `{line}`");
        let words: Vec<&str> = line.split(' ').collect();
        let num = |i: usize| words.get(i).and_then(|w| w.parse::<f32>().ok()).ok_or_else(bad);
        match words[0] {
            "size" => size = Some((num(1)?, num(2)?)),
            "alt" => alt = words[1..].join(" "),
            "zone" => {
                let (x, y, title) = (num(1)?, num(2)?, esc(&words[5..].join(" ")));
                let _ = write!(
                    body,
                    "<rect class=\"mp-zone\" x=\"{x}\" y=\"{y}\" width=\"{}\" height=\"{}\" rx=\"8\"/><text class=\"mp-h\" x=\"{}\" y=\"{}\">{title}</text>",
                    num(3)?,
                    num(4)?,
                    x + 10.0,
                    y + 16.0
                ); // not prose
            }
            "box" => {
                let (x, y, w, h) = (num(3)?, num(4)?, num(5)?, num(6)?);
                boxes.insert(words[1], (x, y, w, h));
                let text = words.get(8..).ok_or_else(bad)?.join(" ");
                let rows: Vec<&str> = text.split(" | ").collect();
                let first = y + h / 2.0 - (rows.len() as f32 - 1.0) * 7.5 + 4.5;
                let mut drawn = format!(
                    "<g class=\"mp-box mp-{}\"><rect x=\"{x}\" y=\"{y}\" width=\"{w}\" height=\"{h}\" rx=\"{}\"/>",
                    words[2],
                    if words[2] == "data" { 4.0 } else { h / 2.0 }
                );
                for (i, row) in rows.iter().enumerate() {
                    let class = if i == 0 { "mp-t" } else { "mp-u" };
                    let _ = write!(
                        drawn,
                        "<text class=\"{class}\" x=\"{}\" y=\"{}\">{}</text>",
                        x + w / 2.0,
                        first + i as f32 * 15.0,
                        esc(row)
                    ); // not prose
                }
                drawn += "</g>";
                body += &match words[7] {
                    "-" => drawn,
                    anchor => format!("<a href=\"{anchor}\">{drawn}</a>"),
                };
            }
            "arrow" => {
                let (x1, y1, x2, y2) = (num(1)?, num(2)?, num(3)?, num(4)?);
                let mid = (y1 + y2) / 2.0;
                let way = if x1 == x2 || y1 == y2 { "L".into() } else { format!("C{x1} {mid},{x2} {mid},") };
                let _ = write!(
                    body,
                    "<path class=\"mp-arrow\" d=\"M{x1} {y1}{way}{x2} {y2}\" marker-end=\"url(#mp-tip)\"/>"
                ); // not prose
                let mut rest = line.split(" | ").skip(1);
                if let Some(label) = rest.next() {
                    let off = rest.next().and_then(|o| o.split_once(' ')).unwrap_or(("6", "4"));
                    let (dx, dy): (f32, f32) = (off.0.parse().map_err(|_| bad())?, off.1.parse().map_err(|_| bad())?);
                    let (x, y) = ((x1 + x2) / 2.0 + dx, (y1 + y2) / 2.0 + dy);
                    let _ = write!(body, "<text class=\"mp-l\" x=\"{x}\" y=\"{y}\">{}</text>", esc(label)); // not prose
                }
            }
            "step" => {
                let [_, id, reads, writes] = words[..] else { return Err(bad()) };
                let at = |id: &str| boxes.get(id).copied().ok_or_else(|| format!("{}: no box `{id}`", bad()));
                let (x, y, w, h) = at(id)?;
                let _ = write!(
                    steps,
                    "<g class=\"mp-step mp-{id}\"><rect class=\"mp-lit\" x=\"{x}\" y=\"{y}\" width=\"{w}\" height=\"{h}\" rx=\"{}\"/>",
                    h / 2.0
                ); // not prose
                for (list, class) in [(reads, "mp-read"), (writes, "mp-write")] {
                    for part in list.split(',').filter(|p| *p != "-") {
                        let (px, py, pw, ph) = at(part)?;
                        // reads leave a part right of its middle, writes arrive left of it, so both can be seen
                        let (near, far) = match class {
                            "mp-read" => (x + w / 2.0 + 7.0, px + pw / 2.0 + 7.0),
                            _ => (x + w / 2.0 - 7.0, px + pw / 2.0 - 7.0),
                        };
                        let (edge, top, mid) = (y + h, py, (y + h + py) / 2.0);
                        let d = match class {
                            "mp-read" => format!("M{far} {top}C{far} {mid},{near} {mid},{near} {}", edge + 2.0),
                            _ => format!("M{near} {edge}C{near} {mid},{far} {mid},{far} {}", top - 2.0),
                        };
                        let tip = if class == "mp-read" { "mp-tip" } else { "mp-new" };
                        // what a stage changes is lit as in the films; what it only reads has the arrow
                        if class == "mp-write" {
                            let _ = write!(
                                steps,
                                "<rect class=\"{class}\" x=\"{px}\" y=\"{py}\" width=\"{pw}\" height=\"{ph}\" rx=\"4\"/>"
                            ); // not prose
                        }
                        let _ = write!(steps, "<path class=\"{class}\" d=\"{d}\" marker-end=\"url(#{tip})\"/>"); // not prose
                    }
                }
                steps += "</g>\n";
                let _ = write!(focus, "#{id}:target~g .mp-{id}{{display:inline}}"); // not prose
                let _ = write!(views, "<view id=\"{id}\"/>"); // not prose
            }
            _ => return Err(bad()),
        }
        body.push('\n');
    }
    let (w, h) = size.ok_or("map: no size")?;
    let marker = |id: &str| {
        format!(
            "<marker id=\"{id}\" viewBox=\"0 0 8 8\" refX=\"7\" refY=\"4\" markerWidth=\"8\" markerHeight=\"8\" markerUnits=\"userSpaceOnUse\" orient=\"auto\"><path d=\"M0 0 8 4 0 8z\"/></marker>"
        )
    };
    Ok(format!(
        "<svg class=\"map\" viewBox=\"0 0 {w} {h}\" xmlns=\"http://www.w3.org/2000/svg\" role=\"img\" aria-label=\"{}\">\n<style>\n\
         .map{{--f-bg:#fff;--f-fg:#1f2328;--f-soft:#59636e;--f-line:#d0d7de;--f-data:#0f766e;--f-new:#3b82f6}}\n\
         @media(prefers-color-scheme:dark){{.map{{--f-bg:#0d1117;--f-fg:#e6edf3;--f-soft:#9198a1;--f-line:#30363d;--f-data:#2dd4bf}}}}\n\
         .map text{{fill:var(--f-fg);font:13px system-ui,sans-serif}}.map .mp-t,.map .mp-u{{text-anchor:middle}}.map .mp-t{{font-weight:600}}.map .mp-u,.map .mp-h,.map .mp-l{{fill:var(--f-soft);font-size:11px}}\n\
         .map .mp-back{{fill:var(--f-bg)}}.map .mp-zone{{fill:none;stroke:var(--f-line)}}.map path{{fill:none;stroke:var(--f-soft);stroke-width:1.4}}.map marker path{{fill:var(--f-soft);stroke:none}}.map #mp-new path{{fill:var(--f-new)}}\n\
         .map .mp-box rect{{--k:var(--f-soft);fill:var(--k);fill-opacity:.1;stroke:var(--f-line)}}.map .mp-data rect{{--k:var(--f-data);stroke:var(--k);stroke-opacity:.7}}\n\
         .map .mp-chip .mp-t{{font-weight:400;font-size:11px}}.map .mp-step{{display:none}}.map rect.mp-lit,.map rect.mp-write{{fill:var(--f-new);fill-opacity:.25;stroke:var(--f-new)}}.map path.mp-write{{stroke:var(--f-new);stroke-width:2}}\n\
         {focus}\n</style>\n{views}\n\
         <defs>{}{}</defs>\n\
         <g><rect class=\"mp-back\" width=\"{w}\" height=\"{h}\" rx=\"8\"/>\n{body}{steps}</g>\n</svg>\n",
        esc(&alt),
        marker("mp-tip"),
        marker("mp-new")
    ))
}

#[cfg(test)]
mod tests {
    /// Every stage of the page shows its own step, so each `#s3` the page names is a step, and each step reads or
    /// writes a part. A fragment without a step would show the bare row of boxes.
    #[test]
    fn every_stage_the_page_shows_is_a_step() {
        let spec = std::fs::read_to_string("doc/src/wiki/how/stages.map").expect("the stages");
        let page = std::fs::read_to_string("doc/src/wiki/how-satex-works.md.in").expect("the page");
        let shown = regex::Regex::new(r"how-stages\.svg#(\w+)").expect("valid regex");
        let shown: std::collections::BTreeSet<&str> =
            shown.captures_iter(&page).map(|c| c.get(1).expect("a group").as_str()).collect();
        let steps = spec.lines().filter_map(|l| l.strip_prefix("step ")?.split(' ').next()).collect();
        assert!(!shown.is_empty(), "the page names no stage: the pattern no longer matches its links");
        assert_eq!(shown, steps);
        let svg = super::svg(&spec).expect("a picture");
        assert!(svg.contains("<view id=\"s3\"/>") && svg.matches("class=\"mp-read\"").count() > 12);
        assert!(super::svg("size 9 9\nstep a - b\n").is_err(), "a step needs its boxes");
        assert!(super::svg("zone 1 2 3 4 a\n").is_err(), "a picture needs its size");
    }
}
