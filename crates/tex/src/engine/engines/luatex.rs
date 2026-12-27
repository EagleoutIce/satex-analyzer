//! LuaTeX (the LuaTeX reference manual): Lua, Unicode math and its own backend commands.

use super::{
    Assumed, Dump, ETEX, Engine, EngineDef, Entry, Fonts, Format, Latexmk, Lua, Manual, MathCodes, PDFTEX, Pdf, Prints,
    Props, Release, ReleaseMacros, XETEX, pdftex, primitive, program, take,
};
use crate::engine::Kernel;
use crate::engine::builtins::{
    BoxCmd, Combine, Cond, Convert, FontParam, INCH, LanguageNumber, LastItem, LuaOp, Material, ModeCmd, PdfOp,
    Primitive as P, Special, Syntax, TextOf, UMath,
};
use crate::engine::tex::RegKind;
use crate::engine::umath::{MathParam, spacing};
use crate::text::Encoding;

const MANUAL: Manual = Manual::new("The LuaTeX reference manual", "luatex");

pub const LUATEX: EngineDef = EngineDef {
    name: "luatex",
    title: "LuaTeX",
    programs: &[
        program("lualatex", Kernel::Latex),
        program("luatex", Kernel::Plain),
        program("lualatex-dev", Kernel::Latex),
        program("dvilualatex", Kernel::Latex).dvi(),
        program("dviluatex", Kernel::Plain).dvi(),
        program("dvilualatex-dev", Kernel::Latex).dvi(),
        program("context", Kernel::Context),
        program("contextjit", Kernel::Context),
        program("luametatex", Kernel::Context),
        program("mtxrun", Kernel::Context),
    ],
    includes: &[&ETEX],
    primitives: PRIMITIVES,
    takes: &[
        take(&PDFTEX, pdftex::PORTABLE),
        take(&PDFTEX, pdftex::UNPREFIXED),
        take(&PDFTEX, &["efcode", "quitvmode", "letterspacefont"]),
        take(
            &XETEX,
            &[
                "Uchar",
                "Umathcode",
                "Umathcodenum",
                "Udelcode",
                "Udelcodenum",
                "Umathchardef",
                "Umathcharnumdef",
                "Umathchar",
                "Umathcharnum",
                "Udelimiter",
                "Uradical",
                "Umathaccent",
                "ifprimitive",
                "primitive",
                "normaldeviate",
                "uniformdeviate",
                "randomseed",
                "setrandomseed",
                "suppressfontnotfounderror",
            ],
        ),
    ],
    lacks: &["TeXXeTstate", "beginL", "beginR", "endL", "endR", "tracingstacklevels"],
    manual: Some(&MANUAL),
    props: Props {
        latex_choice: true,
        fonts: Fonts::Luaotfload,
        encoding: Encoding::Lua,
        prints: Prints::All,
        math_codes: MathCodes::Luatex,
        lua: Some(Lua {
            jit: false,
            harfbuzz: false,
            sets: &[
                ("core", "directlua"),
                ("etex", "partokenname eTeXVersion eTeXminorversion ignoreprimitiveerror partokencontext"),
                (
                    "tex",
                    "showstream Uleft Umiddle Uright deferred hpack vpack tpack boundary protrusionboundary \
                   wordboundary glet firstvalidlanguage middle exhyphenchar",
                ),
            ],
        }),
        format: Format {
            program: "lualatex",
            bundle: "luatex",
            latex_ini: Some("lualatex.ini"),
            plain_ini: Some("luatex.ini"),
            picks_build: true,
            dump: Dump { ini: "luatex", format: "lualatex" },
            latexmk: Latexmk { command: "lualatex", flag: "-lualatex" },
        },
        release: Release {
            macros: Some(ReleaseMacros {
                version: "luatexversion",
                revision: "luatexrevision",
                banner: "\\luatexbanner",
            }),
            // LuaTeX 1.24.0
            assumed: Assumed { version: 124, revision: "0", banner: None },
        },
        pdf: Pdf { marks_spaces: true, microtype: Some(["protrudechars", "adjustspacing"]) },
        ..ETEX.props
    },
    ..EngineDef::EMPTY
};

// Other builds of LuaTeX: the same primitives.
pub const LUAHBTEX: EngineDef = EngineDef {
    name: "luahbtex",
    title: "LuaHBTeX",
    programs: &[program("luahbtex", Kernel::Plain)],
    includes: &[&LUATEX],
    build_of: Some(Engine::LuaTeX),
    props: Props {
        latex_choice: false,
        lua: Some(Lua { jit: false, harfbuzz: true, sets: &[] }),
        format: Format {
            picks_build: false,
            dump: Dump { ini: "luahbtex", format: "lualatex" },
            ..LUATEX.props.format
        },
        ..LUATEX.props
    },
    ..EngineDef::EMPTY
};

pub const LUAJITTEX: EngineDef = EngineDef {
    name: "luajittex",
    title: "LuajitTeX",
    programs: &[program("luajittex", Kernel::Plain)],
    includes: &[&LUATEX],
    build_of: Some(Engine::LuaTeX),
    props: Props {
        latex_choice: false,
        lua: Some(Lua { jit: true, harfbuzz: false, sets: &[] }),
        format: Format {
            picks_build: false,
            dump: Dump { ini: "luajittex", format: "lualatex" },
            ..LUATEX.props.format
        },
        ..LUATEX.props
    },
    ..EngineDef::EMPTY
};

pub const LUAJITHBTEX: EngineDef = EngineDef {
    name: "luajithbtex",
    title: "LuajitHBTeX",
    programs: &[program("luajithbtex", Kernel::Plain)],
    includes: &[&LUATEX],
    build_of: Some(Engine::LuaTeX),
    props: Props {
        latex_choice: false,
        lua: Some(Lua { jit: true, harfbuzz: true, sets: &[] }),
        format: Format {
            picks_build: false,
            dump: Dump { ini: "luajithbtex", format: "lualatex" },
            ..LUATEX.props.format
        },
        ..LUATEX.props
    },
    ..EngineDef::EMPTY
};

const PRIMITIVES: &[Entry] = &[
    primitive("suppresslongerror", P::IntegerParameter, "Silences errors about missing \\long."),
    primitive("suppressmathparerror", P::IntegerParameter, "Silences errors about \\par in math."),
    primitive("suppressoutererror", P::IntegerParameter, "Silences errors about \\outer macros."),
    primitive("outputmode", P::IntegerParameter, "Selects DVI or PDF output."),
    primitive("luatexversion", P::LastItem(LastItem::LuatexVersion), "Version number of LuaTeX."),
    primitive("directlua", P::Lua(LuaOp::Direct), "Runs Lua code at once."),
    primitive("latelua", P::Lua(LuaOp::Late), "Runs Lua code when the node is shipped out."),
    primitive("luaescapestring", P::Lua(LuaOp::Escape), "Escapes a string for use inside Lua code."),
    primitive("initcatcodetable", P::Lua(LuaOp::InitCatcodes), "Sets a category code table to its initial state."),
    primitive("savecatcodetable", P::Lua(LuaOp::SaveCatcodes), "Saves the current category codes in a table."),
    primitive("catcodetable", P::Lua(LuaOp::SelectCatcodes), "Selects a saved category code table."),
    primitive(
        "luafunction",
        P::Lua(LuaOp::Call { bytecode: false, protected: false }),
        "Calls a numbered Lua function.",
    ),
    primitive(
        "luafunctioncall",
        P::Lua(LuaOp::Call { bytecode: false, protected: true }),
        "Calls a numbered Lua function.",
    ),
    primitive("luabytecode", P::Lua(LuaOp::Call { bytecode: true, protected: false }), "Lua bytecode register."),
    primitive(
        "luabytecodecall",
        P::Lua(LuaOp::Call { bytecode: true, protected: true }),
        "Calls a Lua bytecode register.",
    ),
    primitive("lateluafunction", P::Lua(LuaOp::LateCall), "Runs a Lua function when the node is shipped out."),
    primitive("luadef", P::Lua(LuaOp::Def), "Defines a name for a Lua function."),
    primitive("attribute", P::Register(RegKind::Attribute), "Value of a node attribute register."),
    primitive("attributedef", P::RegisterDef(RegKind::Attribute), "Gives a name to a node attribute register."),
    primitive("csstring", P::Text(TextOf::String), "Gives the name of a control sequence as characters."),
    primitive(
        "scantextokens",
        P::ScanTokens { text: true },
        "Reads tokens as if they came from a file, without an end-of-file check.",
    ),
    primitive(
        "Usuperscript",
        P::Command(Syntax::UMath(UMath::Script { sup: true })),
        "Typesets the next math item as a superscript.",
    )
    .math_only(),
    primitive(
        "Usubscript",
        P::Command(Syntax::UMath(UMath::Script { sup: false })),
        "Typesets the next math item as a subscript.",
    )
    .math_only(),
    primitive(
        "Unosuperscript",
        P::Command(Syntax::UMath(UMath::NoScript)),
        "Sets a superscript in the style of its base, not a smaller one.",
    )
    .math_only(),
    primitive(
        "Unosubscript",
        P::Command(Syntax::UMath(UMath::NoScript)),
        "Sets a subscript in the style of its base, not a smaller one.",
    )
    .math_only(),
    primitive("Uroot", P::Command(Syntax::UMath(UMath::Radical { root: true })), "Draws a radical with a degree.")
        .math_only(),
    primitive(
        "Uoverdelimiter",
        P::Command(Syntax::UMath(UMath::Along { list: true })),
        "Draws a delimiter over math material.",
    )
    .math_only(),
    primitive(
        "Uunderdelimiter",
        P::Command(Syntax::UMath(UMath::Along { list: true })),
        "Draws a delimiter under math material.",
    )
    .math_only(),
    primitive(
        "Udelimiterover",
        P::Command(Syntax::UMath(UMath::Along { list: true })),
        "Draws a delimiter over math material.",
    )
    .math_only(),
    primitive(
        "Udelimiterunder",
        P::Command(Syntax::UMath(UMath::Along { list: true })),
        "Draws a delimiter under math material.",
    )
    .math_only(),
    primitive(
        "Uhextensible",
        P::Command(Syntax::UMath(UMath::Along { list: false })),
        "Builds a horizontally extensible delimiter.",
    )
    .math_only(),
    primitive(
        "Ustack",
        P::Command(Syntax::UMath(UMath::Stack)),
        "Sets a group with a fraction in the style of a numerator.",
    )
    .math_only(),
    primitive(
        "Uvextensible",
        P::Command(Syntax::UMath(UMath::Extensible)),
        "Builds a vertically extensible delimiter.",
    )
    .math_only(),
    primitive("Uskewed", P::Command(Syntax::UMath(UMath::Skewed { delims: false })), "Builds a skewed fraction.")
        .math_only(),
    primitive(
        "Uskewedwithdelims",
        P::Command(Syntax::UMath(UMath::Skewed { delims: true })),
        "Builds a skewed fraction with delimiters.",
    )
    .math_only(),
    primitive(
        "Ustartmath",
        P::Command(Syntax::UMath(UMath::Shift { start: true, display: false })),
        "Starts inline math.",
    ),
    primitive(
        "Ustopmath",
        P::Command(Syntax::UMath(UMath::Shift { start: false, display: false })),
        "Ends inline math.",
    ),
    primitive(
        "Ustartdisplaymath",
        P::Command(Syntax::UMath(UMath::Shift { start: true, display: true })),
        "Starts display math.",
    ),
    primitive(
        "Ustopdisplaymath",
        P::Command(Syntax::UMath(UMath::Shift { start: false, display: true })),
        "Ends display math.",
    ),
    primitive(
        "Uleft",
        P::Mode(ModeCmd::LeftRight { opens: true, closes: false, options: true }),
        "Opens a math delimiter pair of variable size.",
    )
    .math_only(),
    primitive(
        "Umiddle",
        P::Mode(ModeCmd::LeftRight { opens: true, closes: true, options: true }),
        "Inserts a delimiter in the middle of a \\Uleft and \\Uright pair.",
    )
    .math_only(),
    primitive(
        "Uright",
        P::Mode(ModeCmd::LeftRight { opens: false, closes: true, options: true }),
        "Closes a math delimiter pair of variable size.",
    )
    .math_only(),
    primitive(
        "letcharcode",
        P::Command(Syntax::LetCharCode),
        "Gives the active character of a number the meaning of the next token.",
    ),
    primitive("clearmarks", P::Command(Syntax::ClearMarks), "Clears the marks of a mark class."),
    primitive("deferred", P::Command(Syntax::Deferred), "Makes the next extension wait until the page is shipped out."),
    primitive("mathoption", P::Command(Syntax::MathOption), "Obsolete. LuaTeX ends the run."),
    primitive("endlocalcontrol", P::Command(Syntax::NoEffect), "Ends a local run of the main loop that Lua started."),
    primitive("dviextension", P::Command(Syntax::Nothing), "Writes a DVI special or extension command."),
    primitive("saveboxresource", P::Command(Syntax::PdfXForm), "Saves a box as a reusable resource.").pdf(),
    primitive("useboxresource", P::Command(Syntax::UseResource), "Places a saved box resource.").pdf(),
    primitive("useimageresource", P::Command(Syntax::UseResource), "Places a saved image resource.").pdf(),
    primitive("dvifeedback", P::Convert(Convert::NoBackend), "Queries DVI back-end state."),
    primitive("dvivariable", P::Convert(Convert::NoBackend), "Reads or sets a DVI back-end variable."),
    primitive(
        "immediateassignment",
        P::Convert(Convert::Assign { many: false }),
        "Runs the next assignment while a text expands.",
    ),
    primitive(
        "immediateassigned",
        P::Convert(Convert::Assign { many: true }),
        "Runs the assignments in its braces while a text expands.",
    ),
    primitive("ifcondition", P::If(Cond::Condition), "Lets a macro that acts as a test be skipped like a conditional."),
    primitive("hjcode", P::Special(Special::HjCode), "Character code used for hyphenation."),
    primitive(
        "hyphenationmin",
        P::Special(Special::LanguageNumber(LanguageNumber::WordMin)),
        "Shortest word that may be hyphenated.",
    ),
    primitive(
        "prehyphenchar",
        P::Special(Special::LanguageNumber(LanguageNumber::PreHyphen)),
        "Character before a hyphen break.",
    ),
    primitive(
        "posthyphenchar",
        P::Special(Special::LanguageNumber(LanguageNumber::PostHyphen)),
        "Character after a hyphen break.",
    ),
    primitive(
        "preexhyphenchar",
        P::Special(Special::LanguageNumber(LanguageNumber::PreExHyphen)),
        "Character before an explicit hyphen break.",
    ),
    primitive(
        "postexhyphenchar",
        P::Special(Special::LanguageNumber(LanguageNumber::PostExHyphen)),
        "Character after an explicit hyphen break.",
    ),
    primitive(
        "leftghost",
        P::Mode(ModeCmd::Horizontal(Material::Ghost)),
        "Takes the place of a character for kerning and shows nothing.",
    ),
    primitive(
        "rightghost",
        P::Mode(ModeCmd::Horizontal(Material::Ghost)),
        "Takes the place of a character for kerning and shows nothing.",
    ),
    primitive("localleftbox", P::Mode(ModeCmd::LocalBox), "Box inserted at the left of lines."),
    primitive("localrightbox", P::Mode(ModeCmd::LocalBox), "Box inserted at the right of lines."),
    primitive("lastsavedboxresourceindex", P::LastItem(LastItem::Resource), "Index of the last saved box resource."),
    primitive(
        "lastsavedimageresourceindex",
        P::LastItem(LastItem::Resource),
        "Index of the last saved image resource.",
    ),
    primitive(
        "lastsavedimageresourcepages",
        P::LastItem(LastItem::Resource),
        "Page count of the last saved image resource.",
    ),
    primitive("hpack", P::Mode(ModeCmd::Box(BoxCmd::HBox)), "Packs material into a horizontal box."),
    primitive("vpack", P::Mode(ModeCmd::Box(BoxCmd::VBox)), "Packs material into a vertical box."),
    primitive("tpack", P::Mode(ModeCmd::Box(BoxCmd::VTop)), "Packs material into a top-aligned vertical box."),
    primitive("gleaders", P::Mode(ModeCmd::Leaders), "Leaders aligned on the page grid."),
    primitive(
        "nohrule",
        P::Mode(ModeCmd::Vertical(Material::Rule { shown: false })),
        "A horizontal rule that takes its room and shows nothing.",
    )
    .not_in_math(),
    primitive(
        "novrule",
        P::Mode(ModeCmd::Horizontal(Material::Rule { shown: false })),
        "A vertical rule that takes its room and shows nothing.",
    ),
    primitive(
        "boundary",
        P::Mode(ModeCmd::Horizontal(Material::Boundary { number: true })),
        "Inserts a boundary node with a number.",
    ),
    primitive(
        "protrusionboundary",
        P::Mode(ModeCmd::Horizontal(Material::Boundary { number: true })),
        "Controls protrusion at boundaries.",
    ),
    primitive(
        "wordboundary",
        P::Mode(ModeCmd::Horizontal(Material::Boundary { number: false })),
        "Marks a word boundary for ligatures and kerns.",
    ),
    primitive(
        "explicitdiscretionary",
        P::Mode(ModeCmd::Horizontal(Material::Hyphen)),
        "Controls discretionaries from explicit hyphens.",
    ),
    primitive(
        "automaticdiscretionary",
        P::Mode(ModeCmd::Horizontal(Material::ExHyphen)),
        "Controls automatic discretionaries after explicit hyphens.",
    ),
    primitive("glet", P::Let { global: true, future: false }, "Makes a global copy of a meaning."),
    primitive("alignmark", P::AlignMark, "Parameter character inside Lua-aware alignment preambles."),
    primitive("aligntab", P::AlignTab, "The alignment tab character as a control sequence."),
    primitive("ifabsnum", P::If(Cond::AbsNum), "Tests the absolute value of an integer."),
    primitive("ifabsdim", P::If(Cond::AbsDim), "Tests the absolute value of a dimension."),
    primitive("automatichyphenpenalty", P::IntegerParameter, "Penalty for a break after an explicit hyphen."),
    primitive("explicithyphenpenalty", P::IntegerParameter, "Penalty for a break at an explicit hyphen."),
    primitive("exceptionpenalty", P::IntegerParameter, "Penalty for a break at an exception discretionary."),
    primitive("hyphenpenaltymode", P::IntegerParameter, "Controls how hyphen penalties apply."),
    primitive("automatichyphenmode", P::IntegerParameter, "Allows breaks after explicit hyphen characters."),
    primitive("breakafterdirmode", P::IntegerParameter, "Controls line breaking after a direction change."),
    primitive("discretionaryligaturemode", P::IntegerParameter, "Controls ligatures across discretionaries."),
    primitive("draftmode", P::IntegerParameter, "Switches output generation off."),
    primitive("firstvalidlanguage", P::IntegerParameter, "Lowest language number that may carry patterns."),
    primitive("fixupboxesmode", P::IntegerParameter, "Controls how boxes are fixed up after changes."),
    primitive("glyphdimensionsmode", P::IntegerParameter, "Controls which dimensions glyph nodes use."),
    primitive("hyphenationbounds", P::IntegerParameter, "Controls hyphenation near word boundaries."),
    primitive("localbrokenpenalty", P::IntegerParameter, "Penalty for a break after a hyphenated line, locally."),
    primitive("localinterlinepenalty", P::IntegerParameter, "Penalty between lines, locally."),
    primitive("mathdisplayskipmode", P::IntegerParameter, "Controls when display skips are inserted."),
    primitive("mathemptydisplaymode", P::IntegerParameter, "Controls handling of an empty display."),
    primitive("mathpenaltiesmode", P::IntegerParameter, "Controls math penalties."),
    primitive("mathrulesfam", P::IntegerParameter, "Family that supplies math rule thickness."),
    primitive("mathrulesmode", P::IntegerParameter, "Controls how math rules are made."),
    primitive("mathrulethicknessmode", P::IntegerParameter, "Controls how rule thickness is chosen."),
    primitive("mathscriptsmode", P::IntegerParameter, "Controls script placement."),
    primitive("mathsurroundmode", P::IntegerParameter, "Controls how math surround is applied."),
    primitive("matheqdirmode", P::IntegerParameter, "Controls equation direction handling."),
    primitive("nokerns", P::IntegerParameter, "Disables kerns in a font."),
    primitive("noligs", P::IntegerParameter, "Disables ligatures in a font."),
    primitive("nospaces", P::IntegerParameter, "Controls whether spaces are dropped in text."),
    primitive("shapemode", P::IntegerParameter, "Controls how \\parshape and friends are used."),
    primitive("suppressifcsnameerror", P::IntegerParameter, "Silences errors inside \\ifcsname."),
    primitive("suppressprimitiveerror", P::IntegerParameter, "Silences errors about primitive redefinition."),
    primitive("tracingfonts", P::IntegerParameter, "Reports fonts used."),
    primitive("luacopyinputnodes", P::IntegerParameter, "Copies node data on input."),
    primitive("pageheight", P::DimenParameter, "Height of the paper."),
    primitive("pagewidth", P::DimenParameter, "Width of the paper."),
    primitive("mathsurroundskip", P::GlueParameter { mu: false }, "Glue inserted around inline math."),
    primitive("fontid", P::Convert(Convert::FontId), "Internal number of a font."),
    primitive("eTeXVersion", P::Convert(Convert::EtexFullVersion), "Major version of the e-TeX extensions."),
    primitive("formatname", P::Convert(Convert::FormatName), "Name of the format being used."),
    primitive("luatexbanner", P::Convert(Convert::LuatexBanner), "Banner text of LuaTeX."),
    primitive("luatexrevision", P::Convert(Convert::LuatexRevision), "Revision letters of LuaTeX."),
    primitive("mathstyle", P::Convert(Convert::MathStyle), "Current math style as a number."),
    primitive("Umathcharclass", P::Convert(Convert::MathCodePart(0)), "Math class of a character."),
    primitive("Umathcharfam", P::Convert(Convert::MathCodePart(1)), "Family of a math character."),
    primitive("Umathcharslot", P::Convert(Convert::MathCodePart(2)), "Slot of a math character."),
    primitive("insertht", P::Convert(Convert::InsertHt), "Height already used by an insertion class."),
    primitive("eTeXminorversion", P::LastItem(LastItem::EtexVersion), "Minor version of the e-TeX extensions."),
    primitive(
        "eTeXgluestretchorder",
        P::LastItem(LastItem::EtexGlueOrder { shrink: false }),
        "Order of infinity of a glue's stretch component.",
    ),
    primitive(
        "eTeXglueshrinkorder",
        P::LastItem(LastItem::EtexGlueOrder { shrink: true }),
        "Order of infinity of a glue's shrink component.",
    ),
    primitive("lastxpos", P::LastItem(LastItem::LastXPos), "Horizontal position recorded by \\savepos."),
    primitive("lastypos", P::LastItem(LastItem::LastYPos), "Vertical position recorded by \\savepos."),
    primitive("savepos", P::Command(Syntax::Whatsit), "Records the current position on the page."),
    primitive("setfontid", P::Command(Syntax::SetFontId), "Selects a font by its internal number."),
    primitive(
        "copyfont",
        P::Command(Syntax::CopyFont { amount: false }),
        "Makes a copy of a font under a new identity.",
    ),
    primitive("expandglyphsinfont", P::Command(Syntax::FontExpand), "Enables font expansion for a font."),
    primitive("ignoreligaturesinfont", P::Command(Syntax::Font { ligatures: true }), "Disables ligatures of a font."),
    primitive("adjustspacing", P::IntegerParameter, "Switches font expansion on for interword glue adjustment."),
    primitive("protrudechars", P::IntegerParameter, "Enables margin kerning for characters."),
    primitive("saveimageresource", P::Command(Syntax::PdfXImage), "Saves an image as a reusable resource.").pdf(),
    primitive("begincsname", P::BeginCsname, "Forms a control sequence name without defining it as relax."),
    primitive("lastnamedcs", P::LastNamedCs, "Last control sequence looked up by name."),
    primitive("setlanguage", P::IntegerParameter, "Switches the language inside a paragraph."),
    primitive("tagcode", P::FontParam(FontParam::TagCode { lig: false }), "Tag code of a character in a font."),
    primitive("pdfextension", P::Pdf(PdfOp::Extension), "Dispatches pdfTeX extension commands.").pdf(),
    primitive("pdffeedback", P::Convert(Convert::Feedback), "Queries pdfTeX state."),
    primitive("pdfvariable", P::Pdf(PdfOp::Variable), "Reads or sets a pdfTeX parameter."),
    primitive("outputbox", P::IntegerParameter, "Box register used by the output routine.").range(255, 0, 65535, None),
    primitive("mathnolimitsmode", P::IntegerParameter, "Controls how limits are placed when not displayed.")
        .fixed_mode(0),
    primitive("mathitalicsmode", P::IntegerParameter, "Controls italic correction in math.").fixed_mode(0),
    primitive("mathdelimitersmode", P::IntegerParameter, "Controls the spacing of math delimiters.").fixed_mode(0),
    primitive("mathdefaultsmode", P::IntegerParameter, "Controls default math parameters.").start(1).fixed_mode(1),
    primitive("mathscriptboxmode", P::IntegerParameter, "Controls boxing of script material.").start(1).fixed_mode(1),
    primitive("mathscriptcharmode", P::IntegerParameter, "Controls character handling in scripts.")
        .start(1)
        .fixed_mode(1),
    primitive("pagetopoffset", P::DimenParameter, "Offset of the page top on the sheet.").start(INCH),
    primitive("pagebottomoffset", P::DimenParameter, "Offset of the page bottom on the sheet.").start(INCH),
    primitive("pageleftoffset", P::DimenParameter, "Offset of the page left edge on the sheet.").start(INCH),
    primitive("pagerightoffset", P::DimenParameter, "Offset of the page right edge on the sheet.").start(INCH),
    primitive("pxdimen", P::DimenParameter, "Dimension of one pixel.").start(65781),
    primitive("compoundhyphenmode", P::IntegerParameter, "Controls hyphenation of compound words.").start(1),
    primitive("mathflattenmode", P::IntegerParameter, "Controls flattening of nested math lists.").start(1),
    primitive("exhyphenchar", P::IntegerParameter, "Hyphen character used for explicit hyphens.").start(b'-' as i64),
    primitive("matheqnogapstep", P::IntegerParameter, "Step used for the gap before an equation number.").start(1000),
    primitive("predisplaygapfactor", P::IntegerParameter, "Factor for the gap before a display.").start(2000),
    primitive("prebinoppenalty", P::IntegerParameter, "Penalty before a binary operator.").start(10000),
    primitive("prerelpenalty", P::IntegerParameter, "Penalty before a relation.").start(10000),
    primitive("variablefam", P::IntegerParameter, "Family used by variable-family math characters.").start(-1),
    primitive("Umathaxis", P::Special(Special::MathParam(MathParam::Axis as u8)), "Height of the math axis."),
    primitive(
        "Umathbinbinspacing",
        P::Special(Special::MathParam(spacing(2, 2))),
        "Space between binary and binary atoms in Unicode math.",
    ),
    primitive(
        "Umathbinclosespacing",
        P::Special(Special::MathParam(spacing(2, 5))),
        "Space between binary and closing atoms in Unicode math.",
    ),
    primitive(
        "Umathbininnerspacing",
        P::Special(Special::MathParam(spacing(2, 7))),
        "Space between binary and inner atoms in Unicode math.",
    ),
    primitive(
        "Umathbinopenspacing",
        P::Special(Special::MathParam(spacing(2, 4))),
        "Space between binary and opening atoms in Unicode math.",
    ),
    primitive(
        "Umathbinopspacing",
        P::Special(Special::MathParam(spacing(2, 1))),
        "Space between binary and operator atoms in Unicode math.",
    ),
    primitive(
        "Umathbinordspacing",
        P::Special(Special::MathParam(spacing(2, 0))),
        "Space between binary and ordinary atoms in Unicode math.",
    ),
    primitive(
        "Umathbinpunctspacing",
        P::Special(Special::MathParam(spacing(2, 6))),
        "Space between binary and punctuation atoms in Unicode math.",
    ),
    primitive(
        "Umathbinrelspacing",
        P::Special(Special::MathParam(spacing(2, 3))),
        "Space between binary and relation atoms in Unicode math.",
    ),
    primitive(
        "Umathclosebinspacing",
        P::Special(Special::MathParam(spacing(5, 2))),
        "Space between closing and binary atoms in Unicode math.",
    ),
    primitive(
        "Umathcloseclosespacing",
        P::Special(Special::MathParam(spacing(5, 5))),
        "Space between closing and closing atoms in Unicode math.",
    ),
    primitive(
        "Umathcloseinnerspacing",
        P::Special(Special::MathParam(spacing(5, 7))),
        "Space between closing and inner atoms in Unicode math.",
    ),
    primitive(
        "Umathcloseopenspacing",
        P::Special(Special::MathParam(spacing(5, 4))),
        "Space between closing and opening atoms in Unicode math.",
    ),
    primitive(
        "Umathcloseopspacing",
        P::Special(Special::MathParam(spacing(5, 1))),
        "Space between closing and operator atoms in Unicode math.",
    ),
    primitive(
        "Umathcloseordspacing",
        P::Special(Special::MathParam(spacing(5, 0))),
        "Space between closing and ordinary atoms in Unicode math.",
    ),
    primitive(
        "Umathclosepunctspacing",
        P::Special(Special::MathParam(spacing(5, 6))),
        "Space between closing and punctuation atoms in Unicode math.",
    ),
    primitive(
        "Umathcloserelspacing",
        P::Special(Special::MathParam(spacing(5, 3))),
        "Space between closing and relation atoms in Unicode math.",
    ),
    primitive(
        "Umathconnectoroverlapmin",
        P::Special(Special::MathParam(MathParam::ConnectorOverlapMin as u8)),
        "Minimum overlap of extensible delimiter parts.",
    ),
    primitive(
        "Umathfractiondelsize",
        P::Special(Special::MathParam(MathParam::FractionDelSize as u8)),
        "Delimiter size in fractions.",
    ),
    primitive(
        "Umathfractiondenomdown",
        P::Special(Special::MathParam(MathParam::FractionDenomDown as u8)),
        "Downward shift of a fraction denominator.",
    ),
    primitive(
        "Umathfractiondenomvgap",
        P::Special(Special::MathParam(MathParam::FractionDenomVgap as u8)),
        "Gap above a fraction denominator.",
    ),
    primitive(
        "Umathfractionnumup",
        P::Special(Special::MathParam(MathParam::FractionNumUp as u8)),
        "Upward shift of a fraction numerator.",
    ),
    primitive(
        "Umathfractionnumvgap",
        P::Special(Special::MathParam(MathParam::FractionNumVgap as u8)),
        "Gap below a fraction numerator.",
    ),
    primitive(
        "Umathfractionrule",
        P::Special(Special::MathParam(MathParam::FractionRule as u8)),
        "Thickness of a fraction rule.",
    ),
    primitive(
        "Umathinnerbinspacing",
        P::Special(Special::MathParam(spacing(7, 2))),
        "Space between inner and binary atoms in Unicode math.",
    ),
    primitive(
        "Umathinnerclosespacing",
        P::Special(Special::MathParam(spacing(7, 5))),
        "Space between inner and closing atoms in Unicode math.",
    ),
    primitive(
        "Umathinnerinnerspacing",
        P::Special(Special::MathParam(spacing(7, 7))),
        "Space between inner and inner atoms in Unicode math.",
    ),
    primitive(
        "Umathinneropenspacing",
        P::Special(Special::MathParam(spacing(7, 4))),
        "Space between inner and opening atoms in Unicode math.",
    ),
    primitive(
        "Umathinneropspacing",
        P::Special(Special::MathParam(spacing(7, 1))),
        "Space between inner and operator atoms in Unicode math.",
    ),
    primitive(
        "Umathinnerordspacing",
        P::Special(Special::MathParam(spacing(7, 0))),
        "Space between inner and ordinary atoms in Unicode math.",
    ),
    primitive(
        "Umathinnerpunctspacing",
        P::Special(Special::MathParam(spacing(7, 6))),
        "Space between inner and punctuation atoms in Unicode math.",
    ),
    primitive(
        "Umathinnerrelspacing",
        P::Special(Special::MathParam(spacing(7, 3))),
        "Space between inner and relation atoms in Unicode math.",
    ),
    primitive(
        "Umathlimitabovebgap",
        P::Special(Special::MathParam(MathParam::LimitAboveBgap as u8)),
        "Gap between operator and limit above.",
    ),
    primitive(
        "Umathlimitabovekern",
        P::Special(Special::MathParam(MathParam::LimitAboveKern as u8)),
        "Kern for the limit above an operator.",
    ),
    primitive(
        "Umathlimitabovevgap",
        P::Special(Special::MathParam(MathParam::LimitAboveVgap as u8)),
        "Vertical gap above an operator limit.",
    ),
    primitive(
        "Umathlimitbelowbgap",
        P::Special(Special::MathParam(MathParam::LimitBelowBgap as u8)),
        "Gap between operator and limit below.",
    ),
    primitive(
        "Umathlimitbelowkern",
        P::Special(Special::MathParam(MathParam::LimitBelowKern as u8)),
        "Kern for the limit below an operator.",
    ),
    primitive(
        "Umathlimitbelowvgap",
        P::Special(Special::MathParam(MathParam::LimitBelowVgap as u8)),
        "Vertical gap below an operator limit.",
    ),
    primitive(
        "Umathnolimitsubfactor",
        P::Special(Special::MathParam(MathParam::NoLimitSub as u8)),
        "Factor for subscript placement without limits.",
    ),
    primitive(
        "Umathnolimitsupfactor",
        P::Special(Special::MathParam(MathParam::NoLimitSup as u8)),
        "Factor for superscript placement without limits.",
    ),
    primitive(
        "Umathopbinspacing",
        P::Special(Special::MathParam(spacing(1, 2))),
        "Space between operator and binary atoms in Unicode math.",
    ),
    primitive(
        "Umathopclosespacing",
        P::Special(Special::MathParam(spacing(1, 5))),
        "Space between operator and closing atoms in Unicode math.",
    ),
    primitive(
        "Umathopenbinspacing",
        P::Special(Special::MathParam(spacing(4, 2))),
        "Space between opening and binary atoms in Unicode math.",
    ),
    primitive(
        "Umathopenclosespacing",
        P::Special(Special::MathParam(spacing(4, 5))),
        "Space between opening and closing atoms in Unicode math.",
    ),
    primitive(
        "Umathopeninnerspacing",
        P::Special(Special::MathParam(spacing(4, 7))),
        "Space between opening and inner atoms in Unicode math.",
    ),
    primitive(
        "Umathopenopenspacing",
        P::Special(Special::MathParam(spacing(4, 4))),
        "Space between opening and opening atoms in Unicode math.",
    ),
    primitive(
        "Umathopenopspacing",
        P::Special(Special::MathParam(spacing(4, 1))),
        "Space between opening and operator atoms in Unicode math.",
    ),
    primitive(
        "Umathopenordspacing",
        P::Special(Special::MathParam(spacing(4, 0))),
        "Space between opening and ordinary atoms in Unicode math.",
    ),
    primitive(
        "Umathopenpunctspacing",
        P::Special(Special::MathParam(spacing(4, 6))),
        "Space between opening and punctuation atoms in Unicode math.",
    ),
    primitive(
        "Umathopenrelspacing",
        P::Special(Special::MathParam(spacing(4, 3))),
        "Space between opening and relation atoms in Unicode math.",
    ),
    primitive(
        "Umathoperatorsize",
        P::Special(Special::MathParam(MathParam::OperatorSize as u8)),
        "Minimum size of display operators.",
    ),
    primitive(
        "Umathopinnerspacing",
        P::Special(Special::MathParam(spacing(1, 7))),
        "Space between operator and inner atoms in Unicode math.",
    ),
    primitive(
        "Umathopopenspacing",
        P::Special(Special::MathParam(spacing(1, 4))),
        "Space between operator and opening atoms in Unicode math.",
    ),
    primitive(
        "Umathopopspacing",
        P::Special(Special::MathParam(spacing(1, 1))),
        "Space between operator and operator atoms in Unicode math.",
    ),
    primitive(
        "Umathopordspacing",
        P::Special(Special::MathParam(spacing(1, 0))),
        "Space between operator and ordinary atoms in Unicode math.",
    ),
    primitive(
        "Umathoppunctspacing",
        P::Special(Special::MathParam(spacing(1, 6))),
        "Space between operator and punctuation atoms in Unicode math.",
    ),
    primitive(
        "Umathoprelspacing",
        P::Special(Special::MathParam(spacing(1, 3))),
        "Space between operator and relation atoms in Unicode math.",
    ),
    primitive(
        "Umathordbinspacing",
        P::Special(Special::MathParam(spacing(0, 2))),
        "Space between ordinary and binary atoms in Unicode math.",
    ),
    primitive(
        "Umathordclosespacing",
        P::Special(Special::MathParam(spacing(0, 5))),
        "Space between ordinary and closing atoms in Unicode math.",
    ),
    primitive(
        "Umathordinnerspacing",
        P::Special(Special::MathParam(spacing(0, 7))),
        "Space between ordinary and inner atoms in Unicode math.",
    ),
    primitive(
        "Umathordopenspacing",
        P::Special(Special::MathParam(spacing(0, 4))),
        "Space between ordinary and opening atoms in Unicode math.",
    ),
    primitive(
        "Umathordopspacing",
        P::Special(Special::MathParam(spacing(0, 1))),
        "Space between ordinary and operator atoms in Unicode math.",
    ),
    primitive(
        "Umathordordspacing",
        P::Special(Special::MathParam(spacing(0, 0))),
        "Space between ordinary and ordinary atoms in Unicode math.",
    ),
    primitive(
        "Umathordpunctspacing",
        P::Special(Special::MathParam(spacing(0, 6))),
        "Space between ordinary and punctuation atoms in Unicode math.",
    ),
    primitive(
        "Umathordrelspacing",
        P::Special(Special::MathParam(spacing(0, 3))),
        "Space between ordinary and relation atoms in Unicode math.",
    ),
    primitive(
        "Umathoverbarkern",
        P::Special(Special::MathParam(MathParam::OverbarKern as u8)),
        "Kern above an overbar.",
    ),
    primitive(
        "Umathoverbarrule",
        P::Special(Special::MathParam(MathParam::OverbarRule as u8)),
        "Thickness of an overbar.",
    ),
    primitive(
        "Umathoverbarvgap",
        P::Special(Special::MathParam(MathParam::OverbarVgap as u8)),
        "Gap below an overbar.",
    ),
    primitive(
        "Umathoverdelimiterbgap",
        P::Special(Special::MathParam(MathParam::OverDelimiterBgap as u8)),
        "Gap between material and an over delimiter.",
    ),
    primitive(
        "Umathoverdelimitervgap",
        P::Special(Special::MathParam(MathParam::OverDelimiterVgap as u8)),
        "Gap above an over delimiter.",
    ),
    primitive(
        "Umathpunctbinspacing",
        P::Special(Special::MathParam(spacing(6, 2))),
        "Space between punctuation and binary atoms in Unicode math.",
    ),
    primitive(
        "Umathpunctclosespacing",
        P::Special(Special::MathParam(spacing(6, 5))),
        "Space between punctuation and closing atoms in Unicode math.",
    ),
    primitive(
        "Umathpunctinnerspacing",
        P::Special(Special::MathParam(spacing(6, 7))),
        "Space between punctuation and inner atoms in Unicode math.",
    ),
    primitive(
        "Umathpunctopenspacing",
        P::Special(Special::MathParam(spacing(6, 4))),
        "Space between punctuation and opening atoms in Unicode math.",
    ),
    primitive(
        "Umathpunctopspacing",
        P::Special(Special::MathParam(spacing(6, 1))),
        "Space between punctuation and operator atoms in Unicode math.",
    ),
    primitive(
        "Umathpunctordspacing",
        P::Special(Special::MathParam(spacing(6, 0))),
        "Space between punctuation and ordinary atoms in Unicode math.",
    ),
    primitive(
        "Umathpunctpunctspacing",
        P::Special(Special::MathParam(spacing(6, 6))),
        "Space between punctuation and punctuation atoms in Unicode math.",
    ),
    primitive(
        "Umathpunctrelspacing",
        P::Special(Special::MathParam(spacing(6, 3))),
        "Space between punctuation and relation atoms in Unicode math.",
    ),
    primitive("Umathquad", P::Special(Special::MathParam(MathParam::Quad as u8)), "Quad width of math fonts."),
    primitive(
        "Umathradicaldegreeafter",
        P::Special(Special::MathParam(MathParam::DegreeAfter as u8)),
        "Space after the degree of a radical.",
    ),
    primitive(
        "Umathradicaldegreebefore",
        P::Special(Special::MathParam(MathParam::DegreeBefore as u8)),
        "Space before the degree of a radical.",
    ),
    primitive(
        "Umathradicaldegreeraise",
        P::Special(Special::MathParam(MathParam::DegreeRaise as u8)),
        "Raise of the degree of a radical.",
    ),
    primitive(
        "Umathradicalkern",
        P::Special(Special::MathParam(MathParam::RadicalKern as u8)),
        "Kern above a radical.",
    ),
    primitive(
        "Umathradicalrule",
        P::Special(Special::MathParam(MathParam::RadicalRule as u8)),
        "Thickness of a radical rule.",
    ),
    primitive(
        "Umathradicalvgap",
        P::Special(Special::MathParam(MathParam::RadicalVgap as u8)),
        "Gap between a radical and its content.",
    ),
    primitive(
        "Umathrelbinspacing",
        P::Special(Special::MathParam(spacing(3, 2))),
        "Space between relation and binary atoms in Unicode math.",
    ),
    primitive(
        "Umathrelclosespacing",
        P::Special(Special::MathParam(spacing(3, 5))),
        "Space between relation and closing atoms in Unicode math.",
    ),
    primitive(
        "Umathrelinnerspacing",
        P::Special(Special::MathParam(spacing(3, 7))),
        "Space between relation and inner atoms in Unicode math.",
    ),
    primitive(
        "Umathrelopenspacing",
        P::Special(Special::MathParam(spacing(3, 4))),
        "Space between relation and opening atoms in Unicode math.",
    ),
    primitive(
        "Umathrelopspacing",
        P::Special(Special::MathParam(spacing(3, 1))),
        "Space between relation and operator atoms in Unicode math.",
    ),
    primitive(
        "Umathrelordspacing",
        P::Special(Special::MathParam(spacing(3, 0))),
        "Space between relation and ordinary atoms in Unicode math.",
    ),
    primitive(
        "Umathrelpunctspacing",
        P::Special(Special::MathParam(spacing(3, 6))),
        "Space between relation and punctuation atoms in Unicode math.",
    ),
    primitive(
        "Umathrelrelspacing",
        P::Special(Special::MathParam(spacing(3, 3))),
        "Space between relation and relation atoms in Unicode math.",
    ),
    primitive(
        "Umathskewedfractionhgap",
        P::Special(Special::MathParam(MathParam::SkewedHgap as u8)),
        "Horizontal gap in skewed fractions.",
    ),
    primitive(
        "Umathskewedfractionvgap",
        P::Special(Special::MathParam(MathParam::SkewedVgap as u8)),
        "Vertical gap in skewed fractions.",
    ),
    primitive(
        "Umathspaceafterscript",
        P::Special(Special::MathParam(MathParam::SpaceAfterScript as u8)),
        "Space after scripts in Unicode math.",
    ),
    primitive(
        "Umathstackdenomdown",
        P::Special(Special::MathParam(MathParam::StackDenomDown as u8)),
        "Downward shift of a stack denominator.",
    ),
    primitive(
        "Umathstacknumup",
        P::Special(Special::MathParam(MathParam::StackNumUp as u8)),
        "Upward shift of a stack numerator.",
    ),
    primitive("Umathstackvgap", P::Special(Special::MathParam(MathParam::StackVgap as u8)), "Gap in stacked material."),
    primitive(
        "Umathsubshiftdown",
        P::Special(Special::MathParam(MathParam::SubShiftDown as u8)),
        "Downward shift of a subscript.",
    ),
    primitive(
        "Umathsubshiftdrop",
        P::Special(Special::MathParam(MathParam::SubShiftDrop as u8)),
        "Subscript drop below the base.",
    ),
    primitive(
        "Umathsubsupshiftdown",
        P::Special(Special::MathParam(MathParam::SubSupShiftDown as u8)),
        "Downward shift of a subscript with a superscript.",
    ),
    primitive(
        "Umathsubsupvgap",
        P::Special(Special::MathParam(MathParam::SubSupVgap as u8)),
        "Gap between subscript and superscript.",
    ),
    primitive(
        "Umathsubtopmax",
        P::Special(Special::MathParam(MathParam::SubTopMax as u8)),
        "Highest the subscript top may reach.",
    ),
    primitive(
        "Umathsupbottommin",
        P::Special(Special::MathParam(MathParam::SupBottomMin as u8)),
        "Lowest the superscript bottom may reach.",
    ),
    primitive(
        "Umathsupshiftdrop",
        P::Special(Special::MathParam(MathParam::SupShiftDrop as u8)),
        "Superscript drop above the base.",
    ),
    primitive(
        "Umathsupshiftup",
        P::Special(Special::MathParam(MathParam::SupShiftUp as u8)),
        "Upward shift of a superscript.",
    ),
    primitive(
        "Umathsupsubbottommax",
        P::Special(Special::MathParam(MathParam::SupSubBottomMax as u8)),
        "Highest the bottom of a superscript with subscript may reach.",
    ),
    primitive(
        "Umathunderbarkern",
        P::Special(Special::MathParam(MathParam::UnderbarKern as u8)),
        "Kern below an underbar.",
    ),
    primitive(
        "Umathunderbarrule",
        P::Special(Special::MathParam(MathParam::UnderbarRule as u8)),
        "Thickness of an underbar.",
    ),
    primitive(
        "Umathunderbarvgap",
        P::Special(Special::MathParam(MathParam::UnderbarVgap as u8)),
        "Gap above an underbar.",
    ),
    primitive(
        "Umathunderdelimiterbgap",
        P::Special(Special::MathParam(MathParam::UnderDelimiterBgap as u8)),
        "Gap between material and an under delimiter.",
    ),
    primitive(
        "Umathunderdelimitervgap",
        P::Special(Special::MathParam(MathParam::UnderDelimiterVgap as u8)),
        "Gap below an under delimiter.",
    ),
    primitive(
        "bodydir",
        P::Special(Special::Direction { named: true }),
        "Sets the writing direction of the page body.",
    ),
    primitive(
        "bodydirection",
        P::Special(Special::Direction { named: false }),
        "Sets the writing direction of the page body.",
    ),
    primitive("boxdir", P::Special(Special::BoxDirection { named: true }), "Sets the writing direction of a box."),
    primitive(
        "boxdirection",
        P::Special(Special::BoxDirection { named: false }),
        "Sets the writing direction of a box.",
    ),
    primitive("crampeddisplaystyle", P::Mode(ModeCmd::MathStyle(1)), "Selects cramped display math style.").math_only(),
    primitive("crampedscriptscriptstyle", P::Mode(ModeCmd::MathStyle(7)), "Selects cramped scriptscript math style.")
        .math_only(),
    primitive("crampedscriptstyle", P::Mode(ModeCmd::MathStyle(5)), "Selects cramped script math style.").math_only(),
    primitive("crampedtextstyle", P::Mode(ModeCmd::MathStyle(3)), "Selects cramped text math style.").math_only(),
    primitive(
        "etoksapp",
        P::Command(Syntax::CombineToks(Combine { front: false, expand: true, global: false })),
        "Appends the expansion of tokens to a token register.",
    ),
    primitive(
        "etokspre",
        P::Command(Syntax::CombineToks(Combine { front: true, expand: true, global: false })),
        "Prepends the expansion of tokens to a token register.",
    ),
    primitive(
        "gtoksapp",
        P::Command(Syntax::CombineToks(Combine { front: false, expand: false, global: true })),
        "Appends tokens to a token register globally.",
    ),
    primitive(
        "gtokspre",
        P::Command(Syntax::CombineToks(Combine { front: true, expand: false, global: true })),
        "Prepends tokens to a token register globally.",
    ),
    primitive("linedir", P::Special(Special::Direction { named: true }), "Sets the writing direction of a line."),
    primitive(
        "linedirection",
        P::Special(Special::Direction { named: false }),
        "Sets the writing direction of a line.",
    ),
    primitive("mathdir", P::Special(Special::Direction { named: true }), "Sets the writing direction in math."),
    primitive("mathdirection", P::Special(Special::Direction { named: false }), "Sets the writing direction in math."),
    primitive("pagedir", P::Special(Special::Direction { named: true }), "Sets the writing direction of the page."),
    primitive(
        "pagedirection",
        P::Special(Special::Direction { named: false }),
        "Sets the writing direction of the page.",
    ),
    primitive("pardir", P::Special(Special::Direction { named: true }), "Sets the writing direction of a paragraph."),
    primitive(
        "pardirection",
        P::Special(Special::Direction { named: false }),
        "Sets the writing direction of a paragraph.",
    ),
    primitive("textdir", P::Special(Special::Direction { named: true }), "Sets the writing direction of text."),
    primitive("textdirection", P::Special(Special::Direction { named: false }), "Sets the writing direction of text."),
    primitive(
        "toksapp",
        P::Command(Syntax::CombineToks(Combine { front: false, expand: false, global: false })),
        "Appends tokens to a token register.",
    ),
    primitive(
        "tokspre",
        P::Command(Syntax::CombineToks(Combine { front: true, expand: false, global: false })),
        "Prepends tokens to a token register.",
    ),
    primitive(
        "xtoksapp",
        P::Command(Syntax::CombineToks(Combine { front: false, expand: true, global: true })),
        "Appends the expansion of tokens to a token register.",
    ),
    primitive(
        "xtokspre",
        P::Command(Syntax::CombineToks(Combine { front: true, expand: true, global: true })),
        "Prepends the expansion of tokens to a token register.",
    ),
];
