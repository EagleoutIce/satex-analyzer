//! The SaTeX knowledge base (`knowledge.md`): what the types
//! of arguments and the BibTeX styles are, for hover.

fn entries() -> impl Iterator<Item = (Vec<&'static str>, &'static str)> {
    include_str!("../data/knowledge.md").split("\n## ").map(|e| e.trim_start_matches("## ")).filter_map(|e| {
        let (head, body) = e.split_once('\n')?;
        Some((head.split(',').map(str::trim).collect(), body.trim()))
    })
}

pub fn topic(name: &str) -> Option<(&'static str, &'static str)> {
    entries().find(|(names, _)| names.contains(&name)).map(|(names, body)| (names[0], body))
}

pub fn about(names: &[String]) -> String {
    let mut seen = Vec::new();
    let mut out = String::new();
    for (title, body) in names.iter().filter_map(|n| topic(n)) {
        if !seen.contains(&title) {
            seen.push(title);
            let head = if title.starts_with('\\') { format!("About `{title}`") } else { format!("About *{title}*") };
            out.push_str(&format!("#### {head}\n\n{body}\n\n"));
        }
    }
    out
}
