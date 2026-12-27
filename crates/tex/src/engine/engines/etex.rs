//! ε-TeX (etex_man § 3) and `\tracingstacklevels`, which TeX Live gave every engine but Knuth's TeX.

use super::{EngineDef, Entry, Manual, Props, TEX, primitive};
use crate::engine::builtins::{
    Cond, Convert, LastItem, Material, ModeCmd, Prefix, Primitive as P, Special, Syntax, TextOf,
};
use crate::engine::commands::ERROR_STOP_MODE;
use crate::engine::tex::RegKind;

const MANUAL: Manual = Manual::new("The eTeX manual", "etex_man");

pub const ETEX: EngineDef = EngineDef {
    name: "etex",
    title: "e-TeX",
    includes: &[&TEX],
    primitives: PRIMITIVES,
    manual: Some(&MANUAL),
    keeps_manual: true,
    props: Props { dvi: false, ..TEX.props },
    ..EngineDef::EMPTY
};

const PRIMITIVES: &[Entry] = &[
    primitive("protected", P::Prefix(Prefix::Protected), "Keeps a macro unexpanded in edefs and writes."),
    primitive("detokenize", P::Text(TextOf::Detokenize), "Turns tokens into characters."),
    primitive("unexpanded", P::Reinject, "Prevents expansion of tokens in edef and write."),
    primitive("scantokens", P::ScanTokens { text: false }, "Reads tokens as if they came from a file."),
    primitive("ifdefined", P::If(Cond::Defined), "Tests whether a control sequence is defined."),
    primitive("ifcsname", P::If(Cond::Csname), "Tests whether a control sequence name is defined."),
    primitive("unless", P::Unless, "Negates the following conditional."),
    primitive("tracingstacklevels", P::IntegerParameter, "Reports macro nesting depth."),
    primitive("everyeof", P::TokensParameter, "Tokens inserted when an input file ends."),
    primitive("tracingassigns", P::IntegerParameter, "Reports assignments in the log."),
    primitive("tracinggroups", P::IntegerParameter, "Reports group entry and exit."),
    primitive("lastlinefit", P::IntegerParameter, "Adjusts the last line of a paragraph to a fitness."),
    primitive("savinghyphcodes", P::IntegerParameter, "Saves hyphenation codes with patterns."),
    primitive("savingvdiscards", P::IntegerParameter, "Keeps items discarded at page breaks."),
    primitive("predisplaydirection", P::IntegerParameter, "Text direction before a display."),
    primitive("tracingifs", P::IntegerParameter, "Reports conditional tests."),
    primitive("tracingscantokens", P::IntegerParameter, "Reports pseudo files from \\scantokens."),
    primitive("tracingnesting", P::IntegerParameter, "Reports unclosed groups and conditionals at file ends."),
    primitive("TeXXeTstate", P::IntegerParameter, "Switches mixed-direction typesetting on or off."),
    primitive("interlinepenalties", P::Special(Special::Penalties), "Penalties between lines of a paragraph."),
    primitive("clubpenalties", P::Special(Special::Penalties), "Penalties after the first lines of a paragraph."),
    primitive("widowpenalties", P::Special(Special::Penalties), "Penalties before the last lines of a paragraph."),
    primitive(
        "displaywidowpenalties",
        P::Special(Special::Penalties),
        "Penalties before the last lines of a paragraph before a display.",
    ),
    primitive("lastnodetype", P::LastItem(LastItem::NodeType), "Type of the last node of the list."),
    primitive("eTeXversion", P::LastItem(LastItem::EtexVersion), "Version number of the e-TeX extensions."),
    primitive("currentgrouplevel", P::LastItem(LastItem::GroupLevel), "Nesting depth of the current group."),
    primitive("currentgrouptype", P::LastItem(LastItem::GroupType), "Kind of the current group as a number."),
    primitive("currentiflevel", P::LastItem(LastItem::IfLevel), "Nesting depth of conditionals."),
    primitive("currentiftype", P::LastItem(LastItem::IfType), "Kind of the innermost conditional."),
    primitive(
        "currentifbranch",
        P::LastItem(LastItem::IfBranch),
        "Which branch of the innermost conditional is being read.",
    ),
    primitive("gluestretch", P::LastItem(LastItem::GlueStretch), "Stretch component of a glue."),
    primitive("glueshrink", P::LastItem(LastItem::GlueShrink), "Shrink component of a glue."),
    primitive(
        "gluestretchorder",
        P::LastItem(LastItem::GlueStretchOrder),
        "Order of infinity of a glue's stretch component.",
    ),
    primitive(
        "glueshrinkorder",
        P::LastItem(LastItem::GlueShrinkOrder),
        "Order of infinity of a glue's shrink component.",
    ),
    primitive("gluetomu", P::LastItem(LastItem::GlueToMu), "Converts glue to math glue."),
    primitive("mutoglue", P::LastItem(LastItem::MuToGlue), "Converts math glue to glue."),
    primitive("fontcharwd", P::LastItem(LastItem::FontCharWd), "Width of a character in a font."),
    primitive("fontcharht", P::LastItem(LastItem::FontCharHt), "Height of a character in a font."),
    primitive("fontchardp", P::LastItem(LastItem::FontCharDp), "Depth of a character in a font."),
    primitive("fontcharic", P::LastItem(LastItem::FontCharIc), "Italic correction of a character in a font."),
    primitive("parshapelength", P::LastItem(LastItem::ParShapeLength), "Reads a line length from the paragraph shape."),
    primitive(
        "parshapeindent",
        P::LastItem(LastItem::ParShapeIndent),
        "Reads an indentation from the paragraph shape.",
    ),
    primitive("parshapedimen", P::LastItem(LastItem::ParShapeDimen), "Reads a dimension from the paragraph shape."),
    primitive("showgroups", P::Command(Syntax::Show), "Shows the open groups."),
    primitive("showifs", P::Command(Syntax::Show), "Shows the open conditionals."),
    primitive("beginL", P::Mode(ModeCmd::Horizontal(Material::LR)), "Starts left-to-right text.").not_in_math(),
    primitive("endL", P::Mode(ModeCmd::Horizontal(Material::LR)), "Ends left-to-right text.").not_in_math(),
    primitive("beginR", P::Mode(ModeCmd::Horizontal(Material::LR)), "Starts right-to-left text.").not_in_math(),
    primitive("endR", P::Mode(ModeCmd::Horizontal(Material::LR)), "Ends right-to-left text.").not_in_math(),
    primitive(
        "pagediscards",
        P::Mode(ModeCmd::Vertical(Material::Discards(false))),
        "List of items discarded at the last page break.",
    )
    .not_in_math(),
    primitive(
        "splitdiscards",
        P::Mode(ModeCmd::Vertical(Material::Discards(true))),
        "List of items discarded at a split.",
    )
    .not_in_math(),
    primitive(
        "middle",
        P::Mode(ModeCmd::LeftRight { opens: true, closes: true, options: false }),
        "Inserts a delimiter in the middle of a \\left and \\right pair.",
    )
    .math_only(),
    primitive("showtokens", P::Command(Syntax::GeneralText), "Shows the tokens of a list."),
    primitive("marks", P::Command(Syntax::NumberText), "Inserts a mark of a given class."),
    primitive("readline", P::Command(Syntax::ReadLine), "Reads a line from a file as characters."),
    primitive("eTeXrevision", P::Convert(Convert::EtexRevision), "Revision string of the e-TeX extensions."),
    primitive("iffontchar", P::If(Cond::FontChar), "Tests whether a font has a character."),
    primitive("numexpr", P::Expr(RegKind::Count), "Evaluates an arithmetic expression for an integer."),
    primitive("dimexpr", P::Expr(RegKind::Dimen), "Evaluates an arithmetic expression for a dimension."),
    primitive("glueexpr", P::Expr(RegKind::Skip), "Evaluates an arithmetic expression for glue."),
    primitive("muexpr", P::Expr(RegKind::MuSkip), "Evaluates an arithmetic expression for math glue."),
    primitive("interactionmode", P::IntegerParameter, "Current level of user interaction.").range(
        ERROR_STOP_MODE,
        0,
        ERROR_STOP_MODE,
        None,
    ),
    primitive("botmarks", P::Convert(Convert::Marks(2)), "Bottom mark of a given mark class."),
    primitive("firstmarks", P::Convert(Convert::Marks(1)), "First mark of a given mark class."),
    primitive("splitbotmarks", P::Convert(Convert::Marks(4)), "Last mark of a given class in a split box."),
    primitive("splitfirstmarks", P::Convert(Convert::Marks(3)), "First mark of a given class in a split box."),
    primitive("topmarks", P::Convert(Convert::Marks(0)), "Top mark of a given mark class."),
];
