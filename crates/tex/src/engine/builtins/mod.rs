//! What a primitive means to the interpreter (behavior in exec.rs). Which engine has which is in
//! [`crate::engine::engines`].

use crate::fixed::HashMap;

use crate::util::ends::{CLS, STY};
use serde::{Deserialize, Serialize};
use std::sync::Mutex;

mod probe;
mod values;
mod verdict;

pub use probe::*;
pub use values::*;
pub use verdict::*;

use crate::engine::engines::{ETEX, Engine, Manual, MathUse, TEX};
use crate::engine::mode::Modes;
use crate::engine::tex::{Interner, Meaning, RegKind, Sym};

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
    /// The ending the kernel gives a name loaded this way.
    pub fn ending(self) -> Option<&'static str> {
        match self {
            LoadKind::Package | LoadKind::Inherited => Some(STY),
            LoadKind::Class => Some(CLS),
            _ => None,
        }
    }

    /// The file that loading `name` this way reads.
    pub fn file(self, name: &str) -> Option<String> {
        self.ending().map(|ending| format!("{name}.{ending}"))
    }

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

/// [`Material::Fil`] of `\hfi` and `\vfi`, whose order is below `fil`.
pub const FI: u8 = 4;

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

/// Every primitive satex models for `engine`, as the newest engine has it;
/// [`initial_meanings`] drops what the installed binary lacks.
pub fn catalog(it: &mut Interner, engine: Engine) -> HashMap<Sym, Meaning> {
    engine.table().values().map(|r| (it.intern(r.entry.name), Meaning::Primitive(r.entry.means))).collect()
}

/// The primitive `name` stands for: itself, or the one a `\let` copy means. `None` for a command no engine has.
pub fn primitive_of(name: &str, p: Primitive, engine: Engine) -> Option<&'static str> {
    let names = primitive_names(engine);
    match names.get_key_value(name) {
        Some((own, q)) if *q == p => Some(own),
        _ => names.iter().filter(|(_, q)| **q == p).map(|(n, _)| n.as_str()).min(),
    }
}

/// The manual that documents the primitive `name` under `engine`: Knuth's TeX's or ε-TeX's where it is
/// theirs, else the engine's own, which says what it took over from another.
pub fn manual(name: &str, engine: Engine) -> Option<&'static Manual> {
    engine.def().manual_of(engine.table(), name)
}

/// Whether the command `p` named `name` writes into a PDF, so `engine` refuses it while the output is DVI.
pub fn pdf_only(engine: Engine, p: Primitive, name: &str) -> bool {
    engine.entry(name).is_some_and(|entry| entry.pdf && entry.means == p)
}

/// The set LuaTeX's `tex.extraprimitives` has the primitive `name` in, as its binary answers.
pub fn luatex_set(name: &str) -> &'static str {
    let lists = Engine::LuaTeX.props().lua.as_ref().map_or(&[][..], |lua| lua.sets);
    let listed = lists.iter().find(|(_, names)| names.split_whitespace().any(|n| n == name));
    match listed {
        Some((set, _)) => set,
        None if ETEX.primitives.iter().any(|entry| entry.name == name) => "etex",
        None if TEX.primitives.iter().any(|entry| entry.name == name) => "tex",
        None => "luatex",
    }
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

/// tex.web § 1046: `Some(true)` for a primitive only math takes (`non_math`), `Some(false)` for one math
/// refuses, by the engine's name.
pub fn math_material(name: &str) -> Option<bool> {
    crate::engine::engines::entry_of_any(name)?.math.map(|math| math == MathUse::Only)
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
        let all = Engine::ALL.iter().flat_map(|&e| catalog(&mut it, e)).collect::<Vec<_>>();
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

/// Second spellings of a primitive, as (alias, primitive). `\meaning` shows the
/// primitive's own name, as for a `\let` copy ([`crate::engine::env::Env::aliases`]).
pub fn primitive_aliases(engine: Engine) -> Vec<(&'static str, &'static str)> {
    engine.table().values().filter_map(|r| Some((r.entry.name, r.entry.alias?))).collect()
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
