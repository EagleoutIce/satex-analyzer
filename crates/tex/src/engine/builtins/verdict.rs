//! How faithfully satex models each primitive.

use super::*;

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
        Cond::BoxDirection(_) => at!(V::Exact, "the direction the box was made in"),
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
        Syntax::Direction(_) => at!(V::Approximated, "set for the list, sizes of text in a vertical one are unknown"),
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
