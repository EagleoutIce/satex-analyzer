//! The known name a misspelled one means.

/// The known name nearest to a misspelled one: a typo, a swapped or missing
/// letter, or a different case, within a quarter of the name's length, or its letters in another order.
pub fn closest<'a>(name: &str, known: &'a [String]) -> Option<&'a str> {
    let count = name.chars().count();
    let limit = (count / 4).max(1);
    known
        .iter()
        .filter(|k| k.as_str() != name)
        // more than `limit` characters apart in length is more than `limit` edits
        .filter(|k| k.chars().count().abs_diff(count) <= limit)
        .map(|k| (edits(name, k), k))
        .filter(|&(d, k)| d <= limit || shuffled(name, k))
        .min_by_key(|&(d, k)| (d, k.len().abs_diff(name.len()), k.as_str()))
        .map(|(_, k)| k.as_str())
}

/// Whether `a` holds the letters of `b` in another order behind the same first one: `rtoo` for `root`.
fn shuffled(a: &str, b: &str) -> bool {
    let letters = |s: &str| {
        let mut letters: Vec<char> = s.chars().skip(1).collect();
        letters.sort_unstable();
        (s.chars().next(), letters)
    };
    a.chars().all(char::is_alphabetic) && letters(a) == letters(b)
}

/// The optimal string alignment distance: insertions, deletions,
/// substitutions and swaps of neighbours, a case change costing nothing.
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
