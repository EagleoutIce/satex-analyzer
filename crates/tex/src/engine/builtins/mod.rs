//! //! What each primitive means to the interpreter. exec.rs implements the behavior,
//! [`crate::engine::engines`] says which engine has which.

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
    Eof,
    Opaque,
    VMode,
    HMode,
    InnerMode,
    MathMode,
    Box,
    AbsNum,
    AbsDim,
    FontChar,
    InCsname,
    /// LuaTeX's `\ifcondition`: nothing where it is read, a conditional where one is skipped.
    Condition,
    Primitive,
    Direction(Direction),
    BoxDirection(Direction),
    JapaneseFont {
        tate: bool,
    },
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, Serialize, Deserialize)]
pub enum Direction {
    Yoko,
    Dtou,
    Tate,
    Math,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, Serialize, Deserialize)]
pub enum PtexNumber {
    Version,
    MinorVersion,
    UptexVersion,
    EpVersion,
    CjkToken,
    Untracked,
    PageStretch,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, Serialize, Deserialize)]
pub enum PtexText {
    Revision,
    UptexRevision,
    Kansuji,
    From(crate::engine::kanji::Code),
    To(crate::engine::kanji::Code),
    FontName,
}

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
    EtexGlueOrder { shrink: bool },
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
    LuatexVersion,
    Xetex(XeQuery),
    PdfPageCount,
    Resource,
    Ptex(PtexNumber),
}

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
    CharGlyph,
    GlyphIndex,
    GlyphBounds,
    VariationName,
    FeatureName,
    GlyphName,
    SelectorName,
}

impl XeQuery {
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

    /// Probed against XeTeX 0.999998.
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
    BoxDimen,
    ParShape,
    Penalties,
    CharClass,
    InterCharToks,
    UCode { math: bool, num: bool },
    MathParam(u8),
    Direction { named: bool },
    BoxDirection { named: bool },
    HjCode,
    LanguageNumber(LanguageNumber),
    KcatCode,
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
    pub fn initial(self) -> i64 {
        match self {
            Self::WordMin => -1,
            Self::PreHyphen => i64::from(b'-'),
            Self::PostHyphen | Self::PreExHyphen | Self::PostExHyphen => 0,
        }
    }
}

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

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, Serialize, Deserialize)]
pub enum UMath {
    Script { sup: bool },
    NoScript,
    Radical { root: bool },
    Along { list: bool },
    Stack,
    Extensible,
    Skewed { delims: bool },
    Shift { start: bool, display: bool },
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, Serialize, Deserialize)]
pub struct Combine {
    pub front: bool,
    pub expand: bool,
    pub global: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, Serialize, Deserialize)]
pub enum Syntax {
    Nothing,
    NoEffect,
    UMath(UMath),
    LetCharCode,
    ClearMarks,
    Deferred,
    UseResource,
    /// LuaTeX's `\mathoption`: `old⟨number⟩` or nothing up to 1.22, since 1.24 it ends the run ("obsolete command").
    MathOption,
    CombineToks(Combine),
    MathComp(u8),
    Limits,
    Number,
    Dimen,
    Glue,
    Fraction {
        delims: bool,
        dimen: bool,
    },
    Interaction(u8),
    GeneralText,
    Hyphenation {
        patterns: bool,
    },
    NumberText,
    FontText,
    TwoTexts,
    Font {
        ligatures: bool,
    },
    Token,
    Internal,
    BoxSpec,
    RuleSpec,
    SetBox,
    VSplit,
    OpenOut,
    CloseOut,
    FamilyFont,
    CopyFont {
        amount: bool,
    },
    FontExpand,
    ReadLine,
    PdfAnnot,
    PdfStartLink,
    PdfDest,
    PdfOutline,
    PdfThread,
    PdfXForm,
    PdfXImage,
    PdfColorStack,
    PdfCatalog,
    FileName,
    UMathCharDef {
        num: bool,
    },
    Numbers(u8),
    SetFontId,
    MathAccent,
    InputEncoding {
        default: bool,
    },
    PicFile,
    Whatsit,
    NonScript,
    SetLanguage,
    Show,
    ItalicCorrection,
    Direction(Direction),
    CjkToken(u8),
}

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
    Feedback,
    PageRef,
    XFormName,
    InsertHt,
    MarginKern,
    LeftMarginKern,
    ColorStackInit,
    ImageBBox,
    Mark(u8),
    Marks(u8),
    Primitive,
    XetexRevision,
    FontId,
    EtexFullVersion,
    FormatName,
    LuatexBanner,
    LuatexRevision,
    MathStyle,
    MathCodePart(u8),
    NoBackend,
    /// LuaTeX's `\immediateassignment`, and `\immediateassigned{…}` for `many`: run in expansion.
    Assign {
        many: bool,
    },
    Xetex(XeQuery),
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
        Lua => "lua",
        Font => "font",
    }
}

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

pub fn load_command(cs: &str) -> Option<LoadKind> {
    LOAD_COMMANDS.iter().find(|(name, _)| *name == cs).map(|(_, kind)| *kind)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, Serialize, Deserialize)]
pub enum LuaOp {
    Direct,
    Late,
    Escape,
    InitCatcodes,
    SaveCatcodes,
    SelectCatcodes,
    Call { bytecode: bool, protected: bool },
    LateCall,
    Def,
}

impl LoadKind {
    pub fn ending(self) -> Option<&'static str> {
        match self {
            LoadKind::Package | LoadKind::Inherited => Some(STY),
            LoadKind::Class => Some(CLS),
            _ => None,
        }
    }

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
    Numbered,
    PassedOption,
    Identification,
    Message,
    Catcode,
    Write,
    ShellEscape,
    Lua,
    Generate,
    BibItem,
    Key,
    KeyUse,
    Entry,
    Accent,
    Pdf,
    BibStyle,
    Contents,
}

impl OccKind {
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

    pub fn target(self) -> Option<OccKind> {
        match self {
            OccKind::Ref => Some(OccKind::Label),
            OccKind::Cite => Some(OccKind::BibItem),
            OccKind::KeyUse => Some(OccKind::Key),
            _ => None,
        }
    }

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
    Kernel,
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

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, Serialize, Deserialize)]
pub enum CodeTable {
    Lower,
    Upper,
    Space,
    Math,
    Delimiter,
    PreBreak,
    PostBreak,
    Xsp,
    InhibitXsp,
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
            CodeTable::Xsp if c.is_ascii_alphanumeric() => 3,
            CodeTable::InhibitXsp => 3,
            CodeTable::Kansuji => {
                "〇一二三四五六七八九".chars().nth(c as usize).and_then(crate::engine::kanji::code_of).unwrap_or(0)
            }
            _ => 0,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, Serialize, Deserialize)]
pub enum PdfOp {
    Literal,
    Object,
    Special,
    Extension,
    Variable,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, Serialize, Deserialize)]
pub enum Typeset {
    Plain,
    Number,
    Dimen,
    Glue,
    Delimiter,
}

/// What a token held back waits for. tex.web § 265 makes `\aftergroup` and
/// `\afterassignment` two commands, so a copy such as `\tex_aftergroup:D` carries which one it is.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, Serialize, Deserialize)]
pub enum Deferred {
    Group,
    Assignment,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, Serialize, Deserialize)]
pub enum Primitive {
    Def { global: bool, expand: bool },
    Let { global: bool, future: bool },
    Prefix(Prefix),

    ExpandAfter,
    NoExpand,
    DontExpand,
    SkipCrossing { nested: u8, to_fi: bool },
    Csname,
    BeginCsname,
    LastNamedCs,
    Endcsname,
    Text(TextOf),
    Reinject,
    ScanTokens { text: bool },
    Use(u8),
    Expanded,

    If(Cond),
    Else,
    Or,
    Fi,
    Unless,
    BeginGroup,
    EndGroup,
    Defer(Deferred),

    Allocate(RegKind),
    Register(RegKind),
    RegisterDef(RegKind),
    FontDef,
    OpenIn,
    CloseIn,
    Read,
    Arith(Arith),
    IntegerParameter,
    DimenParameter,
    CatcodeAssign,
    CharCode(CodeTable),
    CaseShift(CodeTable),

    Load(LoadKind),
    Endinput,

    End,

    Message { error: bool },
    Write,
    Expr(RegKind),
    Relax,
    Typeset(Typeset),
    Lua(LuaOp),
    Accent,
    Pdf(PdfOp),
    AlignMark,
    AlignTab,
    GlueParameter { mu: bool },
    TokensParameter,
    LastItem(LastItem),
    Special(Special),
    FontParam(FontParam),
    LuaCall { id: u32, protected: bool },
    FontIdent(u32),
    Command(Syntax),
    Convert(Convert),
    Mode(ModeCmd),
    IgnoreSpaces,
}

impl Primitive {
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

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, Serialize, Deserialize)]
pub enum ModeCmd {
    Par,
    StartPar { indent: bool },
    QuitVMode,
    Horizontal(Material),
    Vertical(Material),
    Box(BoxCmd),
    Shift { vertical: bool },
    Leaders,
    ShipOut,
    Insert { vadjust: bool },
    NoAlign,
    LocalBox,
    MathChoice,
    MathStyle(u8),
    EqNo,
    LeftRight { opens: bool, closes: bool, options: bool },
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, Serialize, Deserialize)]
pub enum Material {
    Char,
    Glyph,
    Unpackage {
        take: bool,
    },
    Discards(bool),
    Rule {
        shown: bool,
    },
    Glue,
    Fil(u8),
    Discretionary,
    Hyphen,
    Space,
    ExHyphen,
    NoBoundary,
    Ghost,
    Boundary {
        number: bool,
    },
    /// satex's own. A box of size up to `most`, or marks and the like, around a forced break of a
    /// list moved onto the main one.
    Rows {
        boxed: bool,
        most: Option<crate::engine::value::Scaled>,
    },
    Waiting,
    Break,
    Align,
    LR,
}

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

pub const FI: u8 = 4;

pub fn takes(p: Primitive) -> (u8, Option<u8>) {
    use Primitive as P;
    match p {
        P::Load(_) => (1, Some(1)),
        P::Def { .. } => (2, None),
        P::Let { .. } => (2, Some(2)),
        P::Message { .. } => (1, Some(1)),
        P::Write | P::Expr(_) | P::Lua(LuaOp::Direct | LuaOp::Late | LuaOp::Escape) => (1, Some(1)),
        P::Text(_) | P::Expanded => (1, Some(1)),
        _ => (0, Some(0)),
    }
}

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

pub fn catalog(it: &mut Interner, engine: Engine) -> HashMap<Sym, Meaning> {
    engine.table().values().map(|r| (it.intern(r.entry.name), Meaning::Primitive(r.entry.means))).collect()
}

pub fn primitive_of(name: &str, p: Primitive, engine: Engine) -> Option<&'static str> {
    let names = primitive_names(engine);
    match names.get_key_value(name) {
        Some((own, q)) if *q == p => Some(own),
        _ => names.iter().filter(|(_, q)| **q == p).map(|(n, _)| n.as_str()).min(),
    }
}

pub fn manual(name: &str, engine: Engine) -> Option<&'static Manual> {
    engine.def().manual_of(engine.table(), name)
}

pub fn pdf_only(engine: Engine, p: Primitive, name: &str) -> bool {
    engine.pdf_means(p) && engine.entry(name).is_some_and(|entry| entry.pdf && entry.means == p)
}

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
        P::LastItem(_) | P::Expr(_) => Modes::NONE,
        P::Mode(ModeCmd::Shift { vertical: false }) => Modes::ANY_VERTICAL,
        P::Mode(ModeCmd::Shift { .. } | ModeCmd::Insert { vadjust: true }) | P::Command(Syntax::ItalicCorrection) => {
            Modes::ANY_HORIZONTAL.union(Modes::ANY_MATH)
        }
        P::Mode(ModeCmd::Vertical(Material::Align)) => {
            Modes::ANY_VERTICAL.union(Modes::ANY_HORIZONTAL).union(Modes::DISPLAY_MATH)
        }
        P::Mode(ModeCmd::EqNo) => Modes::DISPLAY_MATH,
        P::Command(Syntax::SetLanguage) => Modes::ANY_HORIZONTAL,
        _ => return None,
    })
}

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
    table.retain(|sym, _| !is_expl3_name(it.name(*sym)));
    table
}

/// Primitives whose current arm is a known bug: name and where the bug is.
/// `doc/wiki/primitive-coverage.md` flags these.
pub fn known_bugs() -> &'static [(&'static str, &'static str)] {
    &[]
}
