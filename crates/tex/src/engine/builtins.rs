//! Primitives the interpreter models (behavior in exec.rs).

use crate::fixed::HashMap;

use serde::{Deserialize, Serialize};
use std::sync::Mutex;

use crate::engine::mode::Modes;
use crate::engine::tex::{Interner, Meaning, RegKind, Sym};
use crate::project::config::Engine;

named_enum! {
    #[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, Serialize, Deserialize)]
    /// `New`: an allocation (`\newcount`). What a definition knew of its name is no mode of the
    /// defining command: the run notes it ([`crate::analysis::footprint::Guard`]).
    pub enum DefMode {
        New => "new",
        Declare => "declare",
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, Serialize, Deserialize)]
pub enum Prefix {
    Global,
    Long,
    Outer,
    Protected,
    Immediate,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, Serialize, Deserialize)]
pub enum Cond {
    True,
    False,
    IfX,
    Defined,
    Csname,
    Num,
    Dim,
    Odd,
    Chars,
    Catcodes,
    Case,
    /// `\ifeof`: satex resolves files so it knows EOF state.
    Eof,
    /// A conditional the configuration asks to leave undecided.
    Opaque,
    /// `\ifvmode`, `\ifhmode`, `\ifinner`: the mode follows typesetting,
    /// which only the format is known not to do.
    VMode,
    HMode,
    InnerMode,
    /// Math mode is entered by a math shift, so the open groups decide it.
    MathMode,
    /// `\ifvoid`, `\ifhbox`, `\ifvbox`: a register number (tex.web § 505);
    /// the box contents are typesetting.
    Box,
    /// pdfTeX's `\ifpdfabsnum`, `\ifpdfabsdim` (LuaTeX's `\ifabsnum`, `\ifabsdim`):
    /// `\ifnum`/`\ifdim` on absolute values.
    AbsNum,
    AbsDim,
    /// e-TeX's `\iffontchar⟨font⟩⟨number⟩` (etex_man § 3.10).
    FontChar,
    /// pdfTeX's `\ifincsname`: whether a `\csname` is scanning its name.
    InCsname,
    /// LuaTeX's `\ifcondition`: nothing where it is read, a conditional where one is skipped.
    Condition,
    /// `\ifpdfprimitive⟨cs⟩`: whether the control sequence still means the primitive.
    Primitive,
    /// pTeX's `\ifydir`, `\ifddir`, `\iftdir`, `\ifmdir`: the direction set in here.
    Direction(Direction),
    /// `\ifybox⟨n⟩` and its kin: the direction the box was made in.
    BoxDirection(Direction),
    /// `\ifjfont⟨font⟩`, `\iftfont⟨font⟩`: a Japanese font, for lines or for columns (`tate`).
    JapaneseFont {
        tate: bool,
    },
}

/// pTeX's writing directions (ptex-manual.pdf § 4.1).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, Serialize, Deserialize)]
pub enum Direction {
    Yoko,
    Dtou,
    Tate,
    /// Math in tate.
    Math,
}

/// A number of the pTeX family's that no other engine has (ptex-manual.pdf, eptexdoc.pdf).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, Serialize, Deserialize)]
pub enum PtexNumber {
    Version,
    MinorVersion,
    UptexVersion,
    EpVersion,
    /// `\currentcjktoken`.
    CjkToken,
    /// What satex does not follow: `\currentspacingmode`, `\lastnodechar`.
    Untracked,
    /// `\pagefistretch`.
    PageStretch,
}

/// A text of the pTeX family's.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, Serialize, Deserialize)]
pub enum PtexText {
    Revision,
    UptexRevision,
    /// `\kansuji⟨n⟩`: the number in kanji digits.
    Kansuji,
    /// `\euc⟨n⟩` and its kin: the engine's number of the character a code names.
    From(crate::engine::kanji::Code),
    /// `\tojis⟨n⟩`, `\toucs⟨n⟩`: the code of the engine's character.
    To(crate::engine::kanji::Code),
    /// `\ptexfontname⟨font⟩`.
    FontName,
}

/// What an engine computes rather than stores: TeX's `last_item` commands
/// (tex.web § 416) and their e-TeX and pdfTeX relatives (etex_man § 3).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, Serialize, Deserialize)]
pub enum LastItem {
    Penalty,
    Kern,
    Skip,
    NodeType,
    Badness,
    InputLineNo,
    EtexVersion,
    PdftexVersion,
    GroupLevel,
    GroupType,
    IfLevel,
    IfType,
    IfBranch,
    GlueStretch,
    GlueShrink,
    GlueStretchOrder,
    GlueShrinkOrder,
    /// LuaTeX's `\eTeXgluestretchorder` and `\eTeXglueshrinkorder`: the
    /// order without LuaTeX's `fi`, as ε-TeX counts it.
    EtexGlueOrder {
        shrink: bool,
    },
    GlueToMu,
    MuToGlue,
    FontCharWd,
    FontCharHt,
    FontCharDp,
    FontCharIc,
    ParShapeLength,
    ParShapeIndent,
    ParShapeDimen,
    ElapsedTime,
    RandomSeed,
    ShellEscape,
    LastXPos,
    LastYPos,
    XetexVersion,
    /// Read-only: the real `luatex --version` probed for the run, not a constant.
    LuatexVersion,
    /// XeTeX's font and glyph queries.
    Xetex(XeQuery),
    /// `\XeTeXpdfpagecount⟨file name⟩`.
    PdfPageCount,
    /// LuaTeX's `\lastsavedboxresourceindex` and the two of an image.
    Resource,
    Ptex(PtexNumber),
}

/// XeTeX's OpenType and AAT table queries (XeTeX reference, "Font-related
/// primitives"). A TFM font answers at once and reads nothing (xetex.web,
/// `not_native_font_error`).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, Serialize, Deserialize)]
pub enum XeQuery {
    FontType,
    FirstFontChar,
    LastFontChar,
    CountGlyphs,
    CountVariations,
    CountFeatures,
    Variation,
    VariationMin,
    VariationMax,
    VariationDefault,
    FeatureCode,
    CountSelectors,
    SelectorCode,
    IsExclusiveFeature,
    IsDefaultSelector,
    FindVariationByName,
    FindFeatureByName,
    FindSelectorByName,
    OtCountScripts,
    OtCountLanguages,
    OtCountFeatures,
    OtScriptTag,
    OtLanguageTag,
    OtFeatureTag,
    /// These three ask the current font.
    CharGlyph,
    GlyphIndex,
    GlyphBounds,
    /// `\XeTeXvariationname`, `\XeTeXfeaturename`, `\XeTeXglyphname`,
    /// `\XeTeXselectorname`: text, expanded like `\fontname`.
    VariationName,
    FeatureName,
    GlyphName,
    SelectorName,
}

impl XeQuery {
    /// Whether a font comes first, how many numbers follow it, and whether
    /// a name ends the operands.
    pub fn operands(self) -> (bool, usize, bool) {
        use XeQuery as Q;
        match self {
            Q::FontType
            | Q::FirstFontChar
            | Q::LastFontChar
            | Q::CountGlyphs
            | Q::CountVariations
            | Q::CountFeatures
            | Q::OtCountScripts => (true, 0, false),
            Q::Variation
            | Q::VariationMin
            | Q::VariationMax
            | Q::VariationDefault
            | Q::FeatureCode
            | Q::CountSelectors
            | Q::IsExclusiveFeature
            | Q::OtCountLanguages
            | Q::OtScriptTag
            | Q::VariationName
            | Q::FeatureName
            | Q::GlyphName => (true, 1, false),
            Q::SelectorCode | Q::IsDefaultSelector | Q::OtCountFeatures | Q::OtLanguageTag | Q::SelectorName => {
                (true, 2, false)
            }
            Q::OtFeatureTag => (true, 3, false),
            Q::FindVariationByName | Q::FindFeatureByName => (true, 0, true),
            Q::FindSelectorByName => (true, 1, true),
            Q::CharGlyph => (false, 1, false),
            Q::GlyphIndex => (false, 0, true),
            Q::GlyphBounds => (false, 2, false),
        }
    }

    /// What a TFM font answers, probed against XeTeX 0.999998.
    pub fn tfm_answer(self) -> i64 {
        use XeQuery as Q;
        match self {
            Q::FeatureCode
            | Q::CountSelectors
            | Q::SelectorCode
            | Q::IsExclusiveFeature
            | Q::IsDefaultSelector
            | Q::FindVariationByName
            | Q::FindFeatureByName
            | Q::FindSelectorByName
            | Q::OtCountLanguages
            | Q::OtCountFeatures
            | Q::OtScriptTag
            | Q::OtLanguageTag
            | Q::OtFeatureTag => -1,
            _ => 0,
        }
    }

    /// Whether only an AAT or Graphite font knows: any other answers as a TFM font does, its operands unread.
    pub fn asks_aat(self) -> bool {
        use XeQuery as Q;
        matches!(
            self,
            Q::CountVariations
                | Q::CountFeatures
                | Q::FeatureCode
                | Q::CountSelectors
                | Q::SelectorCode
                | Q::IsExclusiveFeature
                | Q::IsDefaultSelector
                | Q::FindVariationByName
                | Q::FindFeatureByName
                | Q::FindSelectorByName
                | Q::VariationName
                | Q::FeatureName
                | Q::SelectorName
        )
    }

    pub fn is_text(self) -> bool {
        matches!(self, XeQuery::VariationName | XeQuery::FeatureName | XeQuery::GlyphName | XeQuery::SelectorName)
    }
}

/// Engine state assigned outside the table of equivalents (tex.web §§ 1242-1248,
/// etex_man § 3): page and paragraph registers, box dimensions, e-TeX's penalty arrays.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, Serialize, Deserialize)]
pub enum Special {
    /// `\wd`, `\ht`, `\dp`: a box register's dimension.
    BoxDimen,
    /// `\parshape⟨n⟩` followed by n pairs of dimensions.
    ParShape,
    /// `\interlinepenalties⟨n⟩` and its relatives, followed by n numbers.
    Penalties,
    /// XeTeX's `\XeTeXcharclass⟨char⟩`, a local code like `\sfcode`.
    CharClass,
    /// XeTeX's `\XeTeXinterchartoks⟨class⟩⟨class⟩`, a local token list.
    InterCharToks,
    /// `\Umathcode`, `\Udelcode` and their `…num` forms: the math or
    /// delimiter code table, as the engine packs its 21-bit entries.
    UCode { math: bool, num: bool },
    /// LuaTeX's `\Umath⟨name⟩⟨style⟩`, by its number ([`crate::engine::umath`]).
    MathParam(u8),
    /// LuaTeX's `\textdir` and relatives (`named`), and their numeric `\textdirection` forms
    /// ([`crate::engine::direction`]).
    Direction { named: bool },
    /// `\boxdir⟨n⟩`, `\boxdirection⟨n⟩`.
    BoxDirection { named: bool },
    /// LuaTeX's `\hjcode⟨char⟩`, what a character counts as in a pattern, by language.
    HjCode,
    /// LuaTeX's numbers by language, global and read by `\the` alone: `\hyphenationmin`, the shortest word
    /// hyphenated, and the characters a break sets (`\prehyphenchar`).
    LanguageNumber(LanguageNumber),
    /// pTeX's `\kcatcode⟨char⟩`, for the characters that share it.
    KcatCode,
    /// e-pTeX's `\omathcode` and `\odelcode`, codes of a 256-family font, which satex takes no further.
    OmegaCode,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, Serialize, Deserialize)]
pub enum LanguageNumber {
    WordMin,
    PreHyphen,
    PostHyphen,
    PreExHyphen,
    PostExHyphen,
}

impl LanguageNumber {
    /// What a language given none has (texlang.c `new_language`).
    pub fn initial(self) -> i64 {
        match self {
            Self::WordMin => -1,
            Self::PreHyphen => i64::from(b'-'),
            Self::PostHyphen | Self::PreExHyphen | Self::PostExHyphen => 0,
        }
    }
}

const MATH_STYLES: [&str; 4] = ["displaystyle", "textstyle", "scriptstyle", "scriptscriptstyle"];

/// The font tables (tex.web §§ 578-580, 1253): `\fontdimen⟨n⟩⟨font⟩`,
/// `\hyphenchar⟨font⟩`, `\skewchar⟨font⟩`, and pdfTeX's per-character codes
/// `\lpcode⟨font⟩⟨char⟩` and relatives.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, Serialize, Deserialize)]
pub enum FontParam {
    Dimen,
    HyphenChar,
    SkewChar,
    /// With the value a character has until one is assigned: 1000 for
    /// `\efcode`, 0 for the rest (probed, pdfTeX 1.40).
    CharCode(i16),
    /// `\tagcode⟨font⟩⟨char⟩` reads the character's TFM tag.  An assignment
    /// only clears it, and LuaTeX never clears a ligature/kerning tag
    /// (`lig`; pdftex.web and LuaTeX's `set_tag_code`, probed).
    TagCode {
        lig: bool,
    },
}

/// What a stomach command reads before it is done, when its effect is typesetting,
/// output or diagnostics (tex.web part 49; the pdfTeX manual). LuaTeX's math: [`Syntax::UMath`].
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, Serialize, Deserialize)]
pub enum UMath {
    /// `\Usuperscript`, `\Usubscript`: `^` and `_`.
    Script { sup: bool },
    /// `\Unosuperscript`, `\Unosubscript`: the script keeps the style.
    NoScript,
    /// `\Uradical`, and `\Uroot` with a degree.
    Radical { root: bool },
    /// `\Uoverdelimiter` and relatives: a delimiter along a list; `\Uhextensible` has none.
    Along { list: bool },
    /// `\Ustack{…}`: the list in the style of a numerator.
    Stack,
    /// `\Uvextensible`.
    Extensible,
    /// `\Uskewed`, `\Uskewedwithdelims`.
    Skewed { delims: bool },
    /// `\Ustartmath`, `\Ustopmath` and their `display` forms.
    Shift { start: bool, display: bool },
}

/// What LuaTeX's `\toksapp` (end), `\tokspre` (front) and their `e`, `g` and `x` forms do.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, Serialize, Deserialize)]
pub struct Combine {
    pub front: bool,
    pub expand: bool,
    pub global: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, Serialize, Deserialize)]
pub enum Syntax {
    Nothing,
    /// Obeyed for nothing the document sees, and nothing goes onto the list (`\pdfresettimer`).
    NoEffect,
    /// LuaTeX's `\U…` commands that stand for a math list's own characters or build an atom
    /// ([`crate::engine::ucommands`]).
    UMath(UMath),
    /// LuaTeX's `\letcharcode⟨number⟩⟨token⟩`: `\let` of an active character.
    LetCharCode,
    /// LuaTeX's `\clearmarks⟨class⟩`.
    ClearMarks,
    /// LuaTeX's `\deferred`: the next extension waits for `\shipout`, as without it.
    Deferred,
    /// LuaTeX's `\useboxresource` and `\useimageresource`: a rule specification and an index.
    UseResource,
    /// LuaTeX's `\mathoption`: `old⟨number⟩` or nothing up to 1.22, since 1.24 it ends the run ("obsolete command").
    MathOption,
    CombineToks(Combine),
    /// `\mathord` … `\mathinner`: the next atom's type, tex.web § 1156
    /// (0 ord, 1 op, 2 bin, 3 rel, 4 open, 5 close, 6 punct, 7 inner).
    MathComp(u8),
    /// `\limits`, `\nolimits`, `\displaylimits` (tex.web § 1159).
    Limits,
    Number,
    Dimen,
    Glue,
    /// `\over`, `\atop`, `\above` and their `withdelims` forms (tex.web
    /// § 1181): two delimiters for these, then for `\above…` a dimension.
    Fraction {
        delims: bool,
        dimen: bool,
    },
    /// `\batchmode` … `\errorstopmode`: they set `\interactionmode`
    /// (tex.web § 1264).
    Interaction(u8),
    GeneralText,
    /// `\hyphenation` and `\patterns`, assignments (tex.web § 1210).
    Hyphenation {
        patterns: bool,
    },
    NumberText,
    FontText,
    TwoTexts,
    /// A font. With `ligatures`, `\pdfnoligatures`: an assignment to its ligatures.
    Font {
        ligatures: bool,
    },
    /// `\show⟨token⟩`.
    Token,
    /// `\showthe⟨internal quantity⟩`.
    Internal,
    /// `\hbox`, `\vbox`, `\vtop`, `\vcenter`, `\halign`, `\valign`:
    /// `to⟨dimen⟩` or `spread⟨dimen⟩` (tex.web § 645).
    BoxSpec,
    /// `\hrule`, `\vrule`: any of `width`, `height`, `depth` with a
    /// dimension each (tex.web § 463).
    RuleSpec,
    /// `\setbox⟨number⟩⟨optional =⟩` (tex.web § 1241).
    SetBox,
    /// `\vsplit⟨number⟩to⟨dimen⟩` (tex.web § 1082).
    VSplit,
    /// `\openout⟨number⟩⟨optional =⟩⟨file name⟩` (tex.web § 1351).
    OpenOut,
    /// `\closeout⟨number⟩` (tex.web § 1352).
    CloseOut,
    /// `\textfont⟨number⟩⟨optional =⟩⟨font⟩` (tex.web § 1234).
    FamilyFont,
    /// `\letterspacefont⟨cs⟩⟨font⟩⟨number⟩`, `\pdfcopyfont⟨cs⟩⟨font⟩`.
    CopyFont {
        amount: bool,
    },
    /// `\pdffontexpand⟨font⟩⟨stretch⟩⟨shrink⟩⟨step⟩[autoexpand]`.
    FontExpand,
    /// `\readline⟨number⟩to⟨cs⟩` (etex_man § 3.2).
    ReadLine,
    /// pdfTeX's `\pdfannot`, `\pdfstartlink`, `\pdfdest`, `\pdfoutline`,
    /// `\pdfthread`/`\pdfstartthread`, `\pdfxform`, `\pdfximage`,
    /// `\pdfcolorstack`, `\pdfcatalog`, with the keywords the manual gives.
    PdfAnnot,
    PdfStartLink,
    PdfDest,
    PdfOutline,
    PdfThread,
    PdfXForm,
    PdfXImage,
    PdfColorStack,
    PdfCatalog,
    /// XeTeX's `\XeTeXlinebreaklocale⟨file name⟩` and relatives.
    FileName,
    /// `\Umathchardef⟨cs⟩=⟨class⟩⟨family⟩⟨slot⟩`, `\Umathcharnumdef⟨cs⟩=⟨n⟩`.
    UMathCharDef {
        num: bool,
    },
    /// This many numbers.
    Numbers(u8),
    /// LuaTeX's `\setfontid⟨number⟩`: selects the font of that number.
    SetFontId,
    /// `\Umathaccent`: LuaTeX's keywords, then class, family and slot.
    MathAccent,
    /// `\XeTeXinputencoding⟨name⟩`, or `\XeTeXdefaultencoding⟨name⟩`.
    InputEncoding {
        default: bool,
    },
    /// `\XeTeXpicfile⟨file name⟩` and `\XeTeXpdffile`, with the page, box
    /// and scaling keywords of the XeTeX reference.
    PicFile,
    /// No operands, a whatsit node on the list: pdfTeX's `\pdfendlink`,
    /// `\pdfsave`, `\pdfrestore`, `\pdfendthread` (none can be
    /// `\immediate`).
    Whatsit,
    /// `\nonscript`: glue in math that cancels the next in script styles.
    NonScript,
    /// `\setlanguage⟨number⟩`: a whatsit in horizontal mode, elsewhere an
    /// illegal case that scans nothing (tex.web § 1377).
    SetLanguage,
    /// `\showlists`, `\showgroups`, `\showifs`: no operand, output to the log alone (tex.web § 1293).
    Show,
    /// `\/` (tex.web § 1113).
    ItalicCorrection,
    /// pTeX's `\yoko`, `\tate`, `\dtou`: the direction of the list that starts.
    Direction(Direction),
    /// `\enablecjktoken`, `\disablecjktoken`, `\forcecjktoken`, as `\currentcjktoken` numbers them.
    CjkToken(u8),
}

/// An expandable primitive that yields text (tex.web § 468, `convert`; the
/// e-TeX and pdfTeX additions).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, Serialize, Deserialize)]
pub enum Convert {
    EtexRevision,
    PdftexRevision,
    PdftexBanner,
    FontName,
    StrCmp,
    EscapeHex,
    UnescapeHex,
    EscapeString,
    EscapeName,
    FileSize,
    FileModDate,
    FileDump,
    MdFiveSum,
    Match,
    LastMatch,
    UniformDeviate,
    NormalDeviate,
    CreationDate,
    PdfFontName,
    PdfFontObjNum,
    PdfFontSize,
    /// LuaTeX's `\pdffeedback ⟨name⟩`: pdfTeX's `\pdf⟨name⟩`.
    Feedback,
    PageRef,
    XFormName,
    InsertHt,
    MarginKern,
    /// `\leftmarginkern⟨n⟩`.
    LeftMarginKern,
    ColorStackInit,
    /// `\pdfximagebbox⟨image⟩⟨corner⟩`.
    ImageBBox,
    /// `\topmark` and the other marks of the page builder, by their code
    /// (tex.web § 382: top, first, bot, split first, split bot).
    Mark(u8),
    /// e-TeX's `\topmarks⟨number⟩` and relatives, by the same code.
    Marks(u8),
    /// `\pdfprimitive⟨cs⟩`: the primitive of that name, whatever the name
    /// means now.
    Primitive,
    /// `\XeTeXrevision`.
    XetexRevision,
    /// LuaTeX's `\fontid⟨font⟩`: the font's number.
    FontId,
    /// LuaTeX's `\eTeXVersion`: version and revision in one.
    EtexFullVersion,
    /// LuaTeX's `\formatname`.
    FormatName,
    LuatexBanner,
    LuatexRevision,
    /// LuaTeX's `\mathstyle`: the number of the style in force, -1 outside math.
    MathStyle,
    /// LuaTeX's `\Umathcharclass`, `\Umathcharfam` and `\Umathcharslot`:
    /// that part of a character's math code.
    MathCodePart(u8),
    /// LuaTeX's `\dvifeedback` and `\dvivariable`: an error in a PDF run, nothing in a DVI run, whose backend
    /// knows no name (LuaTeX manual, "Backend").
    NoBackend,
    /// LuaTeX's `\immediateassignment`, and `\immediateassigned{…}` for `many`: run in expansion.
    Assign {
        many: bool,
    },
    /// XeTeX's names of a font's variations, features, selectors, glyphs.
    Xetex(XeQuery),
    /// `\Uchar⟨number⟩`: the character, of category 12 (10 for a space);
    /// XeTeX's `\Ucharcat⟨number⟩⟨number⟩`: of the category given.
    Uchar {
        catcode: bool,
    },
    Ptex(PtexText),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, Serialize, Deserialize)]
pub enum Arith {
    Advance,
    Multiply,
    Divide,
}

named_enum! {
    #[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, Serialize, Deserialize)]
    pub enum LoadKind {
        Package => "package",
        Class => "class",
        Input => "input",
        Include => "include",
        Conditional => "conditional",
        Inherited => "inherited",
        /// A Lua module a `require` or `dofile` in `\directlua` reads.
        Lua => "lua",
        /// A font's metrics (`.tfm`) or a native font (`.otf`, `.ttf`) a
        /// `\font` loads: read, though never as TeX.
        Font => "font",
    }
}

/// The LaTeX commands whose argument names a file to load.
pub const LOAD_COMMANDS: [(&str, LoadKind); 10] = [
    ("input", LoadKind::Input),
    ("subfile", LoadKind::Input),
    ("InputIfFileExists", LoadKind::Input),
    ("include", LoadKind::Include),
    ("usepackage", LoadKind::Package),
    ("RequirePackage", LoadKind::Package),
    ("RequirePackageWithOptions", LoadKind::Package),
    ("documentclass", LoadKind::Class),
    ("LoadClass", LoadKind::Class),
    ("LoadClassWithOptions", LoadKind::Class),
];

/// How `cs` loads, where it is one of [`LOAD_COMMANDS`].
pub fn load_command(cs: &str) -> Option<LoadKind> {
    LOAD_COMMANDS.iter().find(|(name, _)| *name == cs).map(|(_, kind)| *kind)
}

/// What a LuaTeX primitive of the Lua interface does.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, Serialize, Deserialize)]
pub enum LuaOp {
    /// `\directlua{…}`: the expanded text is Lua, run at once; what it
    /// prints is read next.
    Direct,
    /// `\latelua{…}`: the same, run when the page is shipped out.
    Late,
    /// `\luaescapestring{…}`: the expanded text, escaped for a Lua string.
    Escape,
    /// `\initcatcodetable n`: table `n` holds the IniTeX catcodes.
    InitCatcodes,
    /// `\savecatcodetable n`: table `n` holds the catcodes in force.
    SaveCatcodes,
    /// `\catcodetable n`: table `n`'s catcodes come in force, locally.
    SelectCatcodes,
    /// `\luafunction n` and `\luabytecode n`, which expand, and their
    /// `…call` forms, which do not: a function of `lua.get_functions_table()`,
    /// or one of `lua.bytecode`.
    Call { bytecode: bool, protected: bool },
    /// `\lateluafunction n`: at shipout.
    LateCall,
    /// `\luadef⟨cs⟩=n`: a command that calls function `n`, unexpandable
    /// after `\protected`.
    Def,
}

impl LoadKind {
    pub fn is_package(self) -> bool {
        matches!(self, LoadKind::Package | LoadKind::Class | LoadKind::Inherited)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, Serialize, Deserialize)]
pub enum OccKind {
    Label,
    Ref,
    Cite,
    Bibliography,
    Graphics,
    Section,
    BeginEnvironment,
    EndEnvironment,
    /// The environment itself stepped the counter `\ref` names, no command in its body.
    Numbered,
    PassedOption,
    Identification,
    Message,
    Catcode,
    Write,
    ShellEscape,
    /// The body of a `\directlua` or `\latelua`.
    Lua,
    /// A file a batch run wrote from sources it read line by line, as docstrip does.
    Generate,
    /// An entry of a bibliography: the key a `\bibitem` writes to the `.aux`
    /// file for `\bibcite`.
    BibItem,
    /// A key a document call declares while it runs: a name it defines is
    /// made of its argument (`\newglossaryentry{k}` defines `\glo@k@name`).
    Key,
    /// A read of a name of a [`OccKind::Key`]'s shape.
    KeyUse,
    /// A key a written line carries for the program that reads its file
    /// (`\indexentry`, `\glossaryentry`).
    Entry,
    /// A character built with `\accent` rather than taken from the font.
    Accent,
    /// What the document hands the PDF writer: a `\pdfliteral`, a `\pdfobj`
    /// or a `\special`, with the payload as its key.
    Pdf,
    /// The BibTeX style a `\bibstyle` line of the `.aux` file names.
    BibStyle,
    /// A line for a list file that is no [`OccKind::Section`]: a caption (its detail the level, `figure`), or what
    /// the document itself writes there with `\addtocontents` (its detail `.` and the list, `.toc`).
    Contents,
}

impl OccKind {
    /// The name the configuration uses for this kind.
    pub fn named(name: &str) -> Option<OccKind> {
        [
            OccKind::Label,
            OccKind::Ref,
            OccKind::Cite,
            OccKind::Bibliography,
            OccKind::Graphics,
            OccKind::Section,
            OccKind::Write,
            OccKind::ShellEscape,
            OccKind::Lua,
            OccKind::BibItem,
            OccKind::Key,
            OccKind::KeyUse,
            OccKind::Entry,
            OccKind::EndEnvironment,
            OccKind::Numbered,
            OccKind::PassedOption,
        ]
        .into_iter()
        .find(|kind| kind.as_str() == name)
    }

    /// The kind whose occurrence defines the key this one refers to.
    pub fn target(self) -> Option<OccKind> {
        match self {
            OccKind::Ref => Some(OccKind::Label),
            OccKind::Cite => Some(OccKind::BibItem),
            OccKind::KeyUse => Some(OccKind::Key),
            _ => None,
        }
    }

    /// What an occurrence of this kind does to its key: `def` defines it,
    /// `use` refers to it (an index entry to none); `None` for no key.
    pub fn role(self) -> Option<&'static str> {
        match self {
            OccKind::Label | OccKind::BibItem | OccKind::Key => Some("def"),
            OccKind::Entry => Some("use"),
            _ => self.target().map(|_| "use"),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            OccKind::Label => "label",
            OccKind::Ref => "ref",
            OccKind::Cite => "cite",
            OccKind::Bibliography => "bibliography",
            OccKind::Graphics => "graphics",
            OccKind::Section => "section",
            OccKind::BeginEnvironment => "begin-environment",
            OccKind::EndEnvironment => "end-environment",
            OccKind::Numbered => "numbered-environment",
            OccKind::PassedOption => "passed-option",
            OccKind::Identification => "identification",
            OccKind::Message => "message",
            OccKind::Write => "write",
            OccKind::ShellEscape => "shell-escape",
            OccKind::Lua => "lua",
            OccKind::Catcode => "catcode",
            OccKind::Generate => "generate",
            OccKind::BibItem => "bibitem",
            OccKind::Key => "key",
            OccKind::KeyUse => "key-use",
            OccKind::Entry => "entry",
            OccKind::Accent => "accent",
            OccKind::Pdf => "pdf",
            OccKind::Contents => "contents",
            OccKind::BibStyle => "bib-style",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, Serialize, Deserialize)]
pub enum KeyDialect {
    /// LaTeX 2022 kernel `\DeclareKeys`.
    Kernel,
    /// `l3keys`.
    L3,
}

impl KeyDialect {
    pub fn as_str(self) -> &'static str {
        match self {
            KeyDialect::Kernel => "kernel",
            KeyDialect::L3 => "l3keys",
        }
    }
}

/// Text a gullet primitive expands to.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, Serialize, Deserialize)]
pub enum TextOf {
    String,
    Meaning,
    The,
    Number,
    Roman,
    Detokenize,
    JobName,
}

/// One of TeX's per-character code tables (tex.web § 230).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, Serialize, Deserialize)]
pub enum CodeTable {
    Lower,
    Upper,
    Space,
    Math,
    Delimiter,
    /// pTeX's penalties before and after a character (ptex-manual.pdf § 3.3).
    PreBreak,
    PostBreak,
    /// Whether space goes between a Latin character and a kanji, by the one and by the other (§ 3.2).
    Xsp,
    InhibitXsp,
    /// `\kansujichar⟨digit⟩`.
    Kansuji,
}

impl CodeTable {
    pub fn as_str(self) -> &'static str {
        match self {
            CodeTable::Lower => "lccode",
            CodeTable::Upper => "uccode",
            CodeTable::Space => "sfcode",
            CodeTable::Math => "mathcode",
            CodeTable::Delimiter => "delcode",
            CodeTable::PreBreak => "prebreakpenalty",
            CodeTable::PostBreak => "postbreakpenalty",
            CodeTable::Xsp => "xspcode",
            CodeTable::InhibitXsp => "inhibitxspcode",
            CodeTable::Kansuji => "kansujichar",
        }
    }

    /// The IniTeX default for a character (tex.web § 232): letters map to
    /// their own case pair, everything else to zero.
    pub fn default_for(self, c: char) -> i64 {
        match self {
            CodeTable::Lower if c.is_ascii_alphabetic() => c.to_ascii_lowercase() as i64,
            CodeTable::Upper if c.is_ascii_alphabetic() => c.to_ascii_uppercase() as i64,
            // tex.web § 232: `\sfcode` is 1000 for everything but an
            // uppercase letter, which starts at 999.
            CodeTable::Space if c.is_ascii_uppercase() => 999,
            CodeTable::Space => 1000,
            CodeTable::Math if c.is_ascii_digit() => c as i64 + 0x7000,
            CodeTable::Math if c.is_ascii_alphabetic() => c as i64 + 0x7100,
            CodeTable::Math => c as i64,
            // tex.web § 240: every `\delcode` is -1 but that of `.`.
            CodeTable::Delimiter if c == '.' => 0,
            CodeTable::Delimiter => -1,
            // `euptex -ini`
            CodeTable::Xsp if c.is_ascii_alphanumeric() => 3,
            CodeTable::InhibitXsp => 3,
            CodeTable::Kansuji => {
                "〇一二三四五六七八九".chars().nth(c as usize).and_then(crate::engine::kanji::code_of).unwrap_or(0)
            }
            _ => 0,
        }
    }
}

/// The primitives whose text goes to the PDF writer: pdfTeX's `\pdfliteral` and
/// `\pdfobj` (pdfTeX manual, "PDF objects"), LuaTeX's `\pdfextension` (LuaTeX manual
/// § 3.2.2), and `\special`, which dvipdfmx and XeTeX read as `pdf:` commands.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, Serialize, Deserialize)]
pub enum PdfOp {
    Literal,
    Object,
    Special,
    Extension,
    /// LuaTeX's `\pdfvariable ⟨name⟩ ⟨equals⟩ ⟨value⟩`.
    Variable,
}

/// The commands of pdfTeX that end a run with DVI output (pdftex.web `check_pdfoutput`, probed with pdfTeX 1.40.29). The
/// others warn, or are settings and queries.
const PDF_ONLY: [&str; 34] = [
    "pdfannot",
    "pdfcolorstack",
    "pdfdest",
    "pdfendlink",
    "pdfendthread",
    "pdffakespace",
    "pdffontattr",
    "pdfincludechars",
    "pdfinterwordspaceoff",
    "pdfinterwordspaceon",
    "pdfliteral",
    "pdfmapfile",
    "pdfmapline",
    "pdfnames",
    "pdfnobuiltintounicode",
    "pdfobj",
    "pdfoutline",
    "pdfrefobj",
    "pdfrefxform",
    "pdfrefximage",
    "pdfrestore",
    "pdfrunninglinkoff",
    "pdfrunninglinkon",
    "pdfsave",
    "pdfsetmatrix",
    "pdfsnaprefpoint",
    "pdfsnapy",
    "pdfsnapycomp",
    "pdfspacefont",
    "pdfstartlink",
    "pdfstartthread",
    "pdfthread",
    "pdfxform",
    "pdfximage",
];

/// Whether the command `p` named `name` writes into a PDF, so `engine` refuses it while the output is DVI.
pub fn pdf_only(engine: Engine, p: Primitive, name: &str) -> bool {
    match (engine, p) {
        // LuaTeX manual, "The backend": `\pdfextension` and the resources
        (Engine::LuaTeX, Primitive::Pdf(PdfOp::Extension)) => true,
        (Engine::LuaTeX, Primitive::Command(s)) => {
            matches!(s, Syntax::PdfXForm | Syntax::PdfXImage | Syntax::UseResource)
        }
        (Engine::PdfTeX, Primitive::Pdf(_) | Primitive::Command(_)) => PDF_ONLY.binary_search(&name).is_ok(),
        _ => false,
    }
}

/// What a typesetting primitive scans before the material it sets. It matters when
/// a token list is read as text: hyperref drops the primitive and the value it scans
/// from a PDF string (hyperref.sty, `\HyPsd@CheckCatcodes`).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, Serialize, Deserialize)]
pub enum Typeset {
    /// Boxes, rules and the glue orders: nothing precedes the material.
    Plain,
    /// `\penalty`: a number.
    Number,
    /// `\kern`, `\raise`, `\lower`, `\moveleft`, `\moveright`: a dimension.
    Dimen,
    /// `\hskip`, `\vskip`, `\mskip`: glue.
    Glue,
    /// `\left`, `\right`, `\middle`: a delimiter, which is one character or
    /// one control sequence (tex.web § 1161).
    Delimiter,
}

/// What a token held back waits for. tex.web § 265 makes `\aftergroup` and
/// `\afterassignment` two commands, so a copy such as `\tex_aftergroup:D` carries which one it is.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, Serialize, Deserialize)]
pub enum Deferred {
    /// `\aftergroup`: the end of the current group (tex.web § 326).
    Group,
    /// `\afterassignment`: the next assignment (tex.web § 1269).
    Assignment,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, Serialize, Deserialize)]
pub enum Primitive {
    Def {
        global: bool,
        expand: bool,
    },
    Let {
        global: bool,
        future: bool,
    },
    Prefix(Prefix),

    ExpandAfter,
    NoExpand,
    /// What a token behind `\noexpand`'s `dont_expand` marker means to
    /// `\ifx` (tex.web § 358): `relax` with `no_expand_flag`.
    DontExpand,
    /// satex's own marker where a skip begun in another file reached this file:
    /// the path that skips on as TeX does, `nested` levels deep, and the one that ended it.
    SkipCrossing {
        nested: u8,
        to_fi: bool,
    },
    Csname,
    /// LuaTeX's `\begincsname`: `\csname` that leaves an undefined name
    /// undefined and expands to nothing then.
    BeginCsname,
    /// LuaTeX's `\lastnamedcs`: the name the last `\csname`,
    /// `\begincsname` or `\ifcsname` built.
    LastNamedCs,
    Endcsname,
    /// A primitive that expands to text: `\string`, `\meaning`, `\the`,
    /// `\number`, `\romannumeral`, `\detokenize`, `\jobname`.
    Text(TextOf),
    /// `\unexpanded`: the group stands, and `\edef` stores it unexpanded
    /// (eTeX manual § 3.4).
    Reinject,
    /// `\scantokens`: the group is written out as characters and read again under the
    /// category codes now in force (eTeX manual § 3.9). LuaTeX's `\scantextokens` adds
    /// no `\endlinechar` to the last line and no `\everyeof` (LuaTeX manual).
    ScanTokens {
        text: bool,
    },
    /// `\use:n` and its relatives: read that many arguments and leave them in
    /// the input, where the expansion carries on over them (interface3,
    /// "Selecting tokens").
    Use(u8),
    /// `\expanded`, `\use:e`: expand the group, then re-inject the result.
    Expanded,

    If(Cond),
    Else,
    Or,
    Fi,
    Unless,
    BeginGroup,
    EndGroup,
    /// `\aftergroup`, `\afterassignment`.
    Defer(Deferred),

    Allocate(RegKind),
    Register(RegKind),
    RegisterDef(RegKind),
    /// `\font\name=file at size`: defines the control sequence as a font
    /// identifier (tex.web § 1256).
    FontDef,
    /// `\openin`, `\closein`, `\read`: the input streams `\ifeof` asks about.
    OpenIn,
    CloseIn,
    Read,
    Arith(Arith),
    IntegerParameter,
    DimenParameter,
    CatcodeAssign,
    /// `\lccode`, `\uccode` and the other per-character code tables
    /// (tex.web § 1230), which take a character code before the `=`.
    CharCode(CodeTable),
    /// `\uppercase`/`\lowercase` (tex.web § 1288).
    CaseShift(CodeTable),

    Load(LoadKind),
    Endinput,

    End,

    Message {
        error: bool,
    },
    /// `\write⟨number⟩{…}`; stream 18 is the shell (TeX Live, "Shell escape").
    Write,
    /// `\numexpr`, `\dimexpr`, `\glueexpr`, `\muexpr` (eTeX manual § 3.5).
    Expr(RegKind),
    Relax,
    /// A primitive that only sets page material (a box, rule, glue, kern, penalty;
    /// The TeXbook, chs. 11-14). satex does not build pages, so these contribute no text.
    Typeset(Typeset),
    /// LuaTeX's Lua interface and catcode tables (LuaTeX manual, "Lua related
    /// primitives"); [`crate::plugins::lua`] runs them.
    Lua(LuaOp),
    /// `\accent⟨number⟩`: an accent the typesetter builds over the character
    /// that follows (tex.web § 1123).
    Accent,
    /// A primitive whose text goes to the PDF writer.
    Pdf(PdfOp),
    /// LuaTeX's `\alignmark`/`\aligntab` stand for `#`/`&` where a definition or
    /// alignment is scanned (LuaTeX manual, "Macros"); `\ifx` tells them apart.
    AlignMark,
    AlignTab,
    /// TeX's glue, muglue and token-list parameters (tex.web §§ 224, 230).
    GlueParameter {
        mu: bool,
    },
    TokensParameter,
    LastItem(LastItem),
    Special(Special),
    FontParam(FontParam),
    /// A control sequence Lua defined with `token.set_lua`: it calls
    /// function `id` of `lua.get_functions_table()`; `protected` ones are
    /// not expanded.
    LuaCall {
        id: u32,
        protected: bool,
    },
    /// A font identifier (tex.web § 1257): the font it selects, numbered in
    /// the order the fonts were loaded, `\nullfont` being 0.
    FontIdent(u32),
    Command(Syntax),
    Convert(Convert),
    /// A command whose meaning depends on the mode or changes it
    /// (tex.web §§ 1045-1200, `main_control`).
    Mode(ModeCmd),
    /// `\ignorespaces` (tex.web § 1045): the next non-blank token after
    /// expansion is read as a command.
    IgnoreSpaces,
}

impl Primitive {
    /// A parameter TeX itself reads while it typesets (`\parskip`,
    /// `\tolerance`, `\everypar`), tex.web §§ 224, 236, 247, 230.
    pub fn is_parameter(self) -> bool {
        matches!(
            self,
            Primitive::IntegerParameter
                | Primitive::DimenParameter
                | Primitive::GlueParameter { .. }
                | Primitive::TokensParameter
        )
    }
}

/// A command of TeX's stomach that the mode governs (tex.web § 1045 cases
/// on `abs(mode)+cur_cmd`).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, Serialize, Deserialize)]
pub enum ModeCmd {
    /// `\par` (tex.web § 1094).
    Par,
    /// `\indent`, `\noindent` (tex.web § 1090 `start_par`).
    StartPar { indent: bool },
    /// pdfTeX's `\quitvmode`: a paragraph starts in vertical mode.
    QuitVMode,
    /// Horizontal material: in a vertical mode it starts a paragraph and
    /// is read again (tex.web § 1090).
    Horizontal(Material),
    /// Vertical material: in horizontal mode it ends the paragraph first
    /// (tex.web § 1094 `head_for_vmode`).
    Vertical(Material),
    /// `make_box` (tex.web § 1071): `\hbox`, `\vbox`, `\vtop`, `\copy`,
    /// `\lastbox`, `\vsplit`, and `vcenter`'s `\vcenter` (§ 1167).
    Box(BoxCmd),
    /// `\raise`, `\lower` (`vertical`), `\moveleft`, `\moveright`: a
    /// dimension, then a box (tex.web § 1073).
    Shift { vertical: bool },
    /// `\leaders`, `\cleaders`, `\xleaders`: a box or rule, then glue
    /// (tex.web § 1078).
    Leaders,
    /// `\shipout⟨box⟩` (tex.web § 1073).
    ShipOut,
    /// `\insert⟨number⟩{…}` and `\vadjust{…}` (tex.web § 1097).
    Insert { vadjust: bool },
    /// `\noalign{…}` (tex.web § 785).
    NoAlign,
    /// LuaTeX's `\localleftbox{…}` and `\localrightbox{…}`.
    LocalBox,
    /// `\mathchoice{…}{…}{…}{…}` (tex.web § 1172).
    MathChoice,
    /// `\displaystyle` (0), `\textstyle` (2), `\scriptstyle` (4),
    /// `\scriptscriptstyle` (6) (tex.web § 1169).
    MathStyle(u8),
    /// `\eqno`, `\leqno` (tex.web § 1140).
    EqNo,
    /// `\left`, `\middle`, `\right` (tex.web § 1191, etex.ch): a delimiter,
    /// then the math left group closes, or opens, or both.
    LeftRight {
        opens: bool,
        closes: bool,
        /// LuaTeX's `\Uleft`, `\Umiddle`, `\Uright`: keywords before the delimiter.
        options: bool,
    },
}

/// What a [`ModeCmd::Horizontal`] or [`ModeCmd::Vertical`] command scans.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, Serialize, Deserialize)]
pub enum Material {
    /// `\char⟨number⟩`.
    Char,
    /// `\XeTeXglyph⟨number⟩`: a glyph of an OpenType or AAT font by its place there.
    Glyph,
    /// `\unhbox`, `\unhcopy`, `\unvbox`, `\unvcopy`: a register number;
    /// `take` for the forms that leave it void.
    Unpackage { take: bool },
    /// `\pagediscards`, `\splitdiscards` (`true`).
    Discards(bool),
    /// `\vrule`, `\hrule`: a rule specification; not `shown` for LuaTeX's `\novrule` and
    /// `\nohrule`, which take its room.
    Rule { shown: bool },
    /// `\hskip`, `\vskip`: glue.
    Glue,
    /// `\hfil`, `\hfill`, `\hss`, `\hfilneg` and the vertical ones, by `fil_code` and relatives.
    Fil(u8),
    /// `\discretionary{…}{…}{…}` (tex.web § 1117).
    Discretionary,
    /// `\-`.
    Hyphen,
    /// Control space.
    Space,
    /// LuaTeX's `\automaticdiscretionary`: `\exhyphenchar`, where a line may end.
    ExHyphen,
    /// `\noboundary`.
    NoBoundary,
    /// LuaTeX's `\leftghost⟨token⟩`, `\rightghost⟨token⟩`: a character that only kerns.
    Ghost,
    /// LuaTeX's `\wordboundary`, and with a ⟨number⟩ `\boundary` and `\protrusionboundary`.
    Boundary { number: bool },
    /// What a list moved onto the main one holds around its forced breaks: a box (`boxed`) of a size up to `most`, of any
    /// without one, or marks and the like. satex's own, no document names it.
    Rows { boxed: bool, most: Option<crate::engine::value::Scaled> },
    /// The recorded lines and adjusts behind a paragraph's forced break go onto the page. satex's own too.
    Waiting,
    /// A forced break there whose penalty is not known. satex's own too.
    Break,
    /// `\valign`, `\halign`.
    Align,
    /// `\beginL`, `\endL`, `\beginR`, `\endR`: etex.ch's `valign` with a
    /// positive code, a math node where TeX--XeT is on.
    LR,
}

/// The `make_box` commands (tex.web § 1071).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, Serialize, Deserialize)]
pub enum BoxCmd {
    HBox,
    VBox,
    VTop,
    VCenter,
    Copy,
    LastBox,
    VSplit,
}

impl ModeCmd {
    /// What hyperref drops with the command from a PDF string (see
    /// [`pdf_string_skip`]).
    pub fn scan(self) -> Typeset {
        match self {
            ModeCmd::Horizontal(Material::Glue) | ModeCmd::Vertical(Material::Glue) => Typeset::Glue,
            ModeCmd::Shift { .. } => Typeset::Dimen,
            ModeCmd::LeftRight { .. } => Typeset::Delimiter,
            _ => Typeset::Plain,
        }
    }
}

pub fn category(p: Primitive) -> &'static str {
    use Primitive as P;
    match p {
        P::Def { .. } => "macro",
        P::Let { .. } => "alias",
        P::Allocate(_) | P::RegisterDef(_) => "register",
        _ => "macro",
    }
}

pub const TEX: &str = "tex.web";
pub const ETEX: &str = "The eTeX manual";
pub const PDFTEX: &str = "The pdfTeX manual";
pub const XETEX: &str = "The XeTeX reference";
pub const LUATEX: &str = "The LuaTeX reference manual";
pub const PTEX: &str = "The pTeX manual";
pub const EPTEX: &str = "The e-pTeX manual";
/// The set LuaTeX's `tex.extraprimitives` has the primitive `name` in, as its binary answers.
pub fn luatex_set(name: &str) -> &'static str {
    match name {
        "directlua" => "core",
        "Uleft" | "Umiddle" | "Uright" | "boundary" | "deferred" | "exhyphenchar" | "firstvalidlanguage" | "glet"
        | "hpack" | "middle" | "protrusionboundary" | "showstream" | "tpack" | "vpack" | "wordboundary" => "tex",
        "eTeXVersion" | "eTeXminorversion" | "ignoreprimitiveerror" | "partokencontext" | "partokenname" => "etex",
        _ if ETEX_PRIMITIVES.contains(&name) => "etex",
        _ if primitive_names(Engine::Tex).contains_key(name) => "tex",
        _ => "luatex",
    }
}

/// The manual of the primitive `name` under `engine`: Knuth's TeX or eTeX where it is theirs,
/// else that engine's own, which says what it took over from another.
pub fn manual(name: &str, engine: Engine) -> &'static str {
    match engine {
        _ if ETEX_PRIMITIVES.contains(&name) => ETEX,
        _ if primitive_names(Engine::Tex).contains_key(name) => TEX,
        Engine::XeTeX => XETEX,
        Engine::LuaTeX => LUATEX,
        _ if engine.has_ptex() && PTEX_FROM_PDFTEX.contains(&name) => EPTEX,
        _ if engine.has_ptex() => PTEX,
        _ => PDFTEX,
    }
}

/// The primitive `name` stands for: itself, or the one a `\let` copy means. `None` for a command no engine has.
pub fn primitive_of(name: &str, p: Primitive, engine: Engine) -> Option<&'static str> {
    let names = primitive_names(engine);
    match names.get_key_value(name) {
        Some((own, q)) if *q == p => Some(own),
        _ => names.iter().filter(|(_, q)| **q == p).map(|(n, _)| n.as_str()).min(),
    }
}

/// What a command consumes, as `min` and `max` arguments; `None` max means it depends
/// on what follows (`\halign`, `\csname`). A command that dispatches on a star or the
/// next character takes one more than its body shows (usrguide "Commands with *-forms").
pub fn takes(p: Primitive) -> (u8, Option<u8>) {
    use Primitive as P;
    match p {
        // `\input ⟨file name⟩`.
        P::Load(_) => (1, Some(1)),
        P::Def { .. } => (2, None),
        P::Let { .. } => (2, Some(2)),
        P::Message { .. } => (1, Some(1)),
        P::Write | P::Expr(_) | P::Lua(LuaOp::Direct | LuaOp::Late | LuaOp::Escape) => (1, Some(1)),
        P::Text(_) | P::Expanded => (1, Some(1)),
        _ => (0, Some(0)),
    }
}

/// Whether the gullet expands this primitive (tex.web § 366): conditionals,
/// `\csname`, the convert commands, `\expandafter`, `\noexpand`, eTeX re-injections.
/// Anything else is stomach material an `\edef` body keeps unrun.
pub fn gullet(p: Primitive) -> bool {
    use Primitive as P;
    matches!(
        p,
        P::If(_)
            | P::Else
            | P::Or
            | P::Fi
            | P::Unless
            | P::Csname
            | P::BeginCsname
            | P::LastNamedCs
            | P::Text(_)
            | P::Reinject
            | P::Expanded
            | P::ScanTokens { .. }
            | P::ExpandAfter
            | P::NoExpand
            | P::Use(_)
            | P::Convert(_)
    )
}

pub fn expandable(p: Primitive) -> bool {
    use Primitive as P;
    if let P::LuaCall { protected, .. } = p {
        return !protected;
    }
    !matches!(
        p,
        P::Def { .. }
            | P::Let { .. }
            | P::Prefix(_)
            | P::Endcsname
            | P::BeginGroup
            | P::EndGroup
            | P::Defer(_)
            | P::Register(_)
            | P::RegisterDef(_)
            | P::Arith(_)
            | P::IntegerParameter
            | P::DimenParameter
            | P::CatcodeAssign
            | P::CharCode(_)
            // The TeXbook, ch. 7: `\uppercase` and `\lowercase` are not
            // expandable, so an `\edef` body keeps them literally.
            | P::CaseShift(_)
            | P::Relax
            | P::Typeset(_)
            | P::Expr(_)
            | P::Lua(
                LuaOp::Late
                    | LuaOp::InitCatcodes
                    | LuaOp::SaveCatcodes
                    | LuaOp::SelectCatcodes
                    | LuaOp::Call { protected: true, .. }
                    | LuaOp::LateCall
                    | LuaOp::Def
            )
            | P::Accent
            | P::Pdf(PdfOp::Literal | PdfOp::Special | PdfOp::Object | PdfOp::Extension)
            | P::End
            | P::AlignMark
            | P::AlignTab
            | P::GlueParameter { .. }
            | P::TokensParameter
            | P::LastItem(_)
            | P::Special(_)
            | P::FontParam(_)
            | P::FontIdent(_)
            | P::Command(_)
            // tex.web § 1210: `\font`, `\openin`, `\closein`, `\read`,
            // `\write` and `\message` are commands of the stomach.
            | P::FontDef
            | P::OpenIn
            | P::CloseIn
            | P::Read
            | P::Write
            | P::Message { .. }
            | P::Mode(_)
            | P::IgnoreSpaces
    )
}

/// What `\pdfstringdef` makes of a primitive the gullet left standing: `None`
/// when it contributes text, else the value it scans (dropped with it).
/// hyperref strips unexpandable tokens, scanning past `\penalty`/`\kern`/`\hskip`'s
/// operand (hyperref.sty, `\HyPsd@CheckCatcodes`). A box's contents stay.
pub fn pdf_string_skip(p: Primitive) -> Option<Typeset> {
    match p {
        Primitive::Typeset(scan) => Some(scan),
        Primitive::Mode(cmd) => Some(cmd.scan()),
        Primitive::Accent => Some(Typeset::Number),
        _ if !expandable(p) => Some(Typeset::Plain),
        _ => None,
    }
}

/// Whether a primitive is an assignment (a case of `prefixed_command`, tex.web
/// § 1211), which `\afterassignment` waits for. `\afterassignment` itself is
/// not one, so a second one overwrites the first token instead of releasing it.
pub fn assignment(p: Primitive) -> bool {
    use Primitive as P;
    // `\box` appends a box (§ 1079), it assigns none.
    p != P::Register(RegKind::Box)
        && matches!(
            p,
            P::Def { .. }
                | P::Let { .. }
                | P::Register(_)
                | P::RegisterDef(_)
                | P::Arith(_)
                | P::IntegerParameter
                | P::DimenParameter
                | P::CatcodeAssign
                | P::CharCode(_)
                | P::FontDef
                | P::Read
                | P::GlueParameter { .. }
                | P::TokensParameter
                | P::Special(_)
                | P::FontParam(_)
                | P::FontIdent(_)
                | P::Lua(LuaOp::Def | LuaOp::SelectCatcodes)
                | P::Command(Syntax::CombineToks(_) | Syntax::LetCharCode)
                | P::Command(Syntax::Interaction(_) | Syntax::Hyphenation { .. } | Syntax::Font { ligatures: true })
                | P::Command(Syntax::UMathCharDef { .. } | Syntax::SetFontId)
                | P::Command(Syntax::SetBox | Syntax::FamilyFont | Syntax::CopyFont { .. } | Syntax::ReadLine)
        )
}

/// The ε-TeX primitives (etex_man § 3) and `\tracingstacklevels`, which TeX Live
/// gave every engine but Knuth's TeX (doc/primitive-facts.md).
pub const ETEX_PRIMITIVES: &[&str] = &[
    "TeXXeTstate",
    "beginL",
    "beginR",
    "botmarks",
    "clubpenalties",
    "currentgrouplevel",
    "currentgrouptype",
    "currentifbranch",
    "currentiflevel",
    "currentiftype",
    "detokenize",
    "dimexpr",
    "displaywidowpenalties",
    "eTeXrevision",
    "eTeXversion",
    "endL",
    "endR",
    "everyeof",
    "firstmarks",
    "fontchardp",
    "fontcharht",
    "fontcharic",
    "fontcharwd",
    "glueexpr",
    "glueshrink",
    "glueshrinkorder",
    "gluestretch",
    "gluestretchorder",
    "gluetomu",
    "ifcsname",
    "ifdefined",
    "iffontchar",
    "interactionmode",
    "interlinepenalties",
    "lastlinefit",
    "lastnodetype",
    "marks",
    "middle",
    "muexpr",
    "mutoglue",
    "numexpr",
    "pagediscards",
    "parshapedimen",
    "parshapeindent",
    "parshapelength",
    "predisplaydirection",
    "protected",
    "readline",
    "savinghyphcodes",
    "savingvdiscards",
    "scantokens",
    "showgroups",
    "showifs",
    "showtokens",
    "splitbotmarks",
    "splitdiscards",
    "splitfirstmarks",
    "topmarks",
    "tracingassigns",
    "tracinggroups",
    "tracingifs",
    "tracingnesting",
    "tracingscantokens",
    "tracingstacklevels",
    "unexpanded",
    "unless",
    "widowpenalties",
];

/// ε-TeX's TeX--XeT and `\tracingstacklevels`, which LuaTeX lacks: its
/// directions are `\textdirection` and the rest (LuaTeX manual, "Directions"),
/// and LuaTeX 1.17 has no `\tracingstacklevels` (doc/primitive-facts.md).
const NOT_IN_LUATEX: &[&str] = &["TeXXeTstate", "beginL", "beginR", "endL", "endR", "tracingstacklevels"];

/// The catalog without what the installed engine lacks (`\partokenname` came with TeX Live 2022).
pub fn initial_meanings(it: &mut Interner, engine: Engine) -> HashMap<Sym, Meaning> {
    let binary = crate::project::paths::which(engine.as_str()).ok();
    initial_meanings_of(it, engine, binary.as_deref())
}

/// [`initial_meanings`] of the engine `binary`.
pub fn initial_meanings_of(
    it: &mut Interner,
    engine: Engine,
    binary: Option<&std::path::Path>,
) -> HashMap<Sym, Meaning> {
    let mut table = catalog(it, engine);
    let absent = absent_primitives(engine, binary, |_, ask| ask());
    if !absent.is_empty() {
        table.retain(|sym, _| !absent.contains(it.name(*sym)));
    }
    table
}

/// The catalog names the installed `engine` lacks, asked once per engine with
/// `\ifcsname` in an INITEX run. Empty without the binary. `kept` answers that
/// run's text from a cache or by making it, which takes longer than a kernel load.
/// A probe that gave no answer is said and asked again, not remembered as "none".
pub fn absent_primitives(
    engine: Engine,
    binary: Option<&std::path::Path>,
    kept: impl FnOnce(&str, &dyn Fn() -> Vec<String>) -> Vec<String>,
) -> &'static crate::fixed::HashSet<String> {
    static SETS: Mutex<AbsentSets> = Mutex::new(Vec::new());
    remember_absent(&mut crate::util::lock(&SETS), engine, binary, || probe_absent(engine, binary, kept))
}

type AbsentSets = Vec<(Engine, Option<std::path::PathBuf>, &'static crate::fixed::HashSet<String>)>;

/// `engine`'s set of `sets`, else what `ask` finds; `None` from it is unknown.
fn remember_absent(
    sets: &mut AbsentSets,
    engine: Engine,
    binary: Option<&std::path::Path>,
    ask: impl FnOnce() -> Option<crate::fixed::HashSet<String>>,
) -> &'static crate::fixed::HashSet<String> {
    if let Some((.., s)) = sets.iter().find(|(e, b, _)| *e == engine && b.as_deref() == binary) {
        return s;
    }
    let Some(set) = ask() else {
        let name = engine.as_str();
        crate::project::config::warn(format!("satex: `{name} -ini` failed: assuming it has every primitive"));
        static NONE: std::sync::OnceLock<crate::fixed::HashSet<String>> = std::sync::OnceLock::new();
        return NONE.get_or_init(Default::default);
    };
    let set: &'static _ = Box::leak(Box::new(set));
    sets.push((engine, binary.map(Into::into), set));
    set
}

fn probe_absent(
    engine: Engine,
    binary: Option<&std::path::Path>,
    kept: impl FnOnce(&str, &dyn Fn() -> Vec<String>) -> Vec<String>,
) -> Option<crate::fixed::HashSet<String>> {
    // Knuth's TeX has no `\ifcsname` and a fixed catalog; without a binary there is none to ask.
    let Some(binary) = binary.filter(|_| engine != Engine::Tex) else { return Some(Default::default()) };
    let (_, probe) = probe_text(engine);
    let lines = kept(&probe, &|| ask_engine(engine, binary, &probe).unwrap_or_default());
    absent_of(lines)
}

/// The catalog names of `engine` `binary` has, asked as [`absent_primitives`] asks: a release's
/// own engine for the version database. `None` when the run gave no answer.
pub fn engine_primitives(engine: Engine, binary: &std::path::Path) -> Option<Vec<String>> {
    let (names, probe) = probe_text(engine);
    let absent = absent_of(ask_engine(engine, binary, &probe)?)?;
    Some(names.into_iter().filter(|n| !absent.contains(n)).collect())
}

/// The catalog names an INITEX run can ask about, and the run's text.
fn probe_text(engine: Engine) -> (Vec<String>, String) {
    let mut it = Interner::from_names(Vec::<String>::new());
    let mut names: Vec<String> = catalog(&mut it, engine).keys().map(|s| it.name(*s).to_string()).collect();
    names.retain(|n| n.chars().all(|c| c.is_ascii_alphabetic()));
    names.sort_unstable();
    let body: String =
        names.iter().map(|n| format!("\\ifcsname {n}\\endcsname\\else\\immediate\\write0{{{n}}}\\fi\n")).collect();
    (names, probe_run(engine, &body))
}

/// An INITEX run of `engine` writing what `body` writes to the answer file.
pub fn probe_run(engine: Engine, body: &str) -> String {
    let mut probe = String::from("\\catcode`\\{=1 \\catcode`\\}=2 ");
    // LuaTeX's INITEX starts with TeX's primitives only; a LaTeX format
    // enables the rest the same way.
    if engine.has_luatex() {
        probe.push_str("\\directlua{tex.enableprimitives('',tex.extraprimitives())}");
    }
    probe.push_str("\\immediate\\openout0=probe.out\n");
    probe.push_str(body);
    probe.push_str(&format!("\\immediate\\write0{{{PROBED}}}\\immediate\\closeout0 \\end\n"));
    probe
}

/// The absent names of a probe's answer. No answer, or one without a working `\ifcsname`, says nothing.
fn absent_of(lines: Vec<String>) -> Option<crate::fixed::HashSet<String>> {
    let (done, absent) = lines.split_last()?;
    (done == PROBED && !absent.iter().any(|n| n == "ifcsname")).then(|| absent.iter().cloned().collect())
}

/// The last line of a probe's answer that was not cut short.
const PROBED: &str = "done";

/// What `probe` wrote to `probe.out` in an INITEX run of `binary`, if it ran to its end.
pub fn ask_engine(engine: Engine, binary: &std::path::Path, probe: &str) -> Option<Vec<String>> {
    // a run killed from outside answers the next time
    ask_once(engine, binary, probe).or_else(|| ask_once(engine, binary, probe))
}

fn ask_once(engine: Engine, binary: &std::path::Path, probe: &str) -> Option<Vec<String>> {
    let dir = crate::util::fresh_temp(&format!("satex-probe-{}", engine.as_str())).ok()?;
    let ran = crate::util::write_atomic(&dir.join("probe.tex"), probe.as_bytes()).ok().and_then(|()| {
        let mut command = std::process::Command::new(binary);
        command.arg("-ini");
        if !engine.has_luatex() {
            command.arg("-etex");
        }
        command
            .env("max_print_line", "10000")
            .args(["-interaction=batchmode", "probe.tex"])
            .current_dir(&dir)
            .output()
            .ok()
    });
    let found = ran.and_then(|_| crate::util::read_to_string(dir.join("probe.out")).ok());
    let _ = std::fs::remove_dir_all(&dir);
    let lines: Vec<String> = found?.lines().map(str::to_string).collect();
    (lines.last()? == PROBED).then_some(lines)
}

/// [`Material::Fil`] of `\hfi` and `\vfi`, whose order is below `fil`.
pub const FI: u8 = 4;

/// What the pTeX family has of pdfTeX and XeTeX, as `euptex -ini` answers for every primitive of theirs.
const PTEX_FROM_PDFTEX: [&str; 10] = [
    "expanded",
    "partokencontext",
    "partokenname",
    "showstream",
    "synctex",
    "tracingstacklevels",
    "suppresslongerror",
    "suppressmathparerror",
    "suppressoutererror",
    "ignoreprimitiveerror",
];
/// The ones only ε-TeX's mode has (eptexdoc.pdf).
const EPTEX_FROM_PDFTEX: [&str; 27] = [
    "ifincsname",
    "ifpdfprimitive",
    "pdfcreationdate",
    "pdfelapsedtime",
    "pdffiledump",
    "pdffilemoddate",
    "pdffilesize",
    "pdflastxpos",
    "pdflastypos",
    "pdfmdfivesum",
    "pdfnormaldeviate",
    "pdfpageheight",
    "pdfpagewidth",
    "pdfprimitive",
    "pdfrandomseed",
    "pdfresettimer",
    "pdfsavepos",
    "pdfsetrandomseed",
    "pdfshellescape",
    "pdfstrcmp",
    "pdfuniformdeviate",
    "ignoreprimitiveerror",
    "suppresslongerror",
    "suppressmathparerror",
    "suppressoutererror",
    "Uchar",
    "Ucharcat",
];

/// The catalog of the pTeX family: TeX's, what it took over from other engines, and its own.
fn ptex_catalog(it: &mut Interner, engine: Engine) -> HashMap<Sym, Meaning> {
    use crate::engine::kanji::Code;
    use Primitive as P;
    let etex = engine.has_etex();
    let base = catalog(it, if etex { Engine::PdfTeX } else { Engine::Tex });
    let mut table = base.clone();
    let tex = catalog(it, Engine::Tex);
    table.retain(|sym, _| {
        let name = it.name(*sym);
        tex.contains_key(sym)
            || PTEX_FROM_PDFTEX[..6].contains(&name)
            || etex && (ETEX_PRIMITIVES.contains(&name) || EPTEX_FROM_PDFTEX.contains(&name))
    });
    let taken = catalog(it, Engine::PdfTeX);
    for name in &PTEX_FROM_PDFTEX[..6] {
        let sym = it.intern(name);
        if let Some(meaning) = taken.get(&sym) {
            table.insert(sym, meaning.clone());
        }
    }
    let mut put = |name: &str, p: Primitive| {
        table.insert(it.intern(name), Meaning::Primitive(p));
    };
    for name in "jcharwidowpenalty ptexlineendmode jfam textbaselineshiftfactor scriptbaselineshiftfactor
        scriptscriptbaselineshiftfactor ptextracingfonts"
        .split_whitespace()
    {
        put(name, P::IntegerParameter);
    }
    for name in ["ybaselineshift", "tbaselineshift"] {
        put(name, P::DimenParameter);
    }
    for name in ["kanjiskip", "xkanjiskip"] {
        put(name, P::GlueParameter { mu: false });
    }
    // Spacing alone: what it does to a line's width is unknown wherever kanji stand side by side.
    for name in
        "autospacing noautospacing autoxspacing noautoxspacing inhibitglue disinhibitglue showmode".split_whitespace()
    {
        put(name, P::Command(Syntax::NoEffect));
    }
    for (name, direction) in [("yoko", Direction::Yoko), ("dtou", Direction::Dtou), ("tate", Direction::Tate)] {
        put(name, P::Command(Syntax::Direction(direction)));
    }
    let directions = [
        ("ifydir", "ifybox", Direction::Yoko),
        ("ifddir", "ifdbox", Direction::Dtou),
        ("iftdir", "iftbox", Direction::Tate),
        ("ifmdir", "ifmbox", Direction::Math),
    ];
    for (list, of_box, direction) in directions {
        put(list, P::If(Cond::Direction(direction)));
        put(of_box, P::If(Cond::BoxDirection(direction)));
    }
    put("ifjfont", P::If(Cond::JapaneseFont { tate: false }));
    put("iftfont", P::If(Cond::JapaneseFont { tate: true }));
    for (name, table) in [
        ("prebreakpenalty", CodeTable::PreBreak),
        ("postbreakpenalty", CodeTable::PostBreak),
        ("xspcode", CodeTable::Xsp),
        ("inhibitxspcode", CodeTable::InhibitXsp),
        ("kansujichar", CodeTable::Kansuji),
    ] {
        put(name, P::CharCode(table));
    }
    for (name, number) in [
        ("ptexversion", PtexNumber::Version),
        ("ptexminorversion", PtexNumber::MinorVersion),
        ("uptexversion", PtexNumber::UptexVersion),
        ("epTeXversion", PtexNumber::EpVersion),
        ("pagefistretch", PtexNumber::PageStretch),
    ] {
        put(name, P::LastItem(LastItem::Ptex(number)));
    }
    for (name, text) in [
        ("ptexrevision", PtexText::Revision),
        ("uptexrevision", PtexText::UptexRevision),
        ("kansuji", PtexText::Kansuji),
        ("euc", PtexText::From(Code::Euc)),
        ("sjis", PtexText::From(Code::Sjis)),
        ("jis", PtexText::From(Code::Jis)),
        ("kuten", PtexText::From(Code::Kuten)),
        ("ucs", PtexText::From(Code::Ucs)),
        ("tojis", PtexText::To(Code::Jis)),
        ("toucs", PtexText::To(Code::Ucs)),
        ("ptexfontname", PtexText::FontName),
    ] {
        put(name, P::Convert(Convert::Ptex(text)));
    }
    for (name, how) in [("enablecjktoken", 0), ("disablecjktoken", 1), ("forcecjktoken", 2)] {
        put(name, P::Command(Syntax::CjkToken(how)));
    }
    put("jfont", P::FontDef);
    put("tfont", P::FontDef);
    put("kcatcode", P::Special(Special::KcatCode));
    put("omathcode", P::Special(Special::OmegaCode));
    put("odelcode", P::Special(Special::OmegaCode));
    put("kchar", P::Mode(ModeCmd::Horizontal(Material::Char)));
    put("kchardef", P::RegisterDef(RegKind::Char));
    put("omathchardef", P::Command(Syntax::UMathCharDef { num: true }));
    for name in ["omathchar", "omathaccent", "odelimiter", "oradical"] {
        put(name, P::Command(Syntax::Numbers(1)));
    }
    put("epTeXinputencoding", P::Command(Syntax::InputEncoding { default: false }));
    if etex {
        for name in "currentspacingmode currentxspacingmode lastnodechar lastnodesubtype".split_whitespace() {
            put(name, P::LastItem(LastItem::Ptex(PtexNumber::Untracked)));
        }
        put("currentcjktoken", P::LastItem(LastItem::Ptex(PtexNumber::CjkToken)));
        put("lastnodefont", P::FontDef);
        put("readpapersizespecial", P::IntegerParameter);
        put("Uchar", P::Convert(Convert::Uchar { catcode: false }));
        put("Ucharcat", P::Convert(Convert::Uchar { catcode: true }));
        for name in ["suppresslongerror", "suppressmathparerror", "suppressoutererror"] {
            put(name, P::IntegerParameter);
        }
    }
    put("hfi", P::Mode(ModeCmd::Horizontal(Material::Fil(FI))));
    put("vfi", P::Mode(ModeCmd::Vertical(Material::Fil(FI))));
    table
}

/// Every primitive satex models for `engine`, as the newest engine has it;
/// [`initial_meanings`] drops what the installed binary lacks.
pub fn catalog(it: &mut Interner, engine: Engine) -> HashMap<Sym, Meaning> {
    if engine.has_ptex() {
        return ptex_catalog(it, engine);
    }
    use Primitive as P;
    let mut table: HashMap<Sym, Meaning> = HashMap::with_capacity_and_hasher(512, Default::default());
    let mut put = |it: &mut Interner, name: &str, p: Primitive| {
        if !engine.has_etex() && ETEX_PRIMITIVES.contains(&name) || engine.has_luatex() && NOT_IN_LUATEX.contains(&name)
        {
            return;
        }
        let s = it.intern(name);
        let previous = table.insert(s, Meaning::Primitive(p));
        crate::invariant!(previous.is_none(), "{name} is registered twice, the later entry wins");
    };

    put(it, "def", P::Def { global: false, expand: false });
    put(it, "gdef", P::Def { global: true, expand: false });
    put(it, "edef", P::Def { global: false, expand: true });
    put(it, "xdef", P::Def { global: true, expand: true });
    put(it, "let", P::Let { global: false, future: false });
    put(it, "futurelet", P::Let { global: false, future: true });
    put(it, "global", P::Prefix(Prefix::Global));
    put(it, "long", P::Prefix(Prefix::Long));
    put(it, "outer", P::Prefix(Prefix::Outer));
    put(it, "protected", P::Prefix(Prefix::Protected));
    put(it, "immediate", P::Prefix(Prefix::Immediate));
    put(it, "begingroup", P::BeginGroup);
    put(it, "endgroup", P::EndGroup);
    put(it, "aftergroup", P::Defer(Deferred::Group));
    put(it, "afterassignment", P::Defer(Deferred::Assignment));

    put(it, "expandafter", P::ExpandAfter);
    put(it, "noexpand", P::NoExpand);
    put(it, "csname", P::Csname);
    put(it, "endcsname", P::Endcsname);
    for (n, kind) in [
        ("string", TextOf::String),
        ("meaning", TextOf::Meaning),
        ("the", TextOf::The),
        ("number", TextOf::Number),
        ("romannumeral", TextOf::Roman),
        ("detokenize", TextOf::Detokenize),
        ("jobname", TextOf::JobName),
    ] {
        put(it, n, P::Text(kind));
    }
    put(it, "unexpanded", P::Reinject);
    put(it, "scantokens", P::ScanTokens { text: false });

    put(it, "iftrue", P::If(Cond::True));
    put(it, "iffalse", P::If(Cond::False));
    put(it, "ifx", P::If(Cond::IfX));
    put(it, "ifdefined", P::If(Cond::Defined));
    put(it, "ifcsname", P::If(Cond::Csname));
    put(it, "ifnum", P::If(Cond::Num));
    put(it, "ifdim", P::If(Cond::Dim));
    put(it, "ifodd", P::If(Cond::Odd));
    put(it, "if", P::If(Cond::Chars));
    put(it, "ifcat", P::If(Cond::Catcodes));
    put(it, "ifcase", P::If(Cond::Case));
    put(it, "ifvmode", P::If(Cond::VMode));
    put(it, "ifhmode", P::If(Cond::HMode));
    put(it, "ifinner", P::If(Cond::InnerMode));
    put(it, "ifmmode", P::If(Cond::MathMode));
    for n in ["ifvoid", "ifhbox", "ifvbox"] {
        put(it, n, P::If(Cond::Box));
    }
    put(it, "ifeof", P::If(Cond::Eof));
    put(it, "write", P::Write);
    put(it, "font", P::FontDef);
    put(it, "openin", P::OpenIn);
    put(it, "closein", P::CloseIn);
    put(it, "read", P::Read);
    put(it, "else", P::Else);
    put(it, "or", P::Or);
    put(it, "fi", P::Fi);
    put(it, "unless", P::Unless);

    for (n, k) in [
        ("count", RegKind::Count),
        ("dimen", RegKind::Dimen),
        ("skip", RegKind::Skip),
        ("muskip", RegKind::MuSkip),
        ("toks", RegKind::Toks),
        ("box", RegKind::Box),
    ] {
        put(it, n, P::Register(k));
    }
    for (n, k) in [
        ("countdef", RegKind::Count),
        ("dimendef", RegKind::Dimen),
        ("skipdef", RegKind::Skip),
        ("toksdef", RegKind::Toks),
        ("chardef", RegKind::Char),
        ("mathchardef", RegKind::MathChar),
    ] {
        put(it, n, P::RegisterDef(k));
    }
    put(it, "advance", P::Arith(Arith::Advance));
    put(it, "multiply", P::Arith(Arith::Multiply));
    put(it, "divide", P::Arith(Arith::Divide));
    put(it, "catcode", P::CatcodeAssign);
    for (n, table) in [
        ("lccode", CodeTable::Lower),
        ("uccode", CodeTable::Upper),
        ("sfcode", CodeTable::Space),
        ("mathcode", CodeTable::Math),
        ("delcode", CodeTable::Delimiter),
    ] {
        put(it, n, P::CharCode(table));
    }
    // Integer parameters of TeX82 (TeXbook, appendix B).
    for n in "adjdemerits binoppenalty brokenpenalty deadcycles defaulthyphenchar
        defaultskewchar delimiterfactor displaywidowpenalty doublehyphendemerits
        exhyphenpenalty fam finalhyphendemerits floatingpenalty globaldefs hangafter
        holdinginserts insertpenalties lefthyphenmin righthyphenmin linepenalty looseness mag
        maxdeadcycles outputpenalty pausing postdisplaypenalty predisplaypenalty pretolerance
        prevgraf relpenalty showboxbreadth showboxdepth spacefactor tracingstacklevels uchyph"
        .split_whitespace()
    {
        put(it, n, P::IntegerParameter);
    }
    for n in "boxmaxdepth delimitershortfall displayindent displaywidth emergencystretch
        hangindent hfuzz vfuzz hoffset voffset lineskiplimit mathsurround maxdepth
        nulldelimiterspace overfullrule pagegoal pagetotal pagestretch pagefilstretch
        pagefillstretch pagefilllstretch pageshrink pagedepth predisplaysize prevdepth
        scriptspace splitmaxdepth"
        .split_whitespace()
    {
        put(it, n, P::DimenParameter);
    }
    for n in "escapechar endlinechar newlinechar tolerance hbadness vbadness time day month
        year language hyphenpenalty clubpenalty widowpenalty interlinepenalty"
        .split_whitespace()
    {
        put(it, n, P::IntegerParameter);
    }
    for n in ["parindent", "hsize", "vsize"] {
        put(it, n, P::DimenParameter);
    }

    // tex.web § 537; latex.ltx keeps it as `\@@input` and loads packages,
    // classes and documents through it.
    put(it, "input", P::Load(LoadKind::Input));
    put(it, "endinput", P::Endinput);

    // tex.web § 1052: `\dump` is `stop` too, and ends the job (§ 1335).
    put(it, "end", P::End);
    put(it, "dump", P::End);
    // tex.web § 1279; the kernel's `\PackageWarning`, `\GenericError` and
    // `\typeout` are its own code, which ends in these or in an
    // `\immediate\write` to a stream that is not open.
    put(it, "message", P::Message { error: false });
    put(it, "errmessage", P::Message { error: true });

    // Boxes, glue and penalties (The TeXbook, chs. 11-14), by what each one
    // scans before the material it sets.
    for (n, scan) in
        [("kern", Typeset::Dimen), ("mkern", Typeset::Dimen), ("mskip", Typeset::Glue), ("penalty", Typeset::Number)]
    {
        put(it, n, P::Typeset(scan));
    }
    for n in ["unpenalty", "unkern", "unskip"] {
        put(it, n, P::Typeset(Typeset::Plain));
    }

    // Probed against TeX Live 2026: a name is registered for an engine only where
    // `\meaning` reports the primitive itself. doc/primitive-facts/*.tsv holds the
    // TeX Live 2023 engines; newer names are marked where registered.
    if engine.has_pdftex_extensions() {
        // pdfTeX manual, "Primitives": unprefixed extensions XeTeX and LuaTeX inherited.
        put(it, "partokenname", P::Command(Syntax::Token));
        for n in ["synctex", "showstream"] {
            put(it, n, P::IntegerParameter);
        }
        // pdftex manual, "\expanded": the argument is expanded and replaces it.
        // Unmodeled, the braces become a group, and the kernel's `\use:e` idiom leaks one per use.
        put(it, "expanded", P::Expanded);
    }
    if engine.has_pdftex() {
        // `\pdfoutput` decides `\ifpdf` and every driver test; its value comes from the output plugin.
        put(it, "pdfoutput", P::IntegerParameter);
        // pdfTeX's own integer and dimension parameters, and its kerning codes.
        for n in "pdfmajorversion pdfimageresolution pdfpkresolution pdfimagehicolor
            pdfimageapplygamma pdfgamma pdfimagegamma pdfinfoomitdate pdfomitcharset
            pdfsuppressptexinfo pdfptexuseunderscore pdfappendkern pdfprependkern pdfpagebox
            pdftracingfonts pdfinclusioncopyfonts pdfadjustinterwordglue pdfforcepagebox
            pdfinclusionerrorlevel pdfmovechars pdfomitinfodict pdfomitprocset
            pdfoptionalwaysusepdfpagebox pdfoptionpdfinclusionerrorlevel pdfsuppresswarningdupdest
            pdfsuppresswarningdupmap pdfsuppresswarningpagegroup"
            .split_whitespace()
        {
            put(it, n, P::IntegerParameter);
        }
        // `\pdfoptionpdfminorversion` is `\pdfminorversion` under an older
        // name: one parameter ([`primitive_aliases`]).
        put(it, "pdfoptionpdfminorversion", P::IntegerParameter);
        // Takes a font, not a number, so it sits with `\pdfnoligatures`, not the integer parameters.
        put(it, "pdfnobuiltintounicode", P::Command(Syntax::Font { ligatures: false }));
        // pdfTeX manual: read-only "last" integers; an assignment is an engine error.
        // The value (0 until the run makes annotations, objects, forms or links) needs
        // the PDF writer satex does not run, so it widens.
        for n in "pdfretval pdflastannot pdflastobj pdflastxform pdflastximage
            pdflastximagepages pdflastximagecolordepth pdflastlink"
            .split_whitespace()
        {
            put(it, n, P::LastItem(LastItem::LastXPos));
        }
        for n in "pdfdestmargin pdflinkmargin pdfthreadmargin pdfpxdimen pdfignoreddimen
            pdfeachlineheight pdfeachlinedepth pdffirstlineheight pdflastlinedepth"
            .split_whitespace()
        {
            put(it, n, P::DimenParameter);
        }
        put(it, "pdfximagebbox", P::Convert(Convert::ImageBBox));
    }
    if engine.has_unicode_math() {
        // Unicode math and `\primitive` extensions XeTeX and LuaTeX share: 21-bit math
        // codes, class/family/slot apart or packed in one number.
        put(it, "Umathcode", P::Special(Special::UCode { math: true, num: false }));
        put(it, "Umathcodenum", P::Special(Special::UCode { math: true, num: true }));
        put(it, "Udelcode", P::Special(Special::UCode { math: false, num: false }));
        put(it, "Udelcodenum", P::Special(Special::UCode { math: false, num: true }));
        put(it, "Umathchardef", P::Command(Syntax::UMathCharDef { num: false }));
        put(it, "Umathcharnumdef", P::Command(Syntax::UMathCharDef { num: true }));
        put(it, "Umathchar", P::Command(Syntax::Numbers(3)));
        put(it, "Umathcharnum", P::Command(Syntax::Numbers(1)));
        put(it, "Udelimiter", P::Command(Syntax::Numbers(3)));
        if !engine.has_luatex() {
            // LuaTeX registers its own `\Uradical` below
            put(it, "Uradical", P::Command(Syntax::UMath(UMath::Radical { root: false })));
        }
        put(it, "Umathaccent", P::Command(Syntax::MathAccent));
        put(it, "Uchar", P::Convert(Convert::Uchar { catcode: false }));
        put(it, "ifprimitive", P::If(Cond::Primitive));
        put(it, "primitive", P::Convert(Convert::Primitive));
        put(it, "normaldeviate", P::Convert(Convert::NormalDeviate));
        put(it, "uniformdeviate", P::Convert(Convert::UniformDeviate));
        put(it, "randomseed", P::LastItem(LastItem::RandomSeed));
        put(it, "setrandomseed", P::Command(Syntax::Number));
        put(it, "suppressfontnotfounderror", P::IntegerParameter);
    }
    if engine.has_xetex() {
        // XeTeX reference: unprefixed forms of pdfTeX string and file utilities, OpenType
        // introspection, Unicode line breaking and picture inclusion.
        put(it, "Ucharcat", P::Convert(Convert::Uchar { catcode: true }));
        put(it, "strcmp", P::Convert(Convert::StrCmp));
        put(it, "filesize", P::Convert(Convert::FileSize));
        put(it, "filemoddate", P::Convert(Convert::FileModDate));
        put(it, "filedump", P::Convert(Convert::FileDump));
        put(it, "mdfivesum", P::Convert(Convert::MdFiveSum));
        put(it, "creationdate", P::Convert(Convert::CreationDate));
        put(it, "elapsedtime", P::LastItem(LastItem::ElapsedTime));
        put(it, "shellescape", P::LastItem(LastItem::ShellEscape));
        put(it, "resettimer", P::Command(Syntax::NoEffect));
        put(it, "XeTeXversion", P::LastItem(LastItem::XetexVersion));
        // XeTeX's older spellings of the `\U…` math primitives: the same
        // primitive, `\meaning\XeTeXmathcode` is `\Umathcode`.
        put(it, "XeTeXmathcode", P::Special(Special::UCode { math: true, num: false }));
        put(it, "XeTeXmathcodenum", P::Special(Special::UCode { math: true, num: true }));
        put(it, "XeTeXdelcode", P::Special(Special::UCode { math: false, num: false }));
        put(it, "XeTeXdelcodenum", P::Special(Special::UCode { math: false, num: true }));
        put(it, "XeTeXmathchardef", P::Command(Syntax::UMathCharDef { num: false }));
        put(it, "XeTeXmathcharnumdef", P::Command(Syntax::UMathCharDef { num: true }));
        put(it, "XeTeXmathchar", P::Command(Syntax::Numbers(3)));
        put(it, "XeTeXmathcharnum", P::Command(Syntax::Numbers(1)));
        put(it, "XeTeXdelimiter", P::Command(Syntax::Numbers(3)));
        put(it, "XeTeXradical", P::Command(Syntax::UMath(UMath::Radical { root: false })));
        put(it, "XeTeXmathaccent", P::Command(Syntax::MathAccent));
        put(it, "XeTeXrevision", P::Convert(Convert::XetexRevision));
        for n in "XeTeXdashbreakstate XeTeXgenerateactualtext XeTeXhyphenatablelength
            XeTeXinputnormalization XeTeXinterchartokenstate XeTeXinterwordspaceshaping
            XeTeXlinebreakpenalty XeTeXprotrudechars XeTeXtracingfonts XeTeXupwardsmode
            XeTeXuseglyphmetrics"
            .split_whitespace()
        {
            put(it, n, P::IntegerParameter);
        }
        put(it, "XeTeXlinebreakskip", P::GlueParameter { mu: false });
        put(it, "XeTeXlinebreaklocale", P::Command(Syntax::FileName));
        put(it, "XeTeXinputencoding", P::Command(Syntax::InputEncoding { default: false }));
        put(it, "XeTeXdefaultencoding", P::Command(Syntax::InputEncoding { default: true }));
        put(it, "XeTeXpicfile", P::Command(Syntax::PicFile));
        put(it, "XeTeXpdffile", P::Command(Syntax::PicFile));
        put(it, "XeTeXpdfpagecount", P::LastItem(LastItem::PdfPageCount));
        put(it, "XeTeXglyph", P::Mode(ModeCmd::Horizontal(Material::Glyph)));
        put(it, "XeTeXcharclass", P::Special(Special::CharClass));
        put(it, "XeTeXinterchartoks", P::Special(Special::InterCharToks));
        use XeQuery as Q;
        for (n, q) in [
            ("XeTeXfonttype", Q::FontType),
            ("XeTeXfirstfontchar", Q::FirstFontChar),
            ("XeTeXlastfontchar", Q::LastFontChar),
            ("XeTeXcountglyphs", Q::CountGlyphs),
            ("XeTeXcountvariations", Q::CountVariations),
            ("XeTeXcountfeatures", Q::CountFeatures),
            ("XeTeXvariation", Q::Variation),
            ("XeTeXvariationmin", Q::VariationMin),
            ("XeTeXvariationmax", Q::VariationMax),
            ("XeTeXvariationdefault", Q::VariationDefault),
            ("XeTeXfeaturecode", Q::FeatureCode),
            ("XeTeXcountselectors", Q::CountSelectors),
            ("XeTeXselectorcode", Q::SelectorCode),
            ("XeTeXisexclusivefeature", Q::IsExclusiveFeature),
            ("XeTeXisdefaultselector", Q::IsDefaultSelector),
            ("XeTeXfindvariationbyname", Q::FindVariationByName),
            ("XeTeXfindfeaturebyname", Q::FindFeatureByName),
            ("XeTeXfindselectorbyname", Q::FindSelectorByName),
            ("XeTeXOTcountscripts", Q::OtCountScripts),
            ("XeTeXOTcountlanguages", Q::OtCountLanguages),
            ("XeTeXOTcountfeatures", Q::OtCountFeatures),
            ("XeTeXOTscripttag", Q::OtScriptTag),
            ("XeTeXOTlanguagetag", Q::OtLanguageTag),
            ("XeTeXOTfeaturetag", Q::OtFeatureTag),
            ("XeTeXcharglyph", Q::CharGlyph),
            ("XeTeXglyphindex", Q::GlyphIndex),
            ("XeTeXglyphbounds", Q::GlyphBounds),
        ] {
            put(it, n, P::LastItem(LastItem::Xetex(q)));
        }
        for (n, q) in [
            ("XeTeXvariationname", Q::VariationName),
            ("XeTeXfeaturename", Q::FeatureName),
            ("XeTeXglyphname", Q::GlyphName),
            ("XeTeXselectorname", Q::SelectorName),
        ] {
            put(it, n, P::Convert(Convert::Xetex(q)));
        }
    }
    if engine.has_luatex() {
        // LuaTeX replaced `\pdfoutput` with `\outputmode` (LuaTeX manual,
        // "Changes from pdfTeX").
        put(it, "outputmode", P::IntegerParameter);
        // `\luatexversion` is the version times one hundred, which `ltluatex` and
        // `iftex` test (LuaTeX manual, "Version information"). Read-only, and varies
        // by install, so `last_item` answers it from the probed `luatex --version`.
        put(it, "luatexversion", P::LastItem(LastItem::LuatexVersion));
        // `\directlua{…}` and `\latelua{…}` take Lua text, not TeX (LuaTeX manual, "Lua related primitives").
        for (n, op) in [
            ("directlua", LuaOp::Direct),
            ("latelua", LuaOp::Late),
            ("luaescapestring", LuaOp::Escape),
            ("initcatcodetable", LuaOp::InitCatcodes),
            ("savecatcodetable", LuaOp::SaveCatcodes),
            ("catcodetable", LuaOp::SelectCatcodes),
            ("luafunction", LuaOp::Call { bytecode: false, protected: false }),
            ("luafunctioncall", LuaOp::Call { bytecode: false, protected: true }),
            ("luabytecode", LuaOp::Call { bytecode: true, protected: false }),
            ("luabytecodecall", LuaOp::Call { bytecode: true, protected: true }),
            ("lateluafunction", LuaOp::LateCall),
            ("luadef", LuaOp::Def),
        ] {
            put(it, n, P::Lua(op));
        }
        put(it, "attribute", P::Register(RegKind::Attribute));
        put(it, "attributedef", P::RegisterDef(RegKind::Attribute));
        // `\csstring` is `\string` without the escape character, and
        // `\scantextokens` is `\scantokens` without the file wrapper.
        put(it, "csstring", P::Text(TextOf::String));
        put(it, "scantextokens", P::ScanTokens { text: true });
        // LuaTeX manual, "TeX and LuaTeX primitives" — node attributes,
        // directions, Unicode math, hyphenation control and the rest.
        for (n, p) in crate::engine::umath::names() {
            put(it, &n, P::Special(Special::MathParam(p)));
        }
        for (k, n) in MATH_STYLES.iter().enumerate() {
            put(it, &format!("cramped{n}"), P::Mode(ModeCmd::MathStyle(2 * k as u8 + 1)));
        }
        for (n, u) in [
            ("Usuperscript", UMath::Script { sup: true }),
            ("Usubscript", UMath::Script { sup: false }),
            ("Unosuperscript", UMath::NoScript),
            ("Unosubscript", UMath::NoScript),
            ("Uradical", UMath::Radical { root: false }),
            ("Uroot", UMath::Radical { root: true }),
            ("Uoverdelimiter", UMath::Along { list: true }),
            ("Uunderdelimiter", UMath::Along { list: true }),
            ("Udelimiterover", UMath::Along { list: true }),
            ("Udelimiterunder", UMath::Along { list: true }),
            ("Uhextensible", UMath::Along { list: false }),
            ("Ustack", UMath::Stack),
            ("Uvextensible", UMath::Extensible),
            ("Uskewed", UMath::Skewed { delims: false }),
            ("Uskewedwithdelims", UMath::Skewed { delims: true }),
            ("Ustartmath", UMath::Shift { start: true, display: false }),
            ("Ustopmath", UMath::Shift { start: false, display: false }),
            ("Ustartdisplaymath", UMath::Shift { start: true, display: true }),
            ("Ustopdisplaymath", UMath::Shift { start: false, display: true }),
        ] {
            put(it, n, P::Command(Syntax::UMath(u)));
        }
        for (n, opens, closes) in [("Uleft", true, false), ("Umiddle", true, true), ("Uright", false, true)] {
            put(it, n, P::Mode(ModeCmd::LeftRight { opens, closes, options: true }));
        }
        for (n, s) in [
            ("letcharcode", Syntax::LetCharCode),
            ("clearmarks", Syntax::ClearMarks),
            ("deferred", Syntax::Deferred),
            ("mathoption", Syntax::MathOption),
            // Outside `tex.runtoks` nothing ends.
            ("endlocalcontrol", Syntax::NoEffect),
            // DVI extensions do nothing in a PDF.
            ("dviextension", Syntax::Nothing),
            ("saveboxresource", Syntax::PdfXForm),
            ("useboxresource", Syntax::UseResource),
            ("useimageresource", Syntax::UseResource),
        ] {
            put(it, n, P::Command(s));
        }
        put(it, "dvifeedback", P::Convert(Convert::NoBackend));
        put(it, "dvivariable", P::Convert(Convert::NoBackend));
        put(it, "immediateassignment", P::Convert(Convert::Assign { many: false }));
        put(it, "immediateassigned", P::Convert(Convert::Assign { many: true }));
        put(it, "ifcondition", P::If(Cond::Condition));
        put(it, "hjcode", P::Special(Special::HjCode));
        for (n, number) in [
            ("hyphenationmin", LanguageNumber::WordMin),
            ("prehyphenchar", LanguageNumber::PreHyphen),
            ("posthyphenchar", LanguageNumber::PostHyphen),
            ("preexhyphenchar", LanguageNumber::PreExHyphen),
            ("postexhyphenchar", LanguageNumber::PostExHyphen),
        ] {
            put(it, n, P::Special(Special::LanguageNumber(number)));
        }
        put(it, "leftghost", P::Mode(ModeCmd::Horizontal(Material::Ghost)));
        put(it, "rightghost", P::Mode(ModeCmd::Horizontal(Material::Ghost)));
        put(it, "localleftbox", P::Mode(ModeCmd::LocalBox));
        put(it, "localrightbox", P::Mode(ModeCmd::LocalBox));
        for n in ["lastsavedboxresourceindex", "lastsavedimageresourceindex", "lastsavedimageresourcepages"] {
            put(it, n, P::LastItem(LastItem::Resource));
        }
        // The first three are `\hbox`, `\vbox` and `\vtop` without callbacks.
        for (n, cmd) in [
            ("hpack", ModeCmd::Box(BoxCmd::HBox)),
            ("vpack", ModeCmd::Box(BoxCmd::VBox)),
            ("tpack", ModeCmd::Box(BoxCmd::VTop)),
            ("gleaders", ModeCmd::Leaders),
            ("nohrule", ModeCmd::Vertical(Material::Rule { shown: false })),
            ("novrule", ModeCmd::Horizontal(Material::Rule { shown: false })),
            ("boundary", ModeCmd::Horizontal(Material::Boundary { number: true })),
            ("protrusionboundary", ModeCmd::Horizontal(Material::Boundary { number: true })),
            ("wordboundary", ModeCmd::Horizontal(Material::Boundary { number: false })),
            ("explicitdiscretionary", ModeCmd::Horizontal(Material::Hyphen)),
            ("automaticdiscretionary", ModeCmd::Horizontal(Material::ExHyphen)),
        ] {
            put(it, n, P::Mode(cmd));
        }
        for (prefix, expand, global) in [("", false, false), ("e", true, false), ("g", false, true), ("x", true, true)]
        {
            for (end, front) in [("app", false), ("pre", true)] {
                let how = Combine { front, expand, global };
                put(it, &format!("{prefix}toks{end}"), P::Command(Syntax::CombineToks(how)));
            }
        }
        for (end, named) in [("dir", true), ("direction", false)] {
            for of in ["body", "line", "math", "page", "par", "text"] {
                put(it, &format!("{of}{end}"), P::Special(Special::Direction { named }));
            }
            put(it, &format!("box{end}"), P::Special(Special::BoxDirection { named }));
        }
        // LuaTeX manual, "TeX and LuaTeX primitives": `\global\let`.
        put(it, "glet", P::Let { global: true, future: false });
        put(it, "alignmark", P::AlignMark);
        put(it, "aligntab", P::AlignTab);
        // pdfTeX's `\ifpdfabsnum` and `\ifpdfabsdim` renamed.
        put(it, "ifabsnum", P::If(Cond::AbsNum));
        put(it, "ifabsdim", P::If(Cond::AbsDim));
        // LuaTeX's own integer, dimension and glue parameters. Range-checked or
        // read-only ones are in [`limit`].
        for n in "automatichyphenpenalty explicithyphenpenalty exceptionpenalty
            hyphenpenaltymode automatichyphenmode compoundhyphenmode breakafterdirmode
            discretionaryligaturemode draftmode firstvalidlanguage fixupboxesmode
            glyphdimensionsmode hyphenationbounds localbrokenpenalty localinterlinepenalty
            mathdefaultsmode mathdelimitersmode mathdisplayskipmode mathemptydisplaymode
            matheqnogapstep mathflattenmode mathitalicsmode mathnolimitsmode mathpenaltiesmode
            mathrulesfam mathrulesmode mathrulethicknessmode mathscriptboxmode
            mathscriptcharmode mathscriptsmode mathsurroundmode matheqdirmode nokerns noligs
            nospaces outputbox predisplaygapfactor prebinoppenalty prerelpenalty exhyphenchar shapemode
            suppressifcsnameerror suppresslongerror suppressmathparerror suppressoutererror
            suppressprimitiveerror variablefam tracingfonts luacopyinputnodes"
            .split_whitespace()
        {
            put(it, n, P::IntegerParameter);
        }
        for n in "pageheight pagewidth pxdimen pagebottomoffset pagetopoffset pageleftoffset
            pagerightoffset"
            .split_whitespace()
        {
            put(it, n, P::DimenParameter);
        }
        put(it, "mathsurroundskip", P::GlueParameter { mu: false });
        for (n, c) in [
            ("fontid", Convert::FontId),
            ("eTeXVersion", Convert::EtexFullVersion),
            ("formatname", Convert::FormatName),
            ("luatexbanner", Convert::LuatexBanner),
            ("luatexrevision", Convert::LuatexRevision),
            ("mathstyle", Convert::MathStyle),
            ("Umathcharclass", Convert::MathCodePart(0)),
            ("Umathcharfam", Convert::MathCodePart(1)),
            ("Umathcharslot", Convert::MathCodePart(2)),
            ("insertht", Convert::InsertHt),
        ] {
            put(it, n, P::Convert(c));
        }
        // ε-TeX's and pdfTeX's items under LuaTeX's names; `\eTeXglue…order`
        // counts `fi` too, and so is one less for the infinite orders.
        for (n, l) in [
            ("eTeXminorversion", LastItem::EtexVersion),
            ("eTeXgluestretchorder", LastItem::EtexGlueOrder { shrink: false }),
            ("eTeXglueshrinkorder", LastItem::EtexGlueOrder { shrink: true }),
            ("lastxpos", LastItem::LastXPos),
            ("lastypos", LastItem::LastYPos),
        ] {
            put(it, n, P::LastItem(l));
        }
        put(it, "savepos", P::Command(Syntax::Whatsit));
        put(it, "setfontid", P::Command(Syntax::SetFontId));
        put(it, "copyfont", P::Command(Syntax::CopyFont { amount: false }));
        put(it, "expandglyphsinfont", P::Command(Syntax::FontExpand));
        put(it, "ignoreligaturesinfont", P::Command(Syntax::Font { ligatures: true }));
        // LuaTeX manual, "Font expansion" and "Character protrusion":
        // pdfTeX's `\pdfadjustspacing` and `\pdfprotrudechars` renamed.
        put(it, "adjustspacing", P::IntegerParameter);
        put(it, "protrudechars", P::IntegerParameter);
        put(it, "saveimageresource", P::Command(Syntax::PdfXImage));
        put(it, "begincsname", P::BeginCsname);
        put(it, "lastnamedcs", P::LastNamedCs);
    }

    // The engine primitives: each one's kind, which says what it reads and does (tex.web parts 49 and 30; etex_man § 3).
    for n in "abovedisplayshortskip abovedisplayskip baselineskip belowdisplayshortskip
        belowdisplayskip leftskip lineskip parfillskip parskip rightskip spaceskip
        splittopskip tabskip topskip xspaceskip"
        .split_whitespace()
    {
        put(it, n, P::GlueParameter { mu: false });
    }
    put(it, "thinmuskip", P::GlueParameter { mu: true });
    put(it, "medmuskip", P::GlueParameter { mu: true });
    put(it, "thickmuskip", P::GlueParameter { mu: true });
    for n in "everypar everymath everydisplay everyhbox everyvbox everyjob everycr everyeof
        output errhelp"
        .split_whitespace()
    {
        put(it, n, P::TokensParameter);
    }
    for n in "tracingmacros tracingcommands tracingonline tracingassigns tracinggroups
        errorcontextlines lastlinefit savinghyphcodes savingvdiscards tracingstats
        tracingparagraphs tracingpages tracingoutput tracinglostchars tracingrestores
        predisplaydirection tracingifs tracingscantokens tracingnesting TeXXeTstate
        interactionmode"
        .split_whitespace()
    {
        put(it, n, P::IntegerParameter);
    }
    put(it, "wd", P::Special(Special::BoxDimen));
    put(it, "ht", P::Special(Special::BoxDimen));
    put(it, "dp", P::Special(Special::BoxDimen));
    put(it, "parshape", P::Special(Special::ParShape));
    for n in "interlinepenalties clubpenalties widowpenalties displaywidowpenalties".split_whitespace() {
        put(it, n, P::Special(Special::Penalties));
    }
    put(it, "lastpenalty", P::LastItem(LastItem::Penalty));
    put(it, "lastkern", P::LastItem(LastItem::Kern));
    put(it, "lastskip", P::LastItem(LastItem::Skip));
    put(it, "lastnodetype", P::LastItem(LastItem::NodeType));
    put(it, "badness", P::LastItem(LastItem::Badness));
    put(it, "inputlineno", P::LastItem(LastItem::InputLineNo));
    put(it, "eTeXversion", P::LastItem(LastItem::EtexVersion));
    put(it, "currentgrouplevel", P::LastItem(LastItem::GroupLevel));
    put(it, "currentgrouptype", P::LastItem(LastItem::GroupType));
    put(it, "currentiflevel", P::LastItem(LastItem::IfLevel));
    put(it, "currentiftype", P::LastItem(LastItem::IfType));
    put(it, "currentifbranch", P::LastItem(LastItem::IfBranch));
    put(it, "gluestretch", P::LastItem(LastItem::GlueStretch));
    put(it, "glueshrink", P::LastItem(LastItem::GlueShrink));
    put(it, "gluestretchorder", P::LastItem(LastItem::GlueStretchOrder));
    put(it, "glueshrinkorder", P::LastItem(LastItem::GlueShrinkOrder));
    put(it, "gluetomu", P::LastItem(LastItem::GlueToMu));
    put(it, "mutoglue", P::LastItem(LastItem::MuToGlue));
    put(it, "fontcharwd", P::LastItem(LastItem::FontCharWd));
    put(it, "fontcharht", P::LastItem(LastItem::FontCharHt));
    put(it, "fontchardp", P::LastItem(LastItem::FontCharDp));
    put(it, "fontcharic", P::LastItem(LastItem::FontCharIc));
    put(it, "parshapelength", P::LastItem(LastItem::ParShapeLength));
    put(it, "parshapeindent", P::LastItem(LastItem::ParShapeIndent));
    put(it, "parshapedimen", P::LastItem(LastItem::ParShapeDimen));
    put(it, "fontdimen", P::FontParam(FontParam::Dimen));
    put(it, "hyphenchar", P::FontParam(FontParam::HyphenChar));
    put(it, "skewchar", P::FontParam(FontParam::SkewChar));
    put(it, "nullfont", P::FontIdent(0));
    put(it, "muskipdef", P::RegisterDef(RegKind::MuSkip));
    for n in "showlists showgroups showifs".split_whitespace() {
        put(it, n, P::Command(Syntax::Show));
    }
    put(it, "noboundary", P::Mode(ModeCmd::Horizontal(Material::NoBoundary)));
    put(it, "indent", P::Mode(ModeCmd::StartPar { indent: true }));
    put(it, "-", P::Mode(ModeCmd::Horizontal(Material::Hyphen)));
    put(it, "/", P::Command(Syntax::ItalicCorrection));
    for n in "cr crcr span omit".split_whitespace() {
        put(it, n, P::Command(Syntax::Nothing));
    }
    put(it, "noalign", P::Mode(ModeCmd::NoAlign));
    put(it, "displaylimits", P::Command(Syntax::Limits));
    put(it, "limits", P::Command(Syntax::Limits));
    put(it, "nolimits", P::Command(Syntax::Limits));
    for (k, n) in MATH_STYLES.into_iter().enumerate() {
        put(it, n, P::Mode(ModeCmd::MathStyle(2 * k as u8)));
    }
    put(it, "mathord", P::Command(Syntax::MathComp(0)));
    put(it, "mathop", P::Command(Syntax::MathComp(1)));
    put(it, "mathbin", P::Command(Syntax::MathComp(2)));
    put(it, "mathrel", P::Command(Syntax::MathComp(3)));
    put(it, "mathopen", P::Command(Syntax::MathComp(4)));
    put(it, "mathclose", P::Command(Syntax::MathComp(5)));
    put(it, "mathpunct", P::Command(Syntax::MathComp(6)));
    put(it, "mathinner", P::Command(Syntax::MathComp(7)));
    for n in "underline overline".split_whitespace() {
        put(it, n, P::Command(Syntax::Nothing));
    }
    put(it, "eqno", P::Mode(ModeCmd::EqNo));
    put(it, "leqno", P::Mode(ModeCmd::EqNo));
    for n in ["beginL", "endL", "beginR", "endR"] {
        put(it, n, P::Mode(ModeCmd::Horizontal(Material::LR)));
    }
    // tex.web § 1171: glue that cancels the next in script styles.
    put(it, "nonscript", P::Command(Syntax::NonScript));
    put(it, "pagediscards", P::Mode(ModeCmd::Vertical(Material::Discards(false))));
    put(it, "splitdiscards", P::Mode(ModeCmd::Vertical(Material::Discards(true))));
    put(it, "shipout", P::Mode(ModeCmd::ShipOut));
    put(it, "discretionary", P::Mode(ModeCmd::Horizontal(Material::Discretionary)));
    put(it, "mathchoice", P::Mode(ModeCmd::MathChoice));
    // tex.web § 1058: `fil_code` to `fil_neg_code`.
    for (code, n) in ["hfil", "hfill", "hss", "hfilneg"].into_iter().enumerate() {
        put(it, n, P::Mode(ModeCmd::Horizontal(Material::Fil(code as u8))));
    }
    for (code, n) in ["vfil", "vfill", "vss", "vfilneg"].into_iter().enumerate() {
        put(it, n, P::Mode(ModeCmd::Vertical(Material::Fil(code as u8))));
    }
    put(it, "hskip", P::Mode(ModeCmd::Horizontal(Material::Glue)));
    put(it, "vskip", P::Mode(ModeCmd::Vertical(Material::Glue)));
    put(it, " ", P::Mode(ModeCmd::Horizontal(Material::Space)));
    put(it, "raise", P::Mode(ModeCmd::Shift { vertical: true }));
    put(it, "lower", P::Mode(ModeCmd::Shift { vertical: true }));
    put(it, "moveleft", P::Mode(ModeCmd::Shift { vertical: false }));
    put(it, "moveright", P::Mode(ModeCmd::Shift { vertical: false }));
    for n in ["leaders", "cleaders", "xleaders"] {
        put(it, n, P::Mode(ModeCmd::Leaders));
    }
    put(it, "vadjust", P::Mode(ModeCmd::Insert { vadjust: true }));
    put(it, "left", P::Mode(ModeCmd::LeftRight { opens: true, closes: false, options: false }));
    put(it, "middle", P::Mode(ModeCmd::LeftRight { opens: true, closes: true, options: false }));
    put(it, "right", P::Mode(ModeCmd::LeftRight { opens: false, closes: true, options: false }));
    put(it, "lastbox", P::Mode(ModeCmd::Box(BoxCmd::LastBox)));
    put(it, "batchmode", P::Command(Syntax::Interaction(0)));
    put(it, "nonstopmode", P::Command(Syntax::Interaction(1)));
    put(it, "scrollmode", P::Command(Syntax::Interaction(2)));
    put(it, "errorstopmode", P::Command(Syntax::Interaction(3)));
    // tex.web § 1178: `above_code`, `over_code`, `atop_code`, then `delimited_code` plus each.
    for (n, delims, dimen) in [("above", false, true), ("over", false, false), ("atop", false, false)] {
        put(it, n, P::Command(Syntax::Fraction { delims, dimen }));
        put(it, &format!("{n}withdelims"), P::Command(Syntax::Fraction { delims: true, dimen }));
    }
    put(it, "char", P::Mode(ModeCmd::Horizontal(Material::Char)));
    for n in "mathchar delimiter radical mathaccent".split_whitespace() {
        put(it, n, P::Command(Syntax::Number));
    }
    // An extension that inserts a whatsit (tex.web part 53), except in
    // LuaTeX, where it is an integer parameter (`assign_int`).
    put(it, "setlanguage", if engine.has_luatex() { P::IntegerParameter } else { P::Command(Syntax::SetLanguage) });
    put(it, "closeout", P::Command(Syntax::CloseOut));
    put(it, "showbox", P::Command(Syntax::Number));
    put(it, "copy", P::Mode(ModeCmd::Box(BoxCmd::Copy)));
    put(it, "unhbox", P::Mode(ModeCmd::Horizontal(Material::Unpackage { take: true })));
    put(it, "unvbox", P::Mode(ModeCmd::Vertical(Material::Unpackage { take: true })));
    put(it, "unhcopy", P::Mode(ModeCmd::Horizontal(Material::Unpackage { take: false })));
    put(it, "unvcopy", P::Mode(ModeCmd::Vertical(Material::Unpackage { take: false })));
    put(it, "insert", P::Mode(ModeCmd::Insert { vadjust: false }));
    put(it, "mark", P::Command(Syntax::GeneralText));
    put(it, "showtokens", P::Command(Syntax::GeneralText));
    put(it, "hyphenation", P::Command(Syntax::Hyphenation { patterns: false }));
    put(it, "patterns", P::Command(Syntax::Hyphenation { patterns: true }));
    put(it, "marks", P::Command(Syntax::NumberText));
    put(it, "show", P::Command(Syntax::Token));
    put(it, "showthe", P::Command(Syntax::Internal));
    put(it, "hbox", P::Mode(ModeCmd::Box(BoxCmd::HBox)));
    put(it, "vbox", P::Mode(ModeCmd::Box(BoxCmd::VBox)));
    put(it, "vtop", P::Mode(ModeCmd::Box(BoxCmd::VTop)));
    put(it, "vcenter", P::Mode(ModeCmd::Box(BoxCmd::VCenter)));
    put(it, "halign", P::Mode(ModeCmd::Vertical(Material::Align)));
    put(it, "valign", P::Mode(ModeCmd::Horizontal(Material::Align)));
    put(it, "hrule", P::Mode(ModeCmd::Vertical(Material::Rule { shown: true })));
    put(it, "vrule", P::Mode(ModeCmd::Horizontal(Material::Rule { shown: true })));
    put(it, "setbox", P::Command(Syntax::SetBox));
    put(it, "vsplit", P::Mode(ModeCmd::Box(BoxCmd::VSplit)));
    put(it, "openout", P::Command(Syntax::OpenOut));
    put(it, "textfont", P::Command(Syntax::FamilyFont));
    put(it, "scriptfont", P::Command(Syntax::FamilyFont));
    put(it, "scriptscriptfont", P::Command(Syntax::FamilyFont));
    put(it, "readline", P::Command(Syntax::ReadLine));
    put(it, "eTeXrevision", P::Convert(Convert::EtexRevision));
    put(it, "fontname", P::Convert(Convert::FontName));
    for (code, n) in (0..).zip("topmark firstmark botmark splitfirstmark splitbotmark".split_whitespace()) {
        put(it, n, P::Convert(Convert::Mark(code)));
        put(it, &format!("{n}s"), P::Convert(Convert::Marks(code)));
    }
    put(it, "iffontchar", P::If(Cond::FontChar));
    if engine.has_pdftex() {
        put(it, "pdfpageattr", P::TokensParameter);
        put(it, "pdfpagesattr", P::TokensParameter);
        put(it, "pdfpageresources", P::TokensParameter);
        put(it, "pdfpkmode", P::TokensParameter);
        for n in "pdfadjustspacing pdfcompresslevel pdfdecimaldigits pdfdraftmode
            pdfgentounicode pdfminorversion pdfobjcompresslevel pdfprotrudechars
            pdfuniqueresname"
            .split_whitespace()
        {
            put(it, n, P::IntegerParameter);
        }
        put(it, "pdfhorigin", P::DimenParameter);
        put(it, "pdfvorigin", P::DimenParameter);
        put(it, "pdftexversion", P::LastItem(LastItem::PdftexVersion));
        put(it, "pdfelapsedtime", P::LastItem(LastItem::ElapsedTime));
        put(it, "pdfrandomseed", P::LastItem(LastItem::RandomSeed));
        put(it, "pdfshellescape", P::LastItem(LastItem::ShellEscape));
        for n in "knaccode knbccode knbscode shbscode stbscode".split_whitespace() {
            put(it, n, P::FontParam(FontParam::CharCode(0)));
        }
        put(it, "pdfsave", P::Command(Syntax::Whatsit));
        put(it, "pdfrestore", P::Command(Syntax::Whatsit));
        put(it, "pdfresettimer", P::Command(Syntax::NoEffect));
        for n in "pdfrunninglinkoff pdfrunninglinkon pdfinterwordspaceoff pdfinterwordspaceon pdffakespace"
            .split_whitespace()
        {
            put(it, n, P::Command(Syntax::Nothing));
        }
        put(it, "pdfendlink", P::Command(Syntax::Whatsit));
        put(it, "pdfendthread", P::Command(Syntax::Whatsit));
        put(it, "pdfsnaprefpoint", P::Command(Syntax::Whatsit));
        put(it, "pdfsnapy", P::Command(Syntax::Glue));
        for n in "pdfrefobj pdfrefxform pdfrefximage pdfsetrandomseed pdfsnapycomp".split_whitespace() {
            put(it, n, P::Command(Syntax::Number));
        }
        for n in "pdfmapfile pdfmapline pdftrailer pdftrailerid pdfinfo pdfnames pdfsetmatrix pdfspacefont"
            .split_whitespace()
        {
            put(it, n, P::Command(Syntax::GeneralText));
        }
        put(it, "pdfglyphtounicode", P::Command(Syntax::TwoTexts));
        put(it, "pdffontattr", P::Command(Syntax::FontText));
        put(it, "pdfincludechars", P::Command(Syntax::FontText));
        put(it, "pdfnoligatures", P::Command(Syntax::Font { ligatures: true }));
        put(it, "pdfcopyfont", P::Command(Syntax::CopyFont { amount: false }));
        put(it, "pdffontexpand", P::Command(Syntax::FontExpand));
        put(it, "pdfannot", P::Command(Syntax::PdfAnnot));
        put(it, "pdfstartlink", P::Command(Syntax::PdfStartLink));
        put(it, "pdfdest", P::Command(Syntax::PdfDest));
        put(it, "pdfoutline", P::Command(Syntax::PdfOutline));
        put(it, "pdfthread", P::Command(Syntax::PdfThread));
        put(it, "pdfstartthread", P::Command(Syntax::PdfThread));
        put(it, "pdfxform", P::Command(Syntax::PdfXForm));
        put(it, "pdfximage", P::Command(Syntax::PdfXImage));
        put(it, "pdfcolorstack", P::Command(Syntax::PdfColorStack));
        put(it, "pdfcatalog", P::Command(Syntax::PdfCatalog));
        put(it, "pdftexrevision", P::Convert(Convert::PdftexRevision));
        put(it, "pdftexbanner", P::Convert(Convert::PdftexBanner));
        put(it, "pdfstrcmp", P::Convert(Convert::StrCmp));
        put(it, "pdfescapehex", P::Convert(Convert::EscapeHex));
        put(it, "pdfunescapehex", P::Convert(Convert::UnescapeHex));
        put(it, "pdfescapestring", P::Convert(Convert::EscapeString));
        put(it, "pdfescapename", P::Convert(Convert::EscapeName));
        put(it, "pdffilesize", P::Convert(Convert::FileSize));
        put(it, "pdffilemoddate", P::Convert(Convert::FileModDate));
        put(it, "pdffiledump", P::Convert(Convert::FileDump));
        put(it, "pdfmdfivesum", P::Convert(Convert::MdFiveSum));
        put(it, "pdfmatch", P::Convert(Convert::Match));
        put(it, "pdflastmatch", P::Convert(Convert::LastMatch));
        put(it, "pdfuniformdeviate", P::Convert(Convert::UniformDeviate));
        put(it, "pdfnormaldeviate", P::Convert(Convert::NormalDeviate));
        put(it, "pdfcreationdate", P::Convert(Convert::CreationDate));
        put(it, "pdffontname", P::Convert(Convert::PdfFontName));
        put(it, "pdffontobjnum", P::Convert(Convert::PdfFontObjNum));
        put(it, "pdffontsize", P::Convert(Convert::PdfFontSize));
        put(it, "pdfpageref", P::Convert(Convert::PageRef));
        put(it, "pdfxformname", P::Convert(Convert::XFormName));
        put(it, "pdfinsertht", P::Convert(Convert::InsertHt));
        put(it, "pdfcolorstackinit", P::Convert(Convert::ColorStackInit));
        put(it, "pdfprimitive", P::Convert(Convert::Primitive));
        put(it, "ifpdfabsnum", P::If(Cond::AbsNum));
        put(it, "ifpdfabsdim", P::If(Cond::AbsDim));
        put(it, "ifpdfprimitive", P::If(Cond::Primitive));
    }
    if engine.has_pdftex_extensions() {
        // New in TeX Live 2025 for all three; none of the TeX Live 2023
        // engines has it.
        put(it, "ignoreprimitiveerror", P::IntegerParameter);
        put(it, "partokencontext", P::IntegerParameter);
        put(it, "lpcode", P::FontParam(FontParam::CharCode(0)));
        put(it, "rpcode", P::FontParam(FontParam::CharCode(0)));
        put(it, "leftmarginkern", P::Convert(Convert::LeftMarginKern));
        put(it, "rightmarginkern", P::Convert(Convert::MarginKern));
        put(it, "ifincsname", P::If(Cond::InCsname));
    }
    if matches!(engine, Engine::PdfTeX | Engine::XeTeX) {
        put(it, "pdfpageheight", P::DimenParameter);
        put(it, "pdfpagewidth", P::DimenParameter);
        put(it, "pdflastxpos", P::LastItem(LastItem::LastXPos));
        put(it, "pdflastypos", P::LastItem(LastItem::LastYPos));
        put(it, "pdfsavepos", P::Command(Syntax::Whatsit));
    }
    if matches!(engine, Engine::PdfTeX | Engine::LuaTeX) {
        put(it, "efcode", P::FontParam(FontParam::CharCode(1000)));
        put(it, "tagcode", P::FontParam(FontParam::TagCode { lig: engine == Engine::PdfTeX }));
        put(it, "quitvmode", P::Mode(ModeCmd::QuitVMode));
        put(it, "letterspacefont", P::Command(Syntax::CopyFont { amount: true }));
    }

    put(it, "lowercase", P::CaseShift(CodeTable::Lower));
    put(it, "uppercase", P::CaseShift(CodeTable::Upper));
    // ε-TeX expressions (eTeX manual § 3.5): the operand is an expression,
    // not a number, so they are scanned where a value is wanted.
    put(it, "numexpr", P::Expr(RegKind::Count));
    put(it, "dimexpr", P::Expr(RegKind::Dimen));
    put(it, "glueexpr", P::Expr(RegKind::Skip));
    put(it, "muexpr", P::Expr(RegKind::MuSkip));
    put(it, "accent", P::Accent);
    put(it, "special", P::Pdf(PdfOp::Special));
    if matches!(engine, Engine::PdfTeX) {
        put(it, "pdfliteral", P::Pdf(PdfOp::Literal));
        put(it, "pdfobj", P::Pdf(PdfOp::Object));
    }
    if matches!(engine, Engine::LuaTeX) {
        put(it, "pdfextension", P::Pdf(PdfOp::Extension));
        put(it, "pdffeedback", P::Convert(Convert::Feedback));
        put(it, "pdfvariable", P::Pdf(PdfOp::Variable));
    }

    put(it, "relax", P::Relax);
    put(it, "par", P::Mode(ModeCmd::Par));
    put(it, "noindent", P::Mode(ModeCmd::StartPar { indent: false }));
    put(it, "ignorespaces", P::IgnoreSpaces);

    table
}

/// The primitive each name starts as in `engine`, computed once per engine.
pub fn primitive_names(engine: Engine) -> &'static HashMap<String, Primitive> {
    static TABLES: Mutex<Vec<(Engine, &'static HashMap<String, Primitive>)>> = Mutex::new(Vec::new());
    let mut tables = crate::util::lock(&TABLES);
    if let Some((_, t)) = tables.iter().find(|(e, _)| *e == engine) {
        return t;
    }
    let mut it = Interner::from_names(Vec::<String>::new());
    let table = initial_meanings(&mut it, engine);
    let names = table.into_iter().filter_map(|(s, m)| Some((it.name(s).to_string(), m.prim()?))).collect();
    let names: &'static _ = Box::leak(Box::new(names));
    tables.push((engine, names));
    names
}

/// The character a packed math code carries, in its low 21 bits (XeTeX
/// reference, "Math"; LuaTeX manual, "Math").
const MATH_SLOT_MASK: i64 = 0x1f_ffff;
/// The highest character a packed math code may carry.
const MATH_SLOT_MAX: i64 = 0x10_ffff;
/// XeTeX's active marker, which is a math code of its own.
const MATH_ACTIVE: i64 = 0x1f_ffff;
/// tex.web § 1232: `"8000` is TeX82's active math code.
const MATH_CLASSIC_ACTIVE: i64 = 0x8000;
/// The place a packed math code's class sits at, just above the character.
const MATH_CLASS_UNIT: i64 = MATH_SLOT_MASK + 1;
/// The place its family sits at, just above the three class bits.
const MATH_FAMILY_UNIT: i64 = MATH_CLASS_UNIT * 8;

/// What an engine stores for an assigned math code. XeTeX keeps it as written. LuaTeX
/// splits it into family, class and character and recomposes it (LuaTeX manual, "Math"),
/// dividing towards zero, so a negative code comes back changed: `-2147483647` becomes
/// `-2145386495`. Non-negative codes are unchanged under either engine.
fn recompose_math_code(code: i64, engine: Engine) -> i64 {
    if engine != Engine::LuaTeX {
        return code;
    }
    let (family, class) = (code / MATH_FAMILY_UNIT, code / MATH_CLASS_UNIT % 8);
    family * MATH_FAMILY_UNIT + class * MATH_CLASS_UNIT + (code & MATH_SLOT_MASK)
}

/// XeTeX and LuaTeX keep one math code per character, packed as family, class and
/// character (XeTeX reference; LuaTeX manual, "Math"). TeX82's fifteen-bit code is packed on the way in.
pub fn pack_math_code(code: i64, engine: Engine) -> i64 {
    if !engine.has_unicode_math() {
        return code;
    }
    // XeTeX keeps the active math code as a marker of its own, while LuaTeX
    // packs it like any other, as class 8.
    if engine == Engine::XeTeX && code == MATH_CLASSIC_ACTIVE {
        return MATH_ACTIVE;
    }
    ((code >> 8) & 0xf) << 24 | (code >> 12) << 21 | (code & 0xff)
}

/// Whether a stored math code is the active one (tex.web § 1151).
pub fn math_code_is_active(code: i64, engine: Engine) -> bool {
    code == pack_math_code(MATH_CLASSIC_ACTIVE, engine)
}

/// The class, family and character `\meaning` shows for a packed math code. XeTeX
/// takes the three as bits. LuaTeX divides towards zero, so a negative code shows a
/// class one above its bits: `-14680063` is `"2"FF"000001`, not `"1"FF"000001` (measured on TeX Live 2026).
pub fn split_math_code(code: i64, engine: Engine) -> (i64, i64, i64) {
    let slot = code & MATH_SLOT_MASK;
    if engine != Engine::LuaTeX {
        return (code >> 21 & 7, code >> 24 & 0xff, slot);
    }
    let rest = code / MATH_CLASS_UNIT;
    (rest & 7, rest >> 3 & 0xff, slot)
}

/// What `\the\mathcode` gives for a packed code. XeTeX reads it as TeX82's and gives 0
/// where it does not fit ("Extended mathchar used as mathchar"); LuaTeX hands the packed code over as it stands.
pub fn read_math_code(code: i64, engine: Engine) -> i64 {
    if engine != Engine::XeTeX {
        return code;
    }
    if code == MATH_ACTIVE {
        return MATH_CLASSIC_ACTIVE;
    }
    let (family, class, slot) = ((code >> 24) & 0xff, (code >> 21) & 7, code & MATH_SLOT_MASK);
    if family > 0xf || slot > 0xff { 0 } else { class << 12 | family << 8 | slot }
}

/// What an engine does with a refused value, and what a read gives before anything
/// is assigned. Every [`limit`] entry was measured with `\showthe` on a real engine.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Limit {
    /// The parameter takes `lo..=hi` and starts at `start`. Anything else is an error,
    /// after which `bad` is stored, or the old value stays without one (tex.web §§ 1243, 1244).
    Range { start: i64, lo: i64, hi: i64, bad: Option<i64> },
    /// The parameter is read-only: a write is accepted and ignored, and a
    /// read always gives this value (LuaTeX manual, "Math").
    Fixed(i64),
    /// A packed math code: the engine decides what it refuses and stores. An invalid
    /// one is an error; the recovery is XeTeX's active marker if the low bits ask for it, else zero.
    MathCode { engine: Engine },
}

/// What an engine does with one assigned value.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Taken {
    /// Stored as it is.
    Yes,
    /// Taken without an error, but stored as this: the engine split the
    /// value into fields and put them back together, or replaced a value
    /// it does not take.
    Recomposed(i64),
    /// Refused, and the old value stays.
    Old,
    /// Refused, and this value is stored instead.
    Instead(i64),
}

impl Limit {
    /// What a read gives before any assignment, if the parameter has its own. A code table's default is per character.
    pub fn start(self) -> Option<i64> {
        match self {
            Limit::Range { start, .. } => Some(start),
            Limit::Fixed(value) => Some(value),
            Limit::MathCode { .. } => None,
        }
    }

    /// What the engine does with `value`.
    pub fn take(self, value: i64) -> Taken {
        match self {
            Limit::Range { lo, hi, bad, .. } => match bad {
                _ if (lo..=hi).contains(&value) => Taken::Yes,
                Some(bad) => Taken::Instead(bad),
                None => Taken::Old,
            },
            Limit::Fixed(_) => Taken::Old,
            // Both engines check only the low 21 bits, so a negative value whose
            // character fits is taken. XeTeX falls back to its marker `0x1FFFFF`; LuaTeX to zero.
            Limit::MathCode { engine } => {
                let active = engine == Engine::XeTeX;
                let slot = value & MATH_SLOT_MASK;
                if slot <= MATH_SLOT_MAX || (active && value == MATH_ACTIVE) {
                    let stored = recompose_math_code(value, engine);
                    if stored == value { Taken::Yes } else { Taken::Recomposed(stored) }
                } else if active && slot == MATH_ACTIVE {
                    Taken::Instead(MATH_ACTIVE)
                } else {
                    Taken::Instead(0)
                }
            }
        }
    }

    /// Every value the parameter can hold. An assignment satex cannot pin down joins the old value.
    pub fn reach(self) -> (i64, i64) {
        match self {
            Limit::Range { lo, hi, .. } => (lo, hi),
            Limit::Fixed(value) => (value, value),
            Limit::MathCode { .. } => (crate::engine::value::WORD_MIN, crate::engine::value::WORD_MAX),
        }
    }

    /// Why the engine refused `value`, in the words `assign_char_code` uses
    /// for the same shape.
    pub fn refusal(self, name: &str, value: i64) -> String {
        match self {
            Limit::Range { lo, hi, bad, .. } => {
                let after = match bad {
                    Some(bad) => format!("{bad} is used"),
                    None => "the old value is kept".into(),
                };
                format!("invalid value ({value}) for \\{name}, which takes {lo}..{hi}. {after}")
            }
            Limit::Fixed(reads) => format!("\\{name} is read-only and reads {reads}. This assignment does nothing"),
            Limit::MathCode { .. } => {
                let stored = match self.take(value) {
                    Taken::Instead(stored) => stored,
                    _ => 0,
                };
                format!("invalid math code ({value}) for \\{name}, {stored} is used")
            }
        }
    }
}

/// The parameters an engine range-checks, refuses to change, or starts away from zero.
/// Ranges and recovery values differ by engine, so the engine decides.
pub fn limit(name: &str, engine: Engine, math_modes_assignable: bool) -> Option<Limit> {
    Some(match name {
        // tex.web § 1244: `\prevgraf` may not be negative.
        "prevgraf" => Limit::Range { start: 0, lo: 0, hi: crate::engine::value::WORD_MAX, bad: None },
        // tex.web § 1265 (`new_interaction`): batch, nonstop, scroll and
        // error-stop mode, and § 74 starts a run in the last of them.
        "interactionmode" => Limit::Range {
            start: crate::engine::commands::ERROR_STOP_MODE,
            lo: 0,
            hi: crate::engine::commands::ERROR_STOP_MODE,
            bad: None,
        },
        // LuaTeX manual, "The output routine": `\outputbox` names the box
        // the output routine finds the page in, and starts at 255.
        "outputbox" if engine == Engine::LuaTeX => Limit::Range { start: 255, lo: 0, hi: 65535, bad: None },
        // LuaTeX manual, "Math": these report how the math machinery is
        // built, so a write is accepted and ignored; LuaTeX 1.22 (TeX Live
        // 2025, probed) still takes them as integer parameters.
        "mathnolimitsmode" | "mathitalicsmode" | "mathdelimitersmode"
            if engine == Engine::LuaTeX && !math_modes_assignable =>
        {
            Limit::Fixed(0)
        }
        "mathdefaultsmode" | "mathscriptboxmode" | "mathscriptcharmode"
            if engine == Engine::LuaTeX && !math_modes_assignable =>
        {
            Limit::Fixed(1)
        }
        // tex.web § 1243 (`alter_aux`): "Bad space factor", after which the
        // engine goes on with 1000, which is also a fresh list's.
        "spacefactor" => Limit::Range { start: 1000, lo: 1, hi: 32767, bad: Some(1000) },
        // Packed math codes (XeTeX reference, LuaTeX manual "Math"); only XeTeX has an
        // active marker. `\Umathcharnumdef` recovers the same way.
        "Umathcodenum" | "Umathcharnumdef" | "XeTeXmathcodenum" | "XeTeXmathcharnumdef"
            if engine.has_unicode_math() =>
        {
            Limit::MathCode { engine }
        }
        _ => return None,
    })
}

/// Where an engine's INITEX starts a non-zero integer or dimension parameter (dimensions
/// in sp), beyond the TeX82 ones `Machine` sets (tex.web § 240) and [`limit`]'s starts.
/// Measured with `\showthe` (doc/primitive-facts/*.tsv, `initial_ini`). LuaTeX 1.17
/// reads `\mathdefaultsmode` as 0, where newer engines fix it at 1, so it stays in [`limit`].
pub fn initial(name: &str, engine: Engine) -> Option<i64> {
    const INCH: i64 = 4_736_287;
    Some(match name {
        // LuaTeX 1.22's INITEX (probed): these start at 1.
        "mathdefaultsmode" | "mathscriptboxmode" | "mathscriptcharmode" if engine == Engine::LuaTeX => 1,
        // -1: `\show` and its kin write to the terminal and log.
        "showstream" if engine.has_pdftex_extensions() => -1,
        // pdfTeX's INITEX: PDF 1.4, compressed, and the DVI origin of one
        // inch from the page corner.
        "pdfcompresslevel" if engine.has_pdftex() => 9,
        "pdfdecimaldigits" if engine.has_pdftex() => 3,
        "pdfgamma" if engine.has_pdftex() => 1000,
        "pdfimagegamma" if engine.has_pdftex() => 2200,
        "pdfimagehicolor" if engine.has_pdftex() => 1,
        "pdfimageresolution" if engine.has_pdftex() => 72,
        "pdfmajorversion" if engine.has_pdftex() => 1,
        "pdfminorversion" if engine.has_pdftex() => 4,
        "pdfhorigin" | "pdfvorigin" if engine.has_pdftex() => INCH,
        // 1bp is 65781.76sp: pdfTeX's start is rounded up, LuaTeX's (`\pxdimen`, below) down.
        "pdfpxdimen" if engine.has_pdftex() => 65_782,
        "pdfeachlineheight" | "pdfeachlinedepth" | "pdffirstlineheight" | "pdflastlinedepth" | "pdfignoreddimen"
            if engine.has_pdftex() =>
        {
            IGNORE_DEPTH
        }
        "XeTeXhyphenatablelength" if engine.has_xetex() => 63,
        "pagetopoffset" | "pagebottomoffset" | "pageleftoffset" | "pagerightoffset" if engine.has_luatex() => INCH,
        "pxdimen" if engine.has_luatex() => 65_781,
        "compoundhyphenmode" | "mathflattenmode" if engine.has_luatex() => 1,
        "textbaselineshiftfactor" => 1000,
        "scriptbaselineshiftfactor" => 700,
        "scriptscriptbaselineshiftfactor" => 500,
        "exhyphenchar" if engine.has_luatex() => i64::from(b'-'),
        "matheqnogapstep" if engine.has_luatex() => 1000,
        "predisplaygapfactor" if engine.has_luatex() => 2000,
        "prebinoppenalty" | "prerelpenalty" if engine.has_luatex() => 10_000,
        "variablefam" if engine.has_luatex() => -1,
        _ => return None,
    })
}

/// tex.web § 212 (`ignore_depth`): what `\prevdepth` is on a vertical list
/// that has nothing on it yet, which is below any real depth, so the first
/// box takes no interline glue.
pub const IGNORE_DEPTH: i64 = -1000 * crate::engine::value::UNIT;

/// A quantity kept outside the parameter table: the current list's, or the page
/// builder's. Reading or writing one without its owner is an error, so no assigned value answers.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Owned {
    /// The current list's, usable only in one of `modes` (tex.web §§ 418, 1243). Elsewhere
    /// a read gives zero ("Improper") and a write is `report_illegal_case`, scanning nothing
    /// so `=⟨value⟩` stays in the input. A list starts at `fresh` (tex.web § 1083).
    List { modes: crate::engine::mode::Modes, fresh: i64 },
    /// The page builder's (tex.web §§ 982, 986). A write is an ordinary assignment, but
    /// while the page is empty the read gives this instead.
    PageSoFar { empty: i64 },
}

/// The quantities [`Owned`] covers.  Every engine has all of them: they are
/// TeX82's (tex.web §§ 982, 1243).
pub fn owned(name: &str) -> Option<Owned> {
    use crate::engine::mode::Modes;
    Some(match name {
        // tex.web § 418: `\spacefactor` is the horizontal list's and
        // `\prevdepth` the vertical list's.
        "spacefactor" => Owned::List { modes: Modes::ANY_HORIZONTAL, fresh: 1000 },
        "prevdepth" => Owned::List { modes: Modes::ANY_VERTICAL, fresh: IGNORE_DEPTH },
        // tex.web § 986 (`set_page_dimen`): while the page is empty
        // `\pagegoal` reads `\maxdimen` and the other seven read zero.
        "pagegoal" => Owned::PageSoFar { empty: crate::engine::value::MAX_DIMEN },
        _ if PAGE_SO_FAR.contains(&name) => Owned::PageSoFar { empty: 0 },
        _ => return None,
    })
}

/// tex.web §§ 1242-1246 (`alter_aux`, `alter_prev_graf`, `alter_page_so_far`,
/// `alter_integer`) and etex.ch's `\interactionmode`: quantities kept outside
/// the table of equivalents, so every assignment to them is global. A list's
/// own ([`Owned::List`]) leaves with its list instead, so the box group keeps it.
pub fn always_global(name: &str) -> bool {
    matches!(owned(name), Some(Owned::PageSoFar { .. }))
        || matches!(name, "prevgraf" | "deadcycles" | "insertpenalties" | "interactionmode")
}

/// tex.web § 982: the page builder's `page_so_far` array.
pub const PAGE_SO_FAR: [&str; 8] = [
    "pagegoal",
    "pagetotal",
    "pagestretch",
    "pagefilstretch",
    "pagefillstretch",
    "pagefilllstretch",
    "pageshrink",
    "pagedepth",
];

/// A name of the expl3 programming layer: a function (`\tl_set:Nn`) or one
/// of the quarks and scan marks (`\q_nil`, `\s__tl_stop`) that
/// `expl3-code.tex` defines.
pub fn is_expl3_name(name: &str) -> bool {
    name.contains(':') || name.starts_with("q_") || name.starts_with("s__")
}

/// Second spellings of a primitive, as (alias, primitive). `\meaning` shows the
/// primitive's own name, as for a `\let` copy ([`crate::engine::env::Env::aliases`]).
/// E.g. XeTeX's `\XeTeXmathcode` is `\Umathcode` (doc/primitive-facts.md).
pub fn primitive_aliases(engine: Engine) -> &'static [(&'static str, &'static str)] {
    const XETEX: &[(&str, &str)] = &[
        ("XeTeXmathcode", "Umathcode"),
        ("XeTeXmathcodenum", "Umathcodenum"),
        ("XeTeXdelcode", "Udelcode"),
        ("XeTeXdelcodenum", "Udelcodenum"),
        ("XeTeXmathchardef", "Umathchardef"),
        ("XeTeXmathcharnumdef", "Umathcharnumdef"),
        ("XeTeXmathchar", "Umathchar"),
        ("XeTeXmathcharnum", "Umathcharnum"),
        ("XeTeXdelimiter", "Udelimiter"),
        ("XeTeXradical", "Uradical"),
        ("XeTeXmathaccent", "Umathaccent"),
    ];
    match engine {
        Engine::XeTeX => XETEX,
        Engine::PdfTeX => &[("pdfoptionpdfminorversion", "pdfminorversion")],
        _ => &[],
    }
}

pub fn kernel_meanings(it: &mut Interner, engine: Engine) -> HashMap<Sym, Meaning> {
    let mut table = initial_meanings(it, engine);
    // The expl3 layer comes from `expl3-code.tex` itself.
    table.retain(|sym, _| !is_expl3_name(it.name(*sym)));
    table
}

/// Primitives whose current arm is a known bug, not a sound verdict: the
/// control sequence name and where the bug is. `doc/wiki/primitive-coverage.md`
/// flags these instead of counting them as modeled. Empty once fixed.
pub fn known_bugs() -> &'static [(&'static str, &'static str)] {
    &[]
}

/// How faithfully satex models a primitive (generates `doc/wiki/primitive-coverage.md`).
/// A primitive that drops its operands' effect silently is a bug, not a verdict: [`verdict`] never returns one.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Verdict {
    /// satex reproduces the engine's own behavior.
    Exact,
    /// A sound over-approximation. The detail says how.
    Approximated,
    /// Not modeled, but every effect it could have is widened and the run
    /// says so (a diagnostic, e.g. `unmodeled-primitive`, `unknown-catcode`).
    Unsupported,
}

/// Where a verdict is decided: the source file and the line of the arm
/// that returns it. Filled by the `at!` macro, so a link cannot drift.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Site {
    /// Path from the crate root, as `file!()` gives it.
    pub file: &'static str,
    /// Line of the arm.
    pub line: u32,
}

/// A verdict, why, and the arm that decided it.
pub type Judgment = (Verdict, &'static str, Site);

/// Tags a verdict with the [`Site`] of the arm it is written on.
macro_rules! at {
    ($verdict:expr, $detail:expr $(,)?) => {
        ($verdict, $detail, Site { file: file!(), line: line!() })
    };
}

/// tex.web § 1046: `Some(true)` for a primitive only
/// math takes (`non_math`), `Some(false)` for one math refuses, by the engine's name.
pub fn math_material(name: &str) -> Option<bool> {
    match name.strip_prefix("cramped").unwrap_or(name) {
        "mathchar" | "delimiter" | "radical" | "mathaccent" | "mathord" | "mathop" | "mathbin" | "mathrel"
        | "mathopen" | "mathclose" | "mathpunct" | "mathinner" | "underline" | "overline" | "over" | "atop"
        | "above" | "overwithdelims" | "atopwithdelims" | "abovewithdelims" | "displaystyle" | "textstyle"
        | "scriptstyle" | "scriptscriptstyle" | "mathchoice" | "vcenter" | "nonscript" | "mkern" | "mskip"
        | "limits" | "nolimits" | "displaylimits" | "left" | "right" | "middle" | "Umathchar" | "Umathcharnum"
        | "Udelimiter" | "Uradical" | "Umathaccent" | "Uroot" | "Uoverdelimiter" | "Uunderdelimiter"
        | "Udelimiterover" | "Udelimiterunder" | "Uhextensible" | "Uvextensible" | "Ustack" | "Uskewed"
        | "Uskewedwithdelims" | "Uleft" | "Umiddle" | "Uright" | "Usuperscript" | "Usubscript" | "Unosuperscript"
        | "Unosubscript" => Some(true),
        "par" | "end" | "dump" | "vskip" | "vfil" | "vfill" | "vss" | "vfilneg" | "unvbox" | "unvcopy"
        | "pagediscards" | "splitdiscards" | "valign" | "beginL" | "endL" | "beginR" | "endR" | "hrule" | "nohrule" => {
            Some(false)
        }
        _ => None,
    }
}

/// tex.web § 1048: the modes that take `p`, where `report_illegal_case` drops it in the others. `None`: every mode
/// takes it, or puts a token in front of it.
pub fn legal_modes(p: Primitive) -> Option<Modes> {
    use Primitive as P;
    Some(match p {
        // § 1048 `any_mode(last_item)`: internal quantities are only read; e-TeX's expressions are such.
        P::LastItem(_) | P::Expr(_) => Modes::NONE,
        // §§ 1073, 1097, 1112
        P::Mode(ModeCmd::Shift { vertical: false }) => Modes::ANY_VERTICAL,
        P::Mode(ModeCmd::Shift { .. } | ModeCmd::Insert { vadjust: true }) | P::Command(Syntax::ItalicCorrection) => {
            Modes::ANY_HORIZONTAL.union(Modes::ANY_MATH)
        }
        // §§ 1130, 1140 `privileged`
        P::Mode(ModeCmd::Vertical(Material::Align)) => {
            Modes::ANY_VERTICAL.union(Modes::ANY_HORIZONTAL).union(Modes::DISPLAY_MATH)
        }
        P::Mode(ModeCmd::EqNo) => Modes::DISPLAY_MATH,
        // § 1377
        P::Command(Syntax::SetLanguage) => Modes::ANY_HORIZONTAL,
        _ => return None,
    })
}

/// Whether some primitive of `p`'s kind has [`math_material`]. If none does, the main loop asks no name for it.
pub fn math_kind(p: Primitive) -> bool {
    static KINDS: std::sync::OnceLock<Vec<std::mem::Discriminant<Primitive>>> = std::sync::OnceLock::new();
    let kinds = KINDS.get_or_init(|| {
        let mut it = Interner::from_names(Vec::<String>::new());
        let engines = [Engine::Tex, Engine::PdfTeX, Engine::LuaTeX, Engine::XeTeX, Engine::EUpTeX];
        let all = engines.into_iter().flat_map(|e| catalog(&mut it, e)).collect::<Vec<_>>();
        let of = all.iter().filter(|(s, _)| math_material(it.name(*s)).is_some());
        let mut kinds = Vec::new();
        for kind in of.filter_map(|(_, m)| m.prim()).map(|p| std::mem::discriminant(&p)) {
            if !kinds.contains(&kind) {
                kinds.push(kind);
            }
        }
        kinds
    });
    kinds.contains(&std::mem::discriminant(&p))
}

pub fn verdict(p: Primitive) -> Judgment {
    use Primitive as P;
    use Verdict as V;
    match p {
        P::Text(t) => text_verdict(t),
        P::If(c) => cond_verdict(c),
        P::LastItem(item) => last_item_verdict(item),
        P::Special(s) => special_verdict(s),
        P::Command(syntax) => syntax_verdict(syntax),
        P::Convert(c) => convert_verdict(c),
        P::Mode(m) => mode_verdict(m),
        P::Typeset(t) => typeset_verdict(t),
        P::Lua(op) => lua_verdict(op),

        // Definitions, grouping and expansion: tex.web parts 24-27 and the
        // eTeX manual §§ 3.1-3.4, matched by `src/exec.rs`.
        P::Def { .. } => {
            at!(V::Exact, "tex.web § 476. An unterminated definition is diagnosed, not read past the file's end")
        }
        P::Let { .. } => at!(V::Exact, "tex.web § 1221, including the two-token `\\futurelet` lookahead"),
        P::Prefix(_) => at!(V::Exact, "tex.web § 1211"),
        P::ExpandAfter => at!(V::Exact, "tex.web § 367"),
        P::NoExpand | P::DontExpand => at!(V::Exact, "tex.web §§ 367, 358"),
        P::SkipCrossing { .. } => {
            at!(V::Exact, "satex's own marker for a conditional a file boundary interrupted, not an engine primitive")
        }
        P::Csname => at!(
            V::Approximated,
            "exact once the name is resolved. A bounded join of candidate meanings when it is built from unknown digits (`one_of_names`)",
        ),
        P::BeginCsname | P::LastNamedCs | P::Endcsname => at!(V::Exact, "LuaTeX manual, \"Macros\""),
        P::Reinject => at!(V::Exact, "eTeX manual § 3.4"),
        P::ScanTokens { .. } => {
            at!(V::Exact, "eTeX manual § 3.9. A capacity overflow (`max_in_open`) is diagnosed, not assumed away")
        }
        P::Use(_) | P::Expanded => at!(V::Exact, "interface3, \"Selecting tokens\", and pdfTeX manual, \"\\expanded\""),
        P::Else | P::Or | P::Fi => {
            at!(V::Exact, "tex.web § 510, including `insert_relax` for an else or fi met mid-test")
        }
        P::Unless => at!(
            V::Approximated,
            "etex.ch. Exact before a conditional. Before a name of unknown meaning the conditional it may open is left undecided",
        ),
        P::BeginGroup | P::EndGroup | P::Defer(_) => {
            at!(V::Exact, "tex.web §§ 1211, 1 (semi-simple groups, `\\aftergroup`/`\\afterassignment`)")
        }

        // Registers, arithmetic and per-character tables: tex.web part 25.
        P::Allocate(_) => at!(V::Exact, "hands out a fresh register, tracked exactly"),
        P::Register(_) | P::RegisterDef(_) => at!(
            V::Approximated,
            "exact for a known register index. An unknown index joins the value into every register it could name (`weaken_registers`)",
        ),
        P::FontDef => at!(V::Exact, "tex.web § 1257 (`\\font`)"),
        P::OpenIn | P::CloseIn | P::Read => at!(
            V::Approximated,
            "tex.web § 1351. Exact for a known stream number. One satex cannot pin down leaves every stream's state unknown",
        ),
        P::Arith(_) => at!(
            V::Approximated,
            "exact for known operands. Interval arithmetic and tex.web § 222's zero default otherwise",
        ),
        P::IntegerParameter | P::DimenParameter | P::GlueParameter { .. } => {
            at!(V::Exact, "the stored parameter table")
        }
        P::TokensParameter => at!(
            V::Approximated,
            "the stored parameter table, but setting any `\\every…` list widens the dimensions of boxes that were already packed before it was read",
        ),
        P::CatcodeAssign => at!(
            V::Approximated,
            "exact for one known character and category. Through an unknown character or value (`unknown-catcode`) each character it may name keeps its category or takes one it may be given, structural ones included. The reader splits the path on such a character",
        ),
        P::CharCode(_) => at!(
            V::Approximated,
            "exact for one known character and code. Through an unknown character or value (`unknown-char-code`) each entry it may name holds its old code or the new, read back as that set",
        ),
        P::CaseShift(_) => at!(V::Exact, "tex.web § 1288. Widens a code an unknown token was assigned"),
        P::FontParam(_) => at!(
            V::Approximated,
            "reads the stored font table. A read past the last-loaded font's dimensions is discarded, matching tex.web § 580's own recovery. An entry satex cannot pin down widens every one it may name",
        ),
        P::FontIdent(_) => at!(V::Exact, "tex.web § 1217: selecting a font is a local assignment"),

        // File and job control.
        P::Load(_) => at!(V::Exact, "tex.web § 537 (`\\input`)"),
        P::Endinput => at!(V::Exact, "tex.web § 362: under an undecided conditional each path ends its own file"),
        P::End => at!(V::Exact, "tex.web § 1054 (`its_all_over`)"),
        P::Message { .. } => at!(V::Exact, "tex.web § 1279"),
        P::Write => at!(
            V::Approximated,
            "`\\immediate\\write` is exact. A deferred `\\write`'s text is recorded unexpanded, since satex never reaches shipout to expand it",
        ),
        P::Expr(_) => at!(V::Exact, "eTeX manual § 3.5"),
        P::Relax => at!(V::Exact, "tex.web § 1211"),
        P::IgnoreSpaces => at!(V::Exact, "tex.web § 1045"),

        // Output, PDF and Lua, and the primitives satex leaves
        // alone on purpose.
        P::Accent => at!(
            V::Exact,
            "tex.web §§ 1123-1125 for TFM fonts: the accent box, its shift by the x-height, the kerns and the character after the assignments. Widens where the font, either character or what follows is not known",
        ),
        P::Pdf(PdfOp::Variable) => at!(
            V::Approximated,
            "expands to a token of its own that is the parameter the manual names, set, read and undone as one. No PDF is built, so no setting shows"
        ),
        P::Pdf(_) => at!(
            V::Approximated,
            "the manual's keywords are scanned exactly. No PDF is built, so the payload is recorded as an occurrence, not replayed",
        ),
        P::LuaCall { .. } => {
            at!(V::Approximated, "runs the named Lua function where a host is available. Widens where it is not")
        }
        P::AlignTab => at!(V::Exact, "an `&`: ends the cell, or begins one between rows (tex.web § 785)"),
        P::AlignMark => at!(V::Exact, "a `#`: in a template or a definition the parameter, elsewhere dropped"),
    }
}

fn text_verdict(t: TextOf) -> Judgment {
    use Verdict as V;
    match t {
        TextOf::JobName => at!(V::Exact, "the run's real main file name"),
        _ => at!(
            V::Approximated,
            "exact for a known operand. Widens when the token's meaning or a register's digits are unresolved",
        ),
    }
}

fn cond_verdict(c: Cond) -> Judgment {
    use Cond as C;
    use Verdict as V;
    match c {
        Cond::Direction(_) => at!(V::Exact, "the direction the list was given"),
        Cond::BoxDirection(_) => at!(V::Approximated, "every box is yoko until a direction is set, then either answer"),
        Cond::JapaneseFont { .. } => at!(V::Exact, "the font's JFM file says"),
        C::True | C::False => at!(V::Exact, "a constant"),
        C::IfX => at!(
            V::Approximated,
            "exact for known meanings (tex.web § 507's `original` handles a redefined primitive). Member-by-member across a set of possible meanings otherwise, decided only when they agree",
        ),
        C::Defined => {
            at!(V::Approximated, "exact for a known name. Narrowed by which names could still be undefined otherwise")
        }
        C::Csname => at!(V::Exact, "builds the name and looks it up"),
        C::Num | C::Dim | C::Odd => {
            at!(V::Approximated, "exact for known operands. Narrows the interval on each branch otherwise")
        }
        C::Chars | C::Catcodes => {
            at!(V::Approximated, "exact for known characters. Undecided when either operand is an unresolved character")
        }
        C::Case => {
            at!(V::Approximated, "tex.web § 509. Every arm is analyzed as its own path when the selector is unknown")
        }
        C::Eof => at!(
            V::Approximated,
            "satex resolves the real file, so end-of-file is known for a known stream number. One it cannot pin down leaves the test undecided",
        ),
        C::Opaque => at!(V::Approximated, "both branches are analyzed and their state joined, by configuration"),
        C::VMode | C::HMode | C::InnerMode | C::MathMode => at!(
            V::Approximated,
            "decided from the mode satex tracks through the run. Open groups the run couldn't follow leave it undecided",
        ),
        C::Box => at!(
            V::Approximated,
            "exact for a known box state (void, `\\hbox`, `\\vbox`). Undecided once the register is Unknown",
        ),
        C::AbsNum | C::AbsDim | C::InCsname | C::Primitive => {
            at!(V::Exact, "computed from state satex already tracks (`eval_extra_condition`)")
        }
        C::Condition => at!(V::Exact, "nothing where it is read, a conditional where one is skipped (conditional.c)"),
        C::FontChar => at!(V::Exact, "eTeX manual § 3.10: read from the font's real character table"),
    }
}

fn last_item_verdict(item: LastItem) -> Judgment {
    use LastItem as L;
    use Verdict as V;
    match item {
        LastItem::Ptex(PtexNumber::Untracked | PtexNumber::PageStretch) => {
            at!(V::Approximated, "any value: the typesetter's")
        }
        LastItem::Ptex(_) => at!(V::Exact, "as the installed engine answers"),
        L::Penalty | L::Kern | L::Skip => {
            at!(V::Approximated, "reads the tail of the list satex tracks. Unknown once the tail itself is")
        }
        L::NodeType => at!(
            V::Approximated,
            "reads the tail of the list: a character, a ligature, glue, a kern or a penalty, and -1 for the empty main list (etex.ch). Unknown otherwise"
        ),
        L::Badness => at!(
            V::Approximated,
            "tex.web § 646 `last_badness` of the last box packed to a size. Unknown where its list's glue is not known",
        ),
        L::InputLineNo | L::EtexVersion | L::PdftexVersion | L::GroupLevel | L::GroupType => {
            at!(V::Exact, "read from state satex already tracks")
        }
        L::IfLevel | L::IfType | L::IfBranch => {
            at!(V::Approximated, "exact once the conditional stack has settled. Unknown while a branch is undecided")
        }
        L::GlueStretch
        | L::GlueShrink
        | L::GlueStretchOrder
        | L::GlueShrinkOrder
        | L::EtexGlueOrder { .. }
        | L::GlueToMu
        | L::MuToGlue => {
            at!(V::Exact, "computed from a known glue spec")
        }
        L::FontCharWd => at!(V::Exact, "a TFM's or a native font's real glyph advance"),
        L::FontCharHt | L::FontCharDp | L::FontCharIc => at!(
            V::Approximated,
            "exact for a TFM font (etex_man § 3.10). A native font's height, depth and italic correction are not read, so it widens to Unknown",
        ),
        L::ParShapeLength | L::ParShapeIndent | L::ParShapeDimen => at!(V::Exact, "read from the stored `\\parshape`"),
        L::ShellEscape => at!(V::Exact, "the configuration's own setting"),
        L::ElapsedTime | L::RandomSeed => {
            at!(V::Approximated, "genuinely unknowable without the real engine's clock or RNG. Widens to Unknown",)
        }
        L::LastXPos | L::LastYPos => at!(
            V::Approximated,
            "assumed 0 (`analysis.assume_positions`, `position-assumed`), else Unknown: the page builder places marks",
        ),
        L::XetexVersion => at!(V::Exact, "a constant"),
        L::LuatexVersion => at!(V::Exact, "probed from the real `luatex --version` for this run, 124 without one"),
        L::Resource => {
            at!(V::Exact, "images and boxes saved in this run, counted together. The pages of a PDF are not")
        }
        L::PdfPageCount => {
            at!(V::Approximated, "widens to Unknown. The file's page count needs parsing a PDF satex does not read")
        }
        L::Xetex(_) => at!(V::Approximated, "the font's real tables"),
    }
}

fn special_verdict(s: Special) -> Judgment {
    use Special as S;
    use Verdict as V;
    match s {
        Special::KcatCode => at!(V::Exact, "by Unicode block or row of JIS X 0208"),
        Special::OmegaCode => at!(V::Approximated, "the code is read, any code answers"),
        S::BoxDimen => {
            at!(V::Approximated, "round-trips through the register consistently. The box behind it is never built")
        }
        S::MathParam(_) => at!(
            V::Approximated,
            "mlist.c `fixup_math_parameters`: each style's value, taken from the math fonts as a family gets them. An unknown style or font leaves every parameter unknown",
        ),
        S::Direction { .. } => at!(
            V::Approximated,
            "directions.c `scan_direction`: stored and read back exactly. A vertical direction turns boxes, whose sizes are unknown from there on",
        ),
        S::HjCode | S::LanguageNumber(_) => {
            at!(V::Approximated, "stored by language and read back exactly. Where words then break is unknown",)
        }
        S::BoxDirection { .. } => at!(
            V::Approximated,
            "exact for a void box, one given its direction in the register, and while only `TLT` was used. Unknown otherwise",
        ),
        S::ParShape | S::Penalties | S::CharClass | S::InterCharToks | S::UCode { .. } => at!(
            V::Approximated,
            "a table satex stores and reads back exactly for a known entry. One it cannot pin down widens every entry the write may have reached",
        ),
    }
}

fn syntax_verdict(s: Syntax) -> Judgment {
    use Syntax as S;
    use Verdict as V;
    match s {
        Syntax::Direction(_) => at!(V::Approximated, "the direction is kept, sizes of what it holds are unknown"),
        Syntax::CjkToken(_) => at!(V::Exact, "what a character past ASCII is read as"),
        S::NoEffect => at!(V::Exact, "no operand, no effect"),
        S::Nothing => at!(
            V::Approximated,
            "no operand. The size of what `\\span` or `\\overline`/`\\underline` builds is widened, not computed",
        ),
        S::MathComp(_) => at!(
            V::Approximated,
            "sets the class of the next atom, whose size and spacing are followed. An operator whose nucleus is a list widens (tex.web § 749 centres a one-character list)",
        ),
        S::Limits => {
            at!(V::Approximated, "no operand. Where the scripts go is not followed, so the formula's size widens")
        }
        S::UMath(UMath::Script { .. }) => at!(V::Exact, "read as `^` or `_`"),
        S::UMath(UMath::Shift { display: true, .. }) => {
            at!(V::Approximated, "opens and closes a formula as `$$` does. The line's width is known up to `\\hsize`")
        }
        S::UMath(UMath::Shift { .. }) => at!(V::Exact, "opens and closes a formula as `$` and `$$` do"),
        S::UMath(UMath::Radical { root: false }) => {
            at!(V::Approximated, "`\\radical` with no large variant. A slot no TFM font has widens the size")
        }
        S::UMath(_) => at!(V::Approximated, "scanned as texmath.c does. The size of what it builds widens"),
        S::LetCharCode => at!(V::Approximated, "`\\let` of the active character. An unknown number is a gap"),
        S::ClearMarks => at!(V::Approximated, "every class loses its order, and may be empty or hold an earlier text"),
        S::Hyphenation { .. } => at!(V::Exact, "stored for `\\language`"),
        S::Font { .. } => at!(
            V::Approximated,
            "the font is read. Without its ligatures (`\\ignoreligaturesinfont`, `\\pdfnoligatures`) its text has no known size",
        ),
        S::FontExpand => at!(V::Approximated, "its limits are read. Stretching glyphs on a line is not followed"),
        S::Deferred => at!(V::Exact, "undoes `\\immediate`. Without it extensions wait for `\\shipout` too"),
        S::UseResource => at!(
            V::Approximated,
            "a rule of the saved box's or image's size, scaled to the lengths given within a scaled point",
        ),
        S::MathOption => at!(V::Exact, "up to 1.22 reads `old⟨number⟩`, since 1.24 ends the run, as LuaTeX does"),
        S::PdfXForm => at!(V::Approximated, "takes the box. Its size is kept in LuaTeX, its object number is unknown"),
        S::CombineToks(_) => at!(
            V::Approximated,
            "ltx `combine_the_toks`: exact for a known register and text. An unpinned register number weakens every one it may name",
        ),
        S::Whatsit => at!(V::Exact, "no operand, a whatsit on the current list"),
        S::NonScript => at!(
            V::Approximated,
            "glue of no size in math (tex.web § 1171). Script styles, which cancel the next glue, widen"
        ),
        S::SetLanguage => at!(V::Exact, "a whatsit in horizontal mode, an illegal case elsewhere (tex.web § 1377)"),
        S::Fraction { .. } => at!(
            V::Approximated,
            "the list so far becomes the numerator and the list starts afresh (tex.web § 1181). The fraction's size widens",
        ),
        S::Interaction(_) => at!(V::Exact, "sets `\\interactionmode`"),
        S::Token => at!(V::Exact, "`\\show`"),
        S::Show => at!(V::Exact, "no operand. What it shows goes to the log alone (tex.web § 1293)"),
        S::ItalicCorrection => at!(
            V::Exact,
            "tex.web § 1113: a kern of the last character's italic correction, from the font's real tables",
        ),
        S::Internal => at!(V::Exact, "`\\showthe`"),
        S::BoxSpec | S::RuleSpec | S::SetBox => at!(V::Exact, "forwarded to the real box-scanning path"),
        S::OpenOut | S::CloseOut => at!(
            V::Approximated,
            "tracks the stream state a later `\\input` of the written file reads back. A stream number satex cannot pin down widens every stream",
        ),
        S::FamilyFont | S::CopyFont { .. } | S::UMathCharDef { .. } | S::SetFontId => at!(
            V::Approximated,
            "stored and consumed by satex's own font and math-code tables. An operand satex cannot pin down leaves the entry, or the font the name means, unknown",
        ),
        S::ReadLine => at!(
            V::Approximated,
            "eTeX manual § 3.2, including the terminal-fatal case. A stream number satex cannot pin down gives an unknown line and does not end the job",
        ),
        S::PdfXImage => at!(V::Exact, "the file name reaches `observe::image`"),
        S::PdfColorStack => at!(
            V::Approximated,
            "the operation and stack id are tracked. The color text itself is a recorded occurrence, not replayed",
        ),
        S::VSplit => {
            at!(V::Exact, "unreachable in practice. `\\vsplit` is `ModeCmd::Box(BoxCmd::VSplit)`, not this arm")
        }
        _ => at!(V::Approximated, "scanned, not built"),
    }
}

fn convert_verdict(c: Convert) -> Judgment {
    use Convert as C;
    use Verdict as V;
    match c {
        Convert::Ptex(_) => at!(V::Exact, "as the installed engine answers"),
        C::EtexRevision
        | C::EtexFullVersion
        | C::PdftexRevision
        | C::XetexRevision
        | C::LuatexRevision
        | C::LuatexBanner
        | C::FontId
        | C::FontName => {
            at!(V::Exact, "a real constant or stored name")
        }
        C::StrCmp | C::EscapeHex | C::UnescapeHex | C::EscapeString | C::EscapeName => {
            at!(V::Exact, "the manual's own algorithm, run for real")
        }
        C::FileDump | C::MdFiveSum => at!(V::Exact, "reads the real file"),
        C::FileSize => at!(
            V::Approximated,
            "a project file's size: only whether it is empty, so an edit leaves what was read before standing"
        ),
        C::FileModDate => {
            at!(V::Approximated, "the form of a date, its digits unknown: satex does not read file modification times")
        }
        C::Uchar { .. } => at!(V::Exact, "tex.web, eTeX and XeTeX's character and category-code construction rules"),
        C::PdfFontSize => at!(V::Exact, "the font's real design size"),
        C::NoBackend => at!(V::Exact, "an error that expands to nothing, as in a PDF run"),
        C::Assign { .. } => at!(
            V::Approximated,
            "the assignments run where they expand (textoken.c). A `\\setbox` runs too, where LuaTeX refuses it",
        ),
        C::Feedback => at!(V::Approximated, "pdfTeX's query of that name, or a number in the object table"),
        C::FormatName => at!(V::Approximated, "the name TeX Live gives the format of the kernel the run starts from"),
        C::MathStyle => at!(
            V::Approximated,
            "the style of the formula satex follows. Digits of unknown value where it is not followed"
        ),
        C::MathCodePart(_) => at!(V::Exact, "read from the character's math code"),
        C::PdfFontName | C::PdfFontObjNum => at!(V::Approximated, "widens to Unknown. No PDF font object is built"),
        C::ColorStackInit => at!(
            V::Approximated,
            "`\\pdfcolorstackinit` hands out the next color stack number, widened rather than counted exactly. The color text is a recorded occurrence, not replayed",
        ),
        C::Primitive => {
            at!(V::Exact, "re-injects the frozen meaning for normal expansion to re-process, as `\\pdfprimitive` does")
        }
        C::Xetex(_) => {
            at!(V::Approximated, "exact from a loaded font's real tables. Unknown once they aren't resolved")
        }
        _ => at!(V::Approximated, "scanned, answer unknown"),
    }
}

fn mode_verdict(m: ModeCmd) -> Judgment {
    use ModeCmd as M;
    use Verdict as V;
    match m {
        M::EqNo => {
            at!(V::Approximated, "opens the equation number. The display's placement (tex.web § 1199) is widened")
        }
        M::Par | M::StartPar { .. } | M::QuitVMode | M::Shift { .. } => {
            at!(V::Exact, "tex.web's own mode-transition rules")
        }
        M::Horizontal(Material::Rule { .. }) => at!(
            V::Approximated,
            "a real rule item in a horizontal list, but a `\\vrule` met in a vertical list starts a paragraph and widens the enclosing box's dimensions rather than answering them exactly",
        ),
        M::Horizontal(mat) | M::Vertical(mat) => material_verdict(mat),
        M::Box(b) => box_verdict(b),
        M::Leaders => at!(
            V::Approximated,
            "the box or rule is scanned exactly. tex.web § 1078's repeated copies are not laid out, since satex tracks natural size, not a page",
        ),
        M::ShipOut => at!(V::Exact, "removes the box from the list, tex.web § 1073's own effect on it"),
        M::Insert { .. } => {
            at!(V::Approximated, "opens the insert's own list. Not told apart from the vertical list around it")
        }
        M::NoAlign => {
            at!(V::Approximated, "cells set by their templates (tex.web §§ 777-791), `\\valign` size unknown")
        }
        M::LocalBox => at!(V::Approximated, "the box is run. The paragraphs whose lines get it have no known height"),
        M::MathChoice => at!(V::Exact, "tex.web § 1172: opens all four styles in sequence"),
        M::MathStyle(_) => at!(
            V::Approximated,
            "tex.web § 1171: the style of the atoms after it in inline math. Scripts in display style widen",
        ),
        M::LeftRight { .. } => at!(
            V::Approximated,
            "the math left group is kept (tex.web § 1191). The size of the list it delimits widens",
        ),
    }
}

fn material_verdict(m: Material) -> Judgment {
    use Material as M;
    use Verdict as V;
    match m {
        M::Char | M::Rule { .. } | M::Glue | M::Fil(_) | M::Discretionary | M::Space | M::NoBoundary | M::LR => {
            at!(V::Exact, "a real item, appended to the list satex tracks")
        }
        M::Unpackage { .. } => at!(
            V::Approximated,
            "a void register adds nothing. A real one becomes Unknown, since its content is not tracked once boxed",
        ),
        M::Boundary { .. } => {
            at!(V::Exact, "no ligature across it. In math it is nothing and its number is read on (maincontrol.c)")
        }
        M::ExHyphen => at!(V::Approximated, "`\\exhyphenchar`, then as `\\-`"),
        M::Ghost => at!(V::Approximated, "its token is read. What it kerns with widens"),
        M::Break => at!(V::Approximated, "satex's own: a forced break of unknown penalty"),
        M::Waiting => at!(V::Exact, "tex.web § 889: satex's own, the lines and adjusts behind a forced break"),
        M::Rows { .. } => at!(V::Approximated, "satex's own: rows of unknown size"),
        M::Hyphen => at!(V::Exact, "tex.web § 1117: a discretionary that breaks before the font's `\\hyphenchar`"),
        M::Discards(_) => at!(
            V::Approximated,
            "etex.ch: the items the page builder or `\\vsplit` discarded while `\\savingvdiscards` was positive. Unknown where those are not known",
        ),
        M::Glyph => at!(V::Approximated, "a glyph of unknown size. An error in a TFM font"),
        M::Align => at!(V::Approximated, "cells set by their templates (tex.web §§ 777-791), `\\valign` size unknown"),
    }
}

fn box_verdict(b: BoxCmd) -> Judgment {
    use BoxCmd as B;
    use Verdict as V;
    match b {
        B::HBox | B::VBox | B::VTop | B::VCenter | B::Copy => at!(V::Exact, "the real box machinery"),
        B::LastBox => at!(
            V::Approximated,
            "the real box machinery for the one box of a vertical list. A box taken from a horizontal list widens",
        ),
        B::VSplit => at!(
            V::Approximated,
            "tex.web §§ 970-979 on a recorded list, and a void register stays void. A list not recorded splits into parts of unknown size",
        ),
    }
}

fn typeset_verdict(t: Typeset) -> Judgment {
    use Typeset as T;
    use Verdict as V;
    match t {
        T::Plain => at!(V::Exact, "`\\unskip`, `\\unkern` and `\\unpenalty` remove the real tail item"),
        T::Number => at!(V::Exact, "the penalty is appended as scanned"),
        T::Dimen => at!(
            V::Approximated,
            "`\\kern` is exact. `\\mkern` in math units of the formula's style (tex.web § 717). Unknown where the formula is not followed",
        ),
        T::Delimiter => at!(
            V::Approximated,
            "tex.web § 1161: the delimiter is the one token the primitive itself consumes. The size of the delimited formula widens",
        ),
        T::Glue => at!(
            V::Approximated,
            "`\\mskip` in math units of the formula's style (tex.web §§ 716, 732). Unknown where the formula is not followed",
        ),
    }
}

fn lua_verdict(op: LuaOp) -> Judgment {
    use LuaOp as L;
    use Verdict as V;
    match op {
        L::Direct | L::Late => at!(
            V::Approximated,
            "the chunk runs for real where a Lua host is available. A failed or unavailable run is diagnosed and widened",
        ),
        L::Call { .. } => at!(
            V::Approximated,
            "the function runs for real where a Lua host is available. A failed or unavailable run is diagnosed and widened",
        ),
        L::LateCall => at!(V::Exact, "a whatsit. What the function does at shipout reaches no later input"),
        L::Def => at!(V::Exact, "names a Lua function, expandable unless `\\protected`"),
        L::Escape | L::InitCatcodes | L::SaveCatcodes | L::SelectCatcodes => {
            at!(V::Exact, "a real string escape or catcode-table operation")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `ptex -ini` and `eptex -ini` answer alike for the engines with Unicode inside.
    #[test]
    fn the_ptex_family_has_the_measured_primitives() {
        for (engines, facts) in [
            ([Engine::PTeX, Engine::UpTeX], include_str!("../../../../doc/primitive-facts/uptex.txt")),
            ([Engine::EPTeX, Engine::EUpTeX], include_str!("../../../../doc/primitive-facts/euptex.txt")),
        ] {
            for engine in engines {
                let mut it = Interner::from_names(Vec::<String>::new());
                let mut ours: Vec<String> = catalog(&mut it, engine).keys().map(|s| it.name(*s).to_string()).collect();
                // `\relax` was the probe's own mark
                ours.retain(|n| n.chars().all(|c| c.is_ascii_alphabetic()) && n != "relax");
                let theirs: Vec<&str> = facts.lines().collect();
                let missing: Vec<_> = theirs.iter().filter(|n| !ours.iter().any(|o| o == *n)).collect();
                ours.retain(|n| !theirs.contains(&n.as_str()));
                assert!(missing.is_empty() && ours.is_empty(), "{engine:?} lacks {missing:?}, has {ours:?} over");
            }
        }
    }

    #[test]
    fn a_failed_probe_is_no_answer() {
        let mut sets = Vec::new();
        let engine = Engine::PdfTeX;
        let (set, said) = crate::project::config::warned(|| remember_absent(&mut sets, engine, None, || None));
        assert!(set.is_empty() && sets.is_empty());
        assert!(said.iter().any(|w| w.contains("-ini` failed")), "{said:?}");
        let answer = || Some(["partokenname".to_string()].into_iter().collect());
        assert!(remember_absent(&mut sets, engine, None, answer).contains("partokenname"));
    }

    /// Bug: one run that wrote nothing (killed, or its folder removed by a process of the same number) warned the user,
    /// who could do nothing.
    #[test]
    #[cfg(unix)]
    fn an_engine_that_fails_once_is_asked_again() {
        use std::os::unix::fs::PermissionsExt;
        let dir = crate::util::fresh_dir(&std::env::temp_dir().join("satex-flaky-engine")).unwrap();
        let binary = dir.join("engine");
        let once = dir.join("failed");
        let script =
            format!("#!/bin/sh\n[ -e {0} ] || {{ : > {0}; exit 1; }}\necho {PROBED} > probe.out\n", once.display());
        std::fs::write(&binary, script).unwrap();
        std::fs::set_permissions(&binary, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(ask_engine(Engine::PdfTeX, &binary, "\\end"), Some(vec![PROBED.to_string()]));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
