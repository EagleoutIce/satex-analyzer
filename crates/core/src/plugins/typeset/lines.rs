//! The lines of a paragraph as the run's breaker set them, mapped to characters.

use crate::analysis::facts::{LineEnd, Text};
#[cfg(test)]
use crate::engine::linebreak::{Breaking, Kp};

pub fn of_paragraph(
    text: &Text,
    shown: &[String],
    off: impl Fn(usize) -> bool,
    from: u32,
    to: u32,
) -> Option<Vec<String>> {
    let start = text.par_starts.iter().map(|s| s.0).find(|&s| (from..to).contains(&s))?;
    if (from..start).any(|i| !off(i as usize) && !shown[i as usize].trim().is_empty()) {
        return None;
    }
    let raw: Vec<char> = text.chars.chars().skip(start as usize).take((to - start) as usize).collect();
    let k = text.lines.partition_point(|l| l.0 <= start);
    let (mut lines, mut at) = (Vec::new(), start);
    for &(end, kind) in &text.lines[k..] {
        if kind == LineEnd::Unknown || end > to {
            return None;
        }
        let cut = (at..end)
            .rev()
            .find(|&i| !shown[i as usize].is_empty())
            .filter(|_| shown.get(end as usize).is_some_and(String::is_empty) && !off(end as usize));
        let (mut line, mut head) = (String::new(), true);
        for i in (at..end).filter(|&i| !off(i as usize)) {
            let g = shown[i as usize].as_str();
            head &= g.is_empty();
            match head || cut.is_some_and(|c| i >= c) {
                true => line.push(raw[(i - start) as usize]),
                false => line.push_str(g),
            }
        }
        let mut line = line.trim().to_string();
        if kind == LineEnd::Hyphen {
            line.push('-');
        }
        lines.push(line);
        at = end;
        if end == to {
            return Some(lines);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::linebreak::Broken;

    const PT: crate::engine::value::Scaled = 1 << 16;

    fn letter(c: char) -> Kp {
        Kp::Box { w: 5 * PT, h: 0, d: 0, chr: Some((1, c as u32)), lig: 0, line: None, kind: Default::default() }
    }

    fn space() -> Kp {
        Kp::Glue { w: 3 * PT, st: PT, sto: 0, sh: PT, sho: 0 }
    }

    fn line(at: usize) -> Broken {
        Broken { height: 0, depth: 0, excess: 0, natural: 0, disc: false, at, set: (0.0, 0) }
    }

    #[test]
    fn ends_count_characters_from_the_glue_before() {
        let items =
            vec![letter('a'), letter('b'), space(), letter('c'), letter('d'), space(), letter('e'), letter('f')];
        let chars = [1, 2, 3, 4, 5, 6, 7, 8];
        let mut broken = items.clone();
        broken.insert(7, Kp::Disc(Some((0, 0, 0)), 0, None));
        broken.extend([Kp::Penalty(10000), space()]);
        let b = Breaking {
            lines: vec![line(2), line(7), line(broken.len())],
            fit: 2,
            items: broken,
            points: vec![(7, 6, 1)],
            second: true,
        };
        assert_eq!(
            crate::engine::linebreak::line_ends(&items, &chars, &b, 0, 8),
            Some(vec![(3, LineEnd::Line), (7, LineEnd::Hyphen), (8, LineEnd::Line)])
        );
        assert_eq!(crate::engine::linebreak::line_ends(&items, &[8; 8], &b, 0, 8), None);
    }

    #[test]
    fn a_cut_ligature_shows_its_letters() {
        let text = Text {
            chars: crate::fixed::Letters("waffles".chars().collect()),
            par_starts: vec![(0, Default::default())],
            lines: vec![(3, LineEnd::Hyphen), (7, LineEnd::Line)],
            ..Text::default()
        };
        let shown: Vec<String> = ["w", "a", "ffl", "", "", "e", "s"].map(String::from).to_vec();
        assert_eq!(of_paragraph(&text, &shown, |_| false, 0, 7), Some(vec!["waf-".into(), "fles".into()]));
        let unknown = Text { lines: vec![(3, LineEnd::Unknown), (7, LineEnd::Line)], ..text };
        assert_eq!(of_paragraph(&unknown, &shown, |_| false, 0, 7), None);
    }
}
