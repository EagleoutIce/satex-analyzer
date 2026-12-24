//! The smallest document and chain of edits that still fail: whatever can go, goes ([`smallest`]).

use super::mutant::{Edit, Files, Mutant, apply};

/// `chain` without its `i`-th step, the later ones moved to where they then stand. `None` where one touches it.
fn without(chain: &[Mutant], i: usize) -> Option<Vec<Mutant>> {
    let back = super::session::inverse(&chain[i].edits);
    let mut gone = back;
    let mut out = chain[..i].to_vec();
    for m in &chain[i + 1..] {
        let edits = super::session::after(&m.edits, &gone)?;
        // what is taken out stands elsewhere once `m` is in
        gone = super::session::after(&gone, &m.edits)?;
        out.push(Mutant { edits, ..m.clone() });
    }
    Some(out)
}

/// `files` and `chain` without `len` bytes at `at` of `file`. `None` where an edit touches them.
fn cut(files: &Files, chain: &[Mutant], file: &str, mut at: usize, len: usize) -> Option<(Files, Vec<Mutant>)> {
    let mut files = files.clone();
    files.get_mut(file)?.replace_range(at..at + len, "");
    let mut out = chain.to_vec();
    for e in out.iter_mut().flat_map(|m| &mut m.edits).filter(|e| e.file == file) {
        if e.at + e.old.len() <= at {
            at = at + e.new.len() - e.old.len();
        } else if e.at >= at + len {
            e.at -= len;
        } else {
            return None;
        }
    }
    Some((files, out))
}

/// What `old` and `new` share at both ends, taken off.
pub(super) fn trimmed(e: &Edit) -> Edit {
    let same = |(a, b): &(char, char)| a == b;
    let head: usize = e.old.chars().zip(e.new.chars()).take_while(same).map(|(c, _)| c.len_utf8()).sum();
    let (old, new) = (&e.old[head..], &e.new[head..]);
    let tail: usize = old.chars().rev().zip(new.chars().rev()).take_while(same).map(|(c, _)| c.len_utf8()).sum();
    let (old, new) = (old[..old.len() - tail].to_string(), new[..new.len() - tail].to_string());
    Edit { file: e.file.clone(), at: e.at + head, old, new }
}

/// The smallest `files` and `chain` for which `fails` holds, as it does for those given: steps of the chain go
/// first, then what an edit keeps, then lines of the files, many at once before one by one.
pub fn smallest(files: &Files, chain: &[Mutant], fails: &dyn Fn(&Files, &[Mutant]) -> bool) -> (Files, Vec<Mutant>) {
    let (mut files, mut chain) = (files.clone(), chain.to_vec());
    let mut i = chain.len();
    while i > 0 {
        i -= 1;
        if chain.len() > 1
            && let Some(fewer) = without(&chain, i).filter(|c| fails(&files, c))
        {
            chain = fewer;
        }
    }
    let short: Vec<Mutant> = (chain.iter())
        .map(|m| Mutant { edits: m.edits.iter().map(trimmed).filter(|e| e.old != e.new).collect(), ..m.clone() })
        .collect();
    if short.iter().zip(&chain).any(|(a, b)| a.edits != b.edits) && fails(&files, &short) {
        chain = short;
    }
    for name in files.keys().cloned().collect::<Vec<_>>() {
        let mut size = files[&name].lines().count().max(1);
        while size > 0 {
            let (mut line, mut any) = (0, false);
            loop {
                let ends: Vec<usize> = files[&name].split_inclusive('\n').map(str::len).collect();
                if line >= ends.len() {
                    break;
                }
                let (at, to) = (ends[..line].iter().sum::<usize>(), (line + size).min(ends.len()));
                let len = ends[line..to].iter().sum();
                match cut(&files, &chain, &name, at, len).filter(|(f, c)| fails(f, c)) {
                    Some(less) => ((files, chain), any) = (less, true),
                    None => line += size,
                }
            }
            if !any || size == 1 {
                size /= 2;
            }
        }
    }
    (files, chain)
}

/// The texts after the whole chain.
pub fn applied(files: &Files, chain: &[Mutant]) -> Files {
    chain.iter().fold(files.clone(), |files, m| apply(&files, &m.edits))
}
