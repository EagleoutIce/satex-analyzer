//! The architecture as boxes and the data that flows between them. A box links to the heading about it, and the site
//! lights the box of the section in view (site.ts, `class="on"`).
//!
//! ```text
//! size W H              what the whole picture measures
//! side                  the site keeps it in the sidebar beside the page
//! alt TEXT              what a reader who sees no picture is told
//! zone X Y W H TITLE    a frame around boxes
//! say ID TEXT           the note the site shows on hovering the box
//! box ID KIND X Y W H #ANCHOR TITLE | SUB | SUB    KIND is data, work, or chip for a small one; `-` for no anchor
//! arrow X Y X Y [| LABEL [| DX DY]]   the label beside its middle, or that far from it
//! ```
use std::collections::BTreeMap;
use std::fmt::Write as _;

use crate::esc_attr as esc;

pub fn svg(template: &str) -> Result<String, String> {
    let (mut size, mut alt, mut body, mut side) = (None, String::new(), String::new(), "");
    let mut notes: BTreeMap<&str, &str> =
        template.lines().filter_map(|l| l.strip_prefix("say ")?.split_once(' ')).collect();
    for line in template.lines().filter(|l| !l.trim().is_empty()) {
        let bad = || format!("map: bad line `{line}`");
        let words: Vec<&str> = line.split(' ').collect();
        let num = |i: usize| words.get(i).and_then(|w| w.parse::<f32>().ok()).ok_or_else(bad);
        match words[0] {
            "size" => size = Some((num(1)?, num(2)?)),
            "alt" => alt = words[1..].join(" "),
            "side" => side = " data-side=\"\"",
            "say" => {}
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
                let text = words.get(8..).ok_or_else(bad)?.join(" ");
                let rows: Vec<&str> = text.split(" | ").collect();
                let first = y + h / 2.0 - (rows.len() as f32 - 1.0) * 7.5 + 4.5;
                let note = notes.remove(words[1]).map(|n| format!(" data-tip=\"{}\"", esc(n))).unwrap_or_default();
                let mut drawn = format!(
                    "<g class=\"mp-box mp-{}\"{note}><rect x=\"{x}\" y=\"{y}\" width=\"{w}\" height=\"{h}\" rx=\"{}\"/>",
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
                // the head is part of the arrow: a shared marker is drawn by no browser once the first picture is hidden
                let (dx, dy) = if y1 == y2 { ((x2 - x1).signum(), 0.0) } else { (0.0, (y2 - y1).signum()) };
                let (bx, by) = (x2 - 8.0 * dx, y2 - 8.0 * dy);
                let _ = write!(
                    body,
                    "<path class=\"mp-arrow\" d=\"M{x1} {y1}{way}{bx} {by}\"/><path class=\"mp-tip\" d=\"M{x2} {y2} {} {} {} {}z\"/>",
                    bx + 4.0 * dy,
                    by + 4.0 * dx,
                    bx - 4.0 * dy,
                    by - 4.0 * dx
                ); // not prose
                let mut rest = line.split(" | ").skip(1);
                if let Some(label) = rest.next() {
                    let off = rest.next().and_then(|o| o.split_once(' ')).unwrap_or(("6", "4"));
                    let (dx, dy): (f32, f32) = (off.0.parse().map_err(|_| bad())?, off.1.parse().map_err(|_| bad())?);
                    let (x, y) = ((x1 + x2) / 2.0 + dx, (y1 + y2) / 2.0 + dy);
                    let _ = write!(body, "<text class=\"mp-l\" x=\"{x}\" y=\"{y}\">{}</text>", esc(label)); // not prose
                }
            }
            _ => return Err(bad()),
        }
        body.push('\n');
    }
    if let Some(id) = notes.keys().next() {
        return Err(format!("map: a note on `{id}`, which is no box"));
    }
    let (w, h) = size.ok_or("map: no size")?;
    Ok(format!(
        "<svg class=\"map\"{side} width=\"{w}\" height=\"{h}\" style=\"--w:{w}\" viewBox=\"0 0 {w} {h}\" xmlns=\"http://www.w3.org/2000/svg\" role=\"img\" aria-label=\"{}\">\n<style>\n\
         .map{{--f-bg:#fff;--f-fg:#1f2328;--f-soft:#565c69;--f-line:#d0d7de;--f-new:#0b3d91}}\n\
         @media(prefers-color-scheme:dark){{.map{{--f-bg:#0d1117;--f-fg:#e6edf3;--f-soft:#9198a1;--f-line:#30363d;--f-new:#8fb3ff}}}}\n\
         .map text{{fill:var(--f-fg);font:13px system-ui,sans-serif}}.map .mp-t,.map .mp-u{{text-anchor:middle}}.map .mp-t{{font-weight:600}}.map .mp-u,.map .mp-h,.map .mp-l{{fill:var(--f-soft);font-size:11px}}\n\
         .map .mp-back{{fill:var(--f-bg)}}.map .mp-zone{{fill:none;stroke:var(--f-line)}}.map path{{fill:none;stroke:var(--f-soft);stroke-width:1.4}}.map .mp-tip{{fill:var(--f-soft);stroke:none}}\n\
         .map .mp-box rect{{--k:var(--f-soft);fill:var(--k);fill-opacity:.1;stroke:var(--f-line)}}.map .mp-data rect{{stroke:var(--f-soft)}}\n\
         .map .mp-chip .mp-t{{font-weight:400;font-size:11px}}.map .on .mp-box rect{{fill:var(--f-new);fill-opacity:.25;stroke:var(--f-new);stroke-width:2}}\n\
         </style>\n\
         <g><rect class=\"mp-back\" width=\"{w}\" height=\"{h}\" rx=\"8\"/>\n{body}</g>\n</svg>\n",
        esc(&alt)
    ))
}

#[cfg(test)]
mod tests {
    /// A box of the architecture leads to the heading about its part, so each anchor names a heading of the page.
    /// Seven parts once all led to one table, and a reader who clicked M mode never reached typesetting.
    #[test]
    fn every_box_leads_to_its_own_heading() {
        crate::at_root();
        let spec = std::fs::read_to_string("doc/src/wiki/how/arch.map").expect("the architecture");
        let page = std::fs::read_to_string("doc/src/wiki/how-satex-works.md.in").expect("the page");
        let slug = |h: &str| {
            let h = h.trim_start_matches('#').trim().to_lowercase();
            h.chars().filter(|c| c.is_alphanumeric() || *c == ' ' || *c == '-').collect::<String>().replace(' ', "-")
        };
        let heads: std::collections::BTreeSet<String> =
            page.lines().filter(|l| l.starts_with("## ") || l.starts_with("### ")).map(slug).collect();
        let anchors: Vec<&str> = spec.split_whitespace().filter_map(|w| w.strip_prefix('#')).collect();
        assert!(anchors.len() > 12, "the boxes lost their links");
        for a in &anchors {
            assert!(heads.contains(*a), "#{a} names no heading");
        }
        let parts = spec.lines().filter(|l| l.starts_with("box ") && l.contains(" data "));
        let to: Vec<&str> = parts.filter_map(|l| l.split(' ').nth(7)).filter(|a| *a != "-").collect();
        let distinct: std::collections::BTreeSet<&&str> = to.iter().collect();
        assert_eq!(distinct.len(), to.len(), "two parts of the record or the state lead to one place");
        assert!(super::svg(&spec).expect("a picture").contains("<a href=\"#groups\">"));
        assert!(super::svg("zone 1 2 3 4 a\n").is_err(), "a picture needs its size");
        let noted = "size 9 9\nsay a Reads \"x\"\nbox a data 1 2 3 4 - A\n";
        assert!(super::svg(noted).expect("a picture").contains("data-tip=\"Reads &quot;x&quot;\""));
        assert!(super::svg("size 9 9\nsay b no box\n").is_err(), "a note stands on a box");
    }
}
