use super::super::snapshot::{self, Arg, Node, Package};
use super::{Cx, TypePlugin, page, span, tagging};
use serde_json::{Value as Json, json};

pub(super) struct Information;

const PAGE: [(&str, &str, &str); 4] = [
    ("title", "title", ""),
    ("subtitle", "subtitle", ""),
    ("author", "author", "A. Name \\and B. Name"),
    ("date", "date", "\\today"),
];
const PDF: [(&str, &str); 4] =
    [("pdftitle", "title"), ("pdfauthor", "author"), ("pdfsubject", "subject"), ("pdfkeywords", "keywords")];

impl TypePlugin for Information {
    meta!(
        information,
        "widget",
        &[],
        &["lens", "manage", "hover"],
        "the document's title, author and date, the PDF's properties, its language and standard"
    );
    fn opened_by(&self) -> Option<(&'static [&'static str], &'static str)> {
        Some((&["title", "hypersetup"], "Document information…"))
    }
    fn use_lines(&self, cx: &Cx) -> Vec<u32> {
        let text = cx.doc.body();
        let first = |name: &str| page::calls(text, name, 0, text.len()).into_iter().next();
        match first("title").or_else(|| first("hypersetup")) {
            Some(_) => Vec::new(),
            None => first("documentclass").map(|c| cx.doc.pos(c.0).line).into_iter().collect(),
        }
    }
    fn has_manager(&self, cx: &Cx) -> bool {
        places(cx).is_some()
    }
    fn manages(&self) -> Option<&'static str> {
        Some("document information")
    }
    fn manage(&self, cx: &Cx) -> Option<Json> {
        let (class, begin) = places(cx)?;
        let mut items = vec![title_page(cx, begin)?, properties(cx, begin)];
        items.push(tagging::document(cx, crate::analysis::tagging::of(cx.analysis), class));
        items[2]["title"] = json!("Language, standard, tagging");
        Some(json!({
            "title": "Document information",
            "sections": [{ "kind": "records", "placeholder": "Search the document's information", "items": items, "focus": "Title page" }],
        }))
    }
}

fn places(cx: &Cx) -> Option<(usize, usize)> {
    let text = cx.doc.body();
    let class = page::calls(text, "documentclass", 0, text.len()).into_iter().next()?.0;
    let file = super::super::type_at::file_of(cx.analysis, cx.path)?;
    let begins = page::calls(text, "begin", class, text.len());
    let begin = begins.into_iter().find(|c| c.1.first().is_some_and(|g| &text[g.inner.clone()] == "document"))?.0;
    let line = text[..begin].rfind('\n').map_or(0, |n| n + 1);
    let at = if line > class { line } else { begin };
    (file == cx.analysis.main_file).then_some((class, at))
}

fn record(cx: &Cx, title: &str, said: &[String], at: Option<usize>, form: Json, search: &str) -> Json {
    json!({
        "title": title,
        "detail": if said.is_empty() { "nothing set".to_string() } else { said.join(" · ") },
        "search": search,
        "facets": { "kind": "document" },
        "sites": super::sites(at.map(|at| (cx.path, cx.doc.pos(at).line))),
        "forms": [form],
    })
}

fn title_page(cx: &Cx, begin: usize) -> Option<Json> {
    let text = cx.doc.body();
    let new = span(cx.doc, begin, begin).start;
    let (mut nodes, mut fills, mut fields, mut said) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let mut first = None;
    for (name, label, example) in PAGE.into_iter().filter(|(n, ..)| cx.analysis.defined(n)) {
        let at = page::calls(text, name, 0, text.len()).pop().map(|c| c.0);
        let written = at.and_then(|at| snapshot::read(cx.doc, at, &[], false));
        let node = written.unwrap_or_else(|| Node::call(name, &[""], new));
        let Some(arg) = node.args.iter().position(|a| a.open == '{') else { continue };
        let value = node.args[arg].text.clone();
        if !value.trim().is_empty() {
            said.push(value.split_whitespace().collect::<Vec<_>>().join(" "));
        }
        first = first.or(at);
        fields.push(json!({ "name": name, "label": label, "value": value, "placeholder": example, "check": ["tex"] }));
        fills.push((name, nodes.len(), Some(arg), None));
        nodes.push(node);
    }
    let form = json!({ "title": "Save", "fields": fields, "print": snapshot::form(&nodes, &fills),
                       "note": "\\maketitle prints them. An empty field without a call writes nothing." });
    (!nodes.is_empty()).then(|| record(cx, "Title page", &said, first, form, "title page author date maketitle"))
}

fn properties(cx: &Cx, begin: usize) -> Json {
    let text = cx.doc.body();
    let keys = |n: &Node| snapshot::list(n).iter().filter(|k| PDF.iter().any(|p| p.0 == k.key)).count();
    let calls = page::calls(text, "hypersetup", 0, text.len()).into_iter();
    let written = calls.filter_map(|c| Some((c.0, snapshot::read(cx.doc, c.0, &[0], false)?)));
    let written = written.rev().max_by_key(|(_, n)| keys(n));
    let at = written.as_ref().map(|w| w.0);
    let node = written.map(|w| w.1).unwrap_or_else(|| Node {
        package: Some(Package { name: "hyperref".into(), options: String::new() }),
        ..Node::new_call("hypersetup", vec![Arg::keys('{', Vec::new())], span(cx.doc, begin, begin).start)
    });
    let given = |key: &str| {
        let field = key.strip_prefix("pdf");
        cx.analysis.metadata.iter().rev().find(|m| field == Some(m.field)).map(|m| m.text.clone())
    };
    let value = |key: &str| snapshot::list(&node).iter().find(|k| k.key == key).and_then(|k| k.value.clone());
    let fields: Vec<Json> = PDF
        .iter()
        .map(|(key, label)| {
            json!({ "name": key, "label": label, "value": value(key).unwrap_or_default(),
                    "placeholder": given(key).unwrap_or_default(), "check": ["tex"] })
        })
        .collect();
    let said: Vec<String> = PDF.iter().filter_map(|(key, _)| value(key)).collect();
    let fills: Vec<snapshot::Fill> = PDF.iter().map(|(key, _)| (*key, 0, Some(0), Some(*key))).collect();
    let form = json!({ "title": "Save", "fields": fields, "print": snapshot::form(std::slice::from_ref(&node), &fills),
                       "note": "Viewers and search engines read these. Written into \\hypersetup." });
    record(cx, "PDF properties", &said, at, form, "pdf properties title author subject keywords hypersetup metadata")
}
