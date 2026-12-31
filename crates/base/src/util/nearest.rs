//! The known name a misspelled one means.

pub fn closest<'a>(name: &str, known: &'a [String]) -> Option<&'a str> {
    let near = near(name, known).into_iter();
    near.min_by_key(|&(d, k)| (d, k.len().abs_diff(name.len()), k)).map(|(_, k)| k)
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
