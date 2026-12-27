//! pTeX (the pTeX manual): TeX with Japanese typesetting, kanji kept in EUC-JP.

use super::{
    Assumed, Dump, EngineDef, Entry, Format, Latexmk, Manual, PDFTEX, Props, Release, ReleaseMacros, TEX, Taken, eptex,
    pdftex, primitive, program,
};
use crate::engine::Kernel;
use crate::engine::builtins::FI;
use crate::engine::builtins::{
    CodeTable, Cond, Convert, Direction, LastItem, Material, ModeCmd, Primitive as P, PtexNumber, PtexText, Special,
    Syntax,
};
use crate::engine::kanji::Code;
use crate::engine::tex::RegKind;
use crate::text::Encoding;

const MANUAL: Manual = Manual::new("The pTeX manual", "ptex-manual");

pub const PTEX: EngineDef = EngineDef {
    name: "ptex",
    title: "pTeX",
    programs: &[program("ptex", Kernel::Plain).dvi()],
    includes: &[&TEX],
    primitives: PRIMITIVES,
    takes: &[
        Taken { from: &PDFTEX, names: pdftex::PORTABLE, manual: Some(&eptex::MANUAL) },
        Taken { from: &PDFTEX, names: &["tracingstacklevels"], manual: Some(&eptex::MANUAL) },
    ],
    manual: Some(&MANUAL),
    props: Props {
        encoding: Encoding::Euc,
        japanese: true,
        format: Format {
            program: "platex",
            bundle: "eptex",
            plain_ini: Some("ptex.ini"),
            dump: Dump { ini: "eptex", format: "platex" },
            latexmk: Latexmk { command: "latex", flag: "-pdfdvi" },
            ..TEX.props.format
        },
        release: Release {
            macros: Some(ReleaseMacros {
                version: "ptexversion",
                revision: "ptexrevision",
                banner: "\\the\\ptexminorversion|\\the\\uptexversion|\\uptexrevision|\\the\\epTeXversion",
            }),
            // TeX Live 2026's: `\ptexversion` and `\ptexrevision`, then `\ptexminorversion`, `\uptexversion`,
            // `\uptexrevision` and `\epTeXversion`.
            assumed: Assumed { version: 4, revision: ".2", banner: Some("1|2|.02|251130") },
        },
        ..TEX.props
    },
    ..EngineDef::EMPTY
};

const PRIMITIVES: &[Entry] = &[
    primitive("jcharwidowpenalty", P::IntegerParameter, "Penalty before the last kanji of a paragraph."),
    primitive("ptexlineendmode", P::IntegerParameter, "When the end of a line after a kanji is a space."),
    primitive("jfam", P::IntegerParameter, "Math family of kanji."),
    primitive("ptextracingfonts", P::IntegerParameter, "How much \\showbox tells of fonts."),
    primitive("ybaselineshift", P::DimenParameter, "Baseline shift of Latin text in horizontal writing."),
    primitive("tbaselineshift", P::DimenParameter, "Baseline shift of Latin text in vertical writing."),
    primitive("kanjiskip", P::GlueParameter { mu: false }, "Glue between two kanji."),
    primitive("xkanjiskip", P::GlueParameter { mu: false }, "Glue between kanji and Latin text."),
    primitive("autospacing", P::Command(Syntax::NoEffect), "Turns the automatic glue between kanji on."),
    primitive("noautospacing", P::Command(Syntax::NoEffect), "Turns the automatic glue between kanji off."),
    primitive(
        "autoxspacing",
        P::Command(Syntax::NoEffect),
        "Turns the automatic glue between kanji and Latin text on.",
    ),
    primitive(
        "noautoxspacing",
        P::Command(Syntax::NoEffect),
        "Turns the automatic glue between kanji and Latin text off.",
    ),
    primitive("inhibitglue", P::Command(Syntax::NoEffect), "Leaves out the glue the Japanese font puts here."),
    primitive("disinhibitglue", P::Command(Syntax::NoEffect), "Cancels an earlier \\inhibitglue."),
    primitive("showmode", P::Command(Syntax::NoEffect), "Shows the direction and spacing modes in the log."),
    primitive(
        "yoko",
        P::Command(Syntax::Direction(Direction::Yoko)),
        "Sets the list from left to right, for horizontal writing.",
    ),
    primitive("dtou", P::Command(Syntax::Direction(Direction::Dtou)), "Sets the list from bottom to top."),
    primitive(
        "tate",
        P::Command(Syntax::Direction(Direction::Tate)),
        "Sets the list from top to bottom, for vertical writing.",
    ),
    primitive("ifydir", P::If(Cond::Direction(Direction::Yoko)), "Whether the list is in horizontal writing."),
    primitive("ifybox", P::If(Cond::BoxDirection(Direction::Yoko)), "Whether a box was made in horizontal writing."),
    primitive("ifddir", P::If(Cond::Direction(Direction::Dtou)), "Whether the list goes from bottom to top."),
    primitive(
        "ifdbox",
        P::If(Cond::BoxDirection(Direction::Dtou)),
        "Whether a box was made in the direction of \\dtou.",
    ),
    primitive("iftdir", P::If(Cond::Direction(Direction::Tate)), "Whether the list is in vertical writing."),
    primitive("iftbox", P::If(Cond::BoxDirection(Direction::Tate)), "Whether a box was made in vertical writing."),
    primitive("ifmdir", P::If(Cond::Direction(Direction::Math)), "Whether the list is math in vertical writing."),
    primitive(
        "ifmbox",
        P::If(Cond::BoxDirection(Direction::Math)),
        "Whether a box was made in math of vertical writing.",
    ),
    primitive(
        "ifjfont",
        P::If(Cond::JapaneseFont { tate: false }),
        "Whether a font is a Japanese font for horizontal writing.",
    ),
    primitive(
        "iftfont",
        P::If(Cond::JapaneseFont { tate: true }),
        "Whether a font is a Japanese font for vertical writing.",
    ),
    primitive("prebreakpenalty", P::CharCode(CodeTable::PreBreak), "Penalty before a character, such as a full stop."),
    primitive(
        "postbreakpenalty",
        P::CharCode(CodeTable::PostBreak),
        "Penalty after a character, such as an opening bracket.",
    ),
    primitive("xspcode", P::CharCode(CodeTable::Xsp), "On which sides of a Latin character glue to kanji goes."),
    primitive(
        "inhibitxspcode",
        P::CharCode(CodeTable::InhibitXsp),
        "On which sides of a kanji no glue to Latin text goes.",
    ),
    primitive("kansujichar", P::CharCode(CodeTable::Kansuji), "The kanji for a digit in \\kansuji."),
    primitive("ptexversion", P::LastItem(LastItem::Ptex(PtexNumber::Version)), "Version of pTeX."),
    primitive("ptexminorversion", P::LastItem(LastItem::Ptex(PtexNumber::MinorVersion)), "Minor version of pTeX."),
    primitive("uptexversion", P::LastItem(LastItem::Ptex(PtexNumber::UptexVersion)), "Version of upTeX."),
    primitive("epTeXversion", P::LastItem(LastItem::Ptex(PtexNumber::EpVersion)), "Version of e-pTeX, a date."),
    primitive(
        "pagefistretch",
        P::LastItem(LastItem::Ptex(PtexNumber::PageStretch)),
        "Stretch of the page in the order below fil.",
    ),
    primitive("ptexrevision", P::Convert(Convert::Ptex(PtexText::Revision)), "Revision of pTeX."),
    primitive("uptexrevision", P::Convert(Convert::Ptex(PtexText::UptexRevision)), "Revision of upTeX."),
    primitive("kansuji", P::Convert(Convert::Ptex(PtexText::Kansuji)), "A number in kanji digits."),
    primitive("euc", P::Convert(Convert::Ptex(PtexText::From(Code::Euc))), "The character of an EUC-JP code."),
    primitive("sjis", P::Convert(Convert::Ptex(PtexText::From(Code::Sjis))), "The character of a Shift_JIS code."),
    primitive("jis", P::Convert(Convert::Ptex(PtexText::From(Code::Jis))), "The character of a JIS code."),
    primitive(
        "kuten",
        P::Convert(Convert::Ptex(PtexText::From(Code::Kuten))),
        "The character of a row and cell of JIS X 0208.",
    ),
    primitive("ucs", P::Convert(Convert::Ptex(PtexText::From(Code::Ucs))), "The character of a Unicode code."),
    primitive("tojis", P::Convert(Convert::Ptex(PtexText::To(Code::Jis))), "JIS code of a character."),
    primitive("toucs", P::Convert(Convert::Ptex(PtexText::To(Code::Ucs))), "Unicode code of a character."),
    primitive(
        "ptexfontname",
        P::Convert(Convert::Ptex(PtexText::FontName)),
        "Name of a Japanese font with its direction.",
    ),
    primitive("enablecjktoken", P::Command(Syntax::CjkToken(0)), "Reads characters past ASCII by their \\kcatcode."),
    primitive("disablecjktoken", P::Command(Syntax::CjkToken(1)), "Reads every character past ASCII as bytes."),
    primitive("forcecjktoken", P::Command(Syntax::CjkToken(2)), "Reads every character past ASCII as kanji."),
    primitive("jfont", P::FontDef, "Loads a Japanese font for horizontal writing."),
    primitive("tfont", P::FontDef, "Loads a Japanese font for vertical writing."),
    primitive("kcatcode", P::Special(Special::KcatCode), "Category of kanji: how a block of characters is read."),
    primitive("omathcode", P::Special(Special::OmegaCode), "Math code with 256 math families."),
    primitive("odelcode", P::Special(Special::OmegaCode), "Delimiter code with 256 math families."),
    primitive(
        "kchar",
        P::Mode(ModeCmd::Horizontal(Material::Char)),
        "Sets the character with the given code, a kanji too.",
    ),
    primitive("kchardef", P::RegisterDef(RegKind::Char), "Names a character by its code, a kanji too."),
    primitive(
        "omathchardef",
        P::Command(Syntax::UMathCharDef { num: true }),
        "Names a math character with 256 math families.",
    ),
    primitive("omathchar", P::Command(Syntax::Numbers(1)), "Math character with 256 math families."),
    primitive("omathaccent", P::Command(Syntax::Numbers(1)), "Math accent with 256 math families."),
    primitive("odelimiter", P::Command(Syntax::Numbers(1)), "Delimiter with 256 math families."),
    primitive("oradical", P::Command(Syntax::Numbers(1)), "Radical with 256 math families."),
    primitive(
        "epTeXinputencoding",
        P::Command(Syntax::InputEncoding { default: false }),
        "Sets the encoding the current file is read with.",
    ),
    primitive(
        "hfi",
        P::Mode(ModeCmd::Horizontal(Material::Fil(FI))),
        "Horizontal glue that stretches less than \\hfil.",
    ),
    primitive("vfi", P::Mode(ModeCmd::Vertical(Material::Fil(FI))), "Vertical glue that stretches less than \\vfil."),
    primitive("textbaselineshiftfactor", P::IntegerParameter, "Share of the baseline shift in math of text size.")
        .start(1000),
    primitive(
        "scriptbaselineshiftfactor",
        P::IntegerParameter,
        "Share of the baseline shift in subscripts and superscripts.",
    )
    .start(700),
    primitive(
        "scriptscriptbaselineshiftfactor",
        P::IntegerParameter,
        "Share of the baseline shift in second-order scripts.",
    )
    .start(500),
];
