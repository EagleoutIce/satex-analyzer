use serde_json::json;

use super::{Context, Output};
use crate::engine::tex::{CatcodeTable, Interner, Mouth, Tok};
use crate::queries::query::Record;

pub fn run(context: &Context) -> Result<Output, String> {
    let mut interner = Interner::default();
    let catcodes = CatcodeTable::latex();
    // bytes for `tex` and `pdftex`, as the engine reads them
    let source = crate::engine::source::recode(context.source);
    let mut mouth = Mouth::new(&source, 0);
    let text = crate::text::Text::new(context.source.to_string());
    let col = |s: crate::engine::tex::Span| text.code_point_col(crate::text::Pos::new(s.line, s.col)).unwrap_or(s.col);
    let mut out = Vec::new();
    while let Some(token) = mouth.next(&catcodes, &mut interner) {
        let mut record = Record::new();
        record.insert("line".into(), json!(token.span.line));
        record.insert("col".into(), json!(col(token.span)));
        match token.tok {
            Tok::Cs(sym) => {
                record.insert("kind".into(), json!("cs"));
                record.insert("name".into(), json!(format!("\\{}", interner.name(sym))));
            }
            Tok::Chr(c, cat) => {
                record.insert("kind".into(), json!("char"));
                record.insert("name".into(), json!(c.to_string()));
                record.insert("detail".into(), json!(format!("cat {}", cat as u8)));
            }
            Tok::Param(n) => {
                record.insert("kind".into(), json!("param"));
                record.insert("name".into(), json!(format!("#{n}")));
            }
        }
        out.push(record);
    }
    Ok(Output::Records(out))
}
