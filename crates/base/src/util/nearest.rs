//! The known name a misspelled one means.

pub fn closest<'a>(name: &str, known: &'a [String]) -> Option<&'a str> {
    let near = near(name, known).into_iter();
    near.min_by_key(|&(d, k)| (d, k.len().abs_diff(name.len()), k)).map(|(_, k)| k)
}

/// The name a misspelled one means, and whether it is proven to: only then may a fix write it.
pub fn meant<'a>(name: &str, known: &'a [String]) -> Option<(&'a str, bool)> {
    let mut slips = known.iter().map(String::as_str).filter(|k| *k != name && slip(name, k));
    let only = slips.next().filter(|first| slips.all(|k| k == *first));
    only.map(|k| (k, true)).or_else(|| closest(name, known).map(|k| (k, false)))
}

/// Whether `a` can only be `b` mistyped. They hold the same words and numbers, apart from separators and at most one
/// word, which keeps its first letter and has a letter lost, added or swapped with its neighbour. What else differs
/// names another thing: a number or case tells items apart, a word of one or two letters is a tag (`a`, `ii`) with
/// nothing to spare, and a longer end of the name is a variant (`plot`, `plots`), unless a name of one word only
/// has its last letter struck twice (`textbff`): it counts no series, as `sec:xvii` does.
fn slip(a: &str, b: &str) -> bool {
    let (x, y) = (parts(a), parts(b));
    let differing: Vec<usize> = (0..x.len().min(y.len())).filter(|&i| x[i] != y[i]).collect();
    match differing[..] {
        _ if x.len() != y.len() => false,
        [] => true,
        [i] => mistyped(&x[i], &y[i], i + 1 == x.len(), x.len() == 1),
        _ => false,
    }
}

/// Runs of letters, runs of digits, and each other character that is no separator.
fn parts(name: &str) -> Vec<Vec<char>> {
    let mut parts: Vec<Vec<char>> = Vec::new();
    let mut before = None;
    for c in name.chars() {
        let kind = (c.is_alphabetic(), c.is_numeric());
        match parts.last_mut() {
            _ if matches!(c, ':' | '_' | '-' | '.' | ' ') => {}
            Some(part) if before == Some(kind) && kind != (false, false) => part.push(c),
            _ => parts.push(vec![c]),
        }
        before = (!matches!(c, ':' | '_' | '-' | '.' | ' ')).then_some(kind);
    }
    parts
}

fn mistyped(a: &[char], b: &[char], last: bool, alone: bool) -> bool {
    let (short, long) = if a.len() <= b.len() { (a, b) } else { (b, a) };
    if short.len() < 3 || short[0] != long[0] || !short.iter().chain(long).all(|c| c.is_alphabetic()) {
        return false;
    }
    let same = short.iter().zip(long).take_while(|(s, l)| s == l).count();
    match long.len() - short.len() {
        0 => {
            same + 1 < short.len()
                && short[same] == long[same + 1]
                && short[same + 1] == long[same]
                && short[same + 2..] == long[same + 2..]
        }
        1 => {
            let twice = alone && long[same] == long[same - 1];
            short[same..] == long[same + 1..] && (same < short.len() || !last || twice)
        }
        _ => false,
    }
}

/// The known names a misspelled one may mean, with the edits to each.
pub fn near<'a>(name: &str, known: &'a [String]) -> Vec<(usize, &'a str)> {
    let count = name.chars().count();
    let limit = (count / 4).max(1);
    known
        .iter()
        .filter(|k| k.as_str() != name)
        .filter(|k| k.chars().count().abs_diff(count) <= limit)
        .map(|k| (edits(name, k), k.as_str()))
        .filter(|&(d, k)| d <= limit || shuffled(name, k))
        .collect()
}

fn shuffled(a: &str, b: &str) -> bool {
    let letters = |s: &str| {
        let mut letters: Vec<char> = s.chars().skip(1).collect();
        letters.sort_unstable();
        (s.chars().next(), letters)
    };
    a.chars().all(char::is_alphabetic) && letters(a) == letters(b)
}

fn edits(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().flat_map(char::to_lowercase).collect();
    let b: Vec<char> = b.chars().flat_map(char::to_lowercase).collect();
    if a.len().abs_diff(b.len()) > 3 {
        return usize::MAX;
    }
    let mut d = vec![vec![0usize; b.len() + 1]; a.len() + 1];
    (0..=a.len()).for_each(|i| d[i][0] = i);
    (0..=b.len()).for_each(|j| d[0][j] = j);
    for i in 1..=a.len() {
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            d[i][j] = (d[i - 1][j] + 1).min(d[i][j - 1] + 1).min(d[i - 1][j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                d[i][j] = d[i][j].min(d[i - 2][j - 2] + 1);
            }
        }
    }
    d[a.len()][b.len()]
}

#[cfg(test)]
mod tests {
    use super::slip;

    #[test]
    fn only_a_slip_is_proven() {
        for (a, b) in [
            ("sec:intor", "sec:intro"),
            ("knut1984", "knuth1984"),
            ("itemze", "itemize"),
            ("graphix", "graphicx"),
            ("sectoin", "section"),
            ("sec_intro", "sec:intro"),
            ("mymacor", "mymacro"),
            ("textbff", "textbf"),
        ] {
            assert!(slip(a, b), "{a} {b}");
        }
        for (a, b) in [
            ("b", "a"),
            ("sec:b", "sec:a"),
            ("eq:12", "eq:21"),
            ("eq:1", "eq:2"),
            ("part:i", "part:ii"),
            ("iv", "vi"),
            ("plots", "plot"),
            ("sec:xvii", "sec:xvi"),
            ("sectio", "section"),
            ("align*", "align"),
            ("Alpha", "alpha"),
            ("fig:x", "sec:a"),
            ("knuth1985", "knuth1984"),
            ("cat", "car"),
            ("msmath", "amsmath"),
        ] {
            assert!(!slip(a, b), "{a} {b}");
        }
    }
}
