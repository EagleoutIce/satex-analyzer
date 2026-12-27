//! XeTeX (the XeTeX reference): native fonts, Unicode input and math.

use super::{
    Assumed, Dump, ETEX, EngineDef, Entry, Fonts, Format, Latexmk, Manual, MathCodes, PDFTEX, Prints, Props, Release,
    ReleaseMacros, pdftex, primitive, program, take,
};
use crate::engine::Kernel;
use crate::engine::builtins::{
    Cond, Convert, LastItem, Material, ModeCmd, Primitive as P, Special, Syntax, UMath, XeQuery,
};
use crate::text::Encoding;

const MANUAL: Manual = Manual::new("The XeTeX reference", "xetex-reference");

pub const XETEX: EngineDef = EngineDef {
    name: "xetex",
    title: "XeTeX",
    programs: &[
        program("xelatex", Kernel::Latex),
        program("xetex", Kernel::Plain),
        program("xelatex-dev", Kernel::Latex),
    ],
    includes: &[&ETEX],
    primitives: PRIMITIVES,
    takes: &[
        take(&PDFTEX, pdftex::PORTABLE),
        take(&PDFTEX, pdftex::UNPREFIXED),
        take(&PDFTEX, &["pdfpageheight", "pdfpagewidth", "pdflastxpos", "pdflastypos", "pdfsavepos"]),
    ],
    manual: Some(&MANUAL),
    props: Props {
        latex_choice: true,
        fonts: Fonts::System,
        encoding: Encoding::Utf8,
        prints: Prints::Unicode,
        math_codes: MathCodes::Xetex,
        format: Format {
            program: "xelatex",
            bundle: "xetex",
            latex_ini: Some("xelatex.ini"),
            plain_ini: Some("xetex.ini"),
            dump: Dump { ini: "xetex", format: "xelatex" },
            latexmk: Latexmk { command: "xelatex", flag: "-xelatex" },
            ..ETEX.props.format
        },
        release: Release {
            macros: Some(ReleaseMacros { version: "XeTeXversion", revision: "XeTeXrevision", banner: "" }),
            // XeTeX 0.999998
            assumed: Assumed { version: 0, revision: ".999998", banner: None },
        },
        ..ETEX.props
    },
    ..EngineDef::EMPTY
};

const PRIMITIVES: &[Entry] = &[
    primitive(
        "Uchar",
        P::Convert(Convert::Uchar { catcode: false }),
        "Typesets the Unicode character with a given number.",
    ),
    primitive(
        "Ucharcat",
        P::Convert(Convert::Uchar { catcode: true }),
        "Typesets a character with a given number and category.",
    ),
    primitive(
        "Umathcode",
        P::Special(Special::UCode { math: true, num: false }),
        "Math code of a character in Unicode math.",
    ),
    primitive(
        "Umathcodenum",
        P::Special(Special::UCode { math: true, num: true }),
        "Math code of a character, as a number.",
    )
    .math_code(),
    primitive(
        "Udelcode",
        P::Special(Special::UCode { math: false, num: false }),
        "Delimiter code of a Unicode character.",
    ),
    primitive(
        "Udelcodenum",
        P::Special(Special::UCode { math: false, num: true }),
        "Delimiter code of a character, as a number.",
    ),
    primitive("Umathchardef", P::Command(Syntax::UMathCharDef { num: false }), "Defines a name for a math character."),
    primitive(
        "Umathcharnumdef",
        P::Command(Syntax::UMathCharDef { num: true }),
        "Defines a name for a math character number.",
    )
    .math_code(),
    primitive("Umathchar", P::Command(Syntax::Numbers(3)), "Math character given by class, family and slot.")
        .math_only(),
    primitive("Umathcharnum", P::Command(Syntax::Numbers(1)), "Math character given as a single number.").math_only(),
    primitive("Udelimiter", P::Command(Syntax::Numbers(3)), "Math delimiter given by class, family and slot.")
        .math_only(),
    primitive(
        "Uradical",
        P::Command(Syntax::UMath(UMath::Radical { root: false })),
        "Draws a radical with given delimiter.",
    )
    .math_only(),
    primitive("Umathaccent", P::Command(Syntax::MathAccent), "Puts an accent over math in Unicode math.").math_only(),
    primitive("ifprimitive", P::If(Cond::Primitive), "Tests whether a name still has its primitive meaning."),
    primitive("primitive", P::Convert(Convert::Primitive), "Uses a name's original primitive meaning."),
    primitive("normaldeviate", P::Convert(Convert::NormalDeviate), "Random number with a normal distribution."),
    primitive("uniformdeviate", P::Convert(Convert::UniformDeviate), "Random integer below a bound."),
    primitive("randomseed", P::LastItem(LastItem::RandomSeed), "Seed of the random number generator."),
    primitive("setrandomseed", P::Command(Syntax::Number), "Sets the seed of the random generator."),
    primitive("suppressfontnotfounderror", P::IntegerParameter, "Silences missing font errors."),
    primitive("strcmp", P::Convert(Convert::StrCmp), "Compares two strings."),
    primitive("filesize", P::Convert(Convert::FileSize), "Size of a file in bytes."),
    primitive("filemoddate", P::Convert(Convert::FileModDate), "Modification date of a file."),
    primitive("filedump", P::Convert(Convert::FileDump), "Dumps part of a file as hexadecimal."),
    primitive("mdfivesum", P::Convert(Convert::MdFiveSum), "MD5 checksum of a string or file."),
    primitive("creationdate", P::Convert(Convert::CreationDate), "Date and time the job started, as text."),
    primitive("elapsedtime", P::LastItem(LastItem::ElapsedTime), "Time since the job or the last timer reset."),
    primitive("shellescape", P::LastItem(LastItem::ShellEscape), "Whether shell commands may be run."),
    primitive("resettimer", P::Command(Syntax::NoEffect), "Resets the timer for \\elapsedtime."),
    primitive("XeTeXversion", P::LastItem(LastItem::XetexVersion), "Version number of XeTeX."),
    primitive("XeTeXmathcode", P::Special(Special::UCode { math: true, num: false }), "Math code of a character.")
        .alias("Umathcode"),
    primitive(
        "XeTeXmathcodenum",
        P::Special(Special::UCode { math: true, num: true }),
        "Math code of a character, as a number.",
    )
    .alias("Umathcodenum")
    .math_code(),
    primitive("XeTeXdelcode", P::Special(Special::UCode { math: false, num: false }), "Delimiter code of a character.")
        .alias("Udelcode"),
    primitive(
        "XeTeXdelcodenum",
        P::Special(Special::UCode { math: false, num: true }),
        "Delimiter code of a character, as a number.",
    )
    .alias("Udelcodenum"),
    primitive(
        "XeTeXmathchardef",
        P::Command(Syntax::UMathCharDef { num: false }),
        "Defines a name for a math character.",
    )
    .alias("Umathchardef"),
    primitive(
        "XeTeXmathcharnumdef",
        P::Command(Syntax::UMathCharDef { num: true }),
        "Defines a name for a math character number.",
    )
    .alias("Umathcharnumdef")
    .math_code(),
    primitive("XeTeXmathchar", P::Command(Syntax::Numbers(3)), "Math character given by class, family and slot.")
        .alias("Umathchar"),
    primitive("XeTeXmathcharnum", P::Command(Syntax::Numbers(1)), "Math character given as a single number.")
        .alias("Umathcharnum"),
    primitive("XeTeXdelimiter", P::Command(Syntax::Numbers(3)), "Math delimiter given by class, family and slot.")
        .alias("Udelimiter"),
    primitive("XeTeXradical", P::Command(Syntax::UMath(UMath::Radical { root: false })), "Draws a radical sign.")
        .alias("Uradical"),
    primitive("XeTeXmathaccent", P::Command(Syntax::MathAccent), "Puts an accent over math.").alias("Umathaccent"),
    primitive("XeTeXrevision", P::Convert(Convert::XetexRevision), "Revision string of XeTeX."),
    primitive("XeTeXdashbreakstate", P::IntegerParameter, "Allows line breaks after dashes."),
    primitive("XeTeXgenerateactualtext", P::IntegerParameter, "Adds ActualText entries to PDF output."),
    primitive("XeTeXinputnormalization", P::IntegerParameter, "Unicode normalization applied to input."),
    primitive("XeTeXinterchartokenstate", P::IntegerParameter, "Switches inter-character tokens on or off."),
    primitive("XeTeXinterwordspaceshaping", P::IntegerParameter, "Controls shaping of interword spaces."),
    primitive("XeTeXlinebreakpenalty", P::IntegerParameter, "Penalty at a locale-driven break."),
    primitive("XeTeXprotrudechars", P::IntegerParameter, "Enables margin protrusion of characters."),
    primitive("XeTeXtracingfonts", P::IntegerParameter, "Reports fonts as they are loaded."),
    primitive("XeTeXupwardsmode", P::IntegerParameter, "Sets the vertical text flow direction."),
    primitive("XeTeXuseglyphmetrics", P::IntegerParameter, "Uses glyph metrics for sizes."),
    primitive("XeTeXlinebreakskip", P::GlueParameter { mu: false }, "Glue at a locale-driven break."),
    primitive("XeTeXlinebreaklocale", P::Command(Syntax::FileName), "Locale used for line breaking."),
    primitive(
        "XeTeXinputencoding",
        P::Command(Syntax::InputEncoding { default: false }),
        "Input encoding of the current file.",
    ),
    primitive(
        "XeTeXdefaultencoding",
        P::Command(Syntax::InputEncoding { default: true }),
        "Default input encoding of the next files.",
    ),
    primitive("XeTeXpicfile", P::Command(Syntax::PicFile), "Includes a picture file."),
    primitive("XeTeXpdffile", P::Command(Syntax::PicFile), "Includes pages of a PDF file."),
    primitive("XeTeXpdfpagecount", P::LastItem(LastItem::PdfPageCount), "Number of pages of a PDF file."),
    primitive("XeTeXglyph", P::Mode(ModeCmd::Horizontal(Material::Glyph)), "Typesets a glyph by its index."),
    primitive("XeTeXcharclass", P::Special(Special::CharClass), "Inter-character class of a character."),
    primitive(
        "XeTeXinterchartoks",
        P::Special(Special::InterCharToks),
        "Tokens inserted between characters of two classes.",
    ),
    primitive("XeTeXfonttype", P::LastItem(LastItem::Xetex(XeQuery::FontType)), "Technology of the current font."),
    primitive(
        "XeTeXfirstfontchar",
        P::LastItem(LastItem::Xetex(XeQuery::FirstFontChar)),
        "First character of the font.",
    ),
    primitive("XeTeXlastfontchar", P::LastItem(LastItem::Xetex(XeQuery::LastFontChar)), "Last character of the font."),
    primitive("XeTeXcountglyphs", P::LastItem(LastItem::Xetex(XeQuery::CountGlyphs)), "Number of glyphs in a font."),
    primitive(
        "XeTeXcountvariations",
        P::LastItem(LastItem::Xetex(XeQuery::CountVariations)),
        "Number of variation axes of a font.",
    ),
    primitive(
        "XeTeXcountfeatures",
        P::LastItem(LastItem::Xetex(XeQuery::CountFeatures)),
        "Number of features of a font.",
    ),
    primitive("XeTeXvariation", P::LastItem(LastItem::Xetex(XeQuery::Variation)), "Value of a variation axis."),
    primitive(
        "XeTeXvariationmin",
        P::LastItem(LastItem::Xetex(XeQuery::VariationMin)),
        "Smallest value of a variation axis.",
    ),
    primitive(
        "XeTeXvariationmax",
        P::LastItem(LastItem::Xetex(XeQuery::VariationMax)),
        "Largest value of a variation axis.",
    ),
    primitive(
        "XeTeXvariationdefault",
        P::LastItem(LastItem::Xetex(XeQuery::VariationDefault)),
        "Default value of a variation axis.",
    ),
    primitive("XeTeXfeaturecode", P::LastItem(LastItem::Xetex(XeQuery::FeatureCode)), "Feature code of a font."),
    primitive(
        "XeTeXcountselectors",
        P::LastItem(LastItem::Xetex(XeQuery::CountSelectors)),
        "Number of selectors of a feature.",
    ),
    primitive(
        "XeTeXselectorcode",
        P::LastItem(LastItem::Xetex(XeQuery::SelectorCode)),
        "Selector code of a font feature.",
    ),
    primitive(
        "XeTeXisexclusivefeature",
        P::LastItem(LastItem::Xetex(XeQuery::IsExclusiveFeature)),
        "Tests whether a feature is exclusive.",
    ),
    primitive(
        "XeTeXisdefaultselector",
        P::LastItem(LastItem::Xetex(XeQuery::IsDefaultSelector)),
        "Tests whether a selector is the default.",
    ),
    primitive(
        "XeTeXfindvariationbyname",
        P::LastItem(LastItem::Xetex(XeQuery::FindVariationByName)),
        "Looks up a variation axis by name.",
    ),
    primitive(
        "XeTeXfindfeaturebyname",
        P::LastItem(LastItem::Xetex(XeQuery::FindFeatureByName)),
        "Looks up a font feature by name.",
    ),
    primitive(
        "XeTeXfindselectorbyname",
        P::LastItem(LastItem::Xetex(XeQuery::FindSelectorByName)),
        "Looks up a feature selector by name.",
    ),
    primitive(
        "XeTeXOTcountscripts",
        P::LastItem(LastItem::Xetex(XeQuery::OtCountScripts)),
        "Number of OpenType scripts of the font.",
    ),
    primitive(
        "XeTeXOTcountlanguages",
        P::LastItem(LastItem::Xetex(XeQuery::OtCountLanguages)),
        "Number of OpenType languages of a script.",
    ),
    primitive(
        "XeTeXOTcountfeatures",
        P::LastItem(LastItem::Xetex(XeQuery::OtCountFeatures)),
        "Number of OpenType features of a script and language.",
    ),
    primitive("XeTeXOTscripttag", P::LastItem(LastItem::Xetex(XeQuery::OtScriptTag)), "OpenType script tag by index."),
    primitive(
        "XeTeXOTlanguagetag",
        P::LastItem(LastItem::Xetex(XeQuery::OtLanguageTag)),
        "OpenType language tag by index.",
    ),
    primitive(
        "XeTeXOTfeaturetag",
        P::LastItem(LastItem::Xetex(XeQuery::OtFeatureTag)),
        "OpenType feature tag by index.",
    ),
    primitive(
        "XeTeXcharglyph",
        P::LastItem(LastItem::Xetex(XeQuery::CharGlyph)),
        "Glyph index of a character in the current font.",
    ),
    primitive("XeTeXglyphindex", P::LastItem(LastItem::Xetex(XeQuery::GlyphIndex)), "Glyph index by glyph name."),
    primitive("XeTeXglyphbounds", P::LastItem(LastItem::Xetex(XeQuery::GlyphBounds)), "Bounding box of a glyph."),
    primitive("XeTeXvariationname", P::Convert(Convert::Xetex(XeQuery::VariationName)), "Name of a variation axis."),
    primitive("XeTeXfeaturename", P::Convert(Convert::Xetex(XeQuery::FeatureName)), "Name of a font feature."),
    primitive("XeTeXglyphname", P::Convert(Convert::Xetex(XeQuery::GlyphName)), "Glyph name by index."),
    primitive("XeTeXselectorname", P::Convert(Convert::Xetex(XeQuery::SelectorName)), "Name of a feature selector."),
    primitive("XeTeXhyphenatablelength", P::IntegerParameter, "Longest word length that may be hyphenated.").start(63),
];
