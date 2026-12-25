//! What a command's arguments are: the label, key, file or [`Ty`] each one
//! holds. Completion and signatures ask this. Three sources, in order:
//! - the run's evidence: the calls that made an occurrence or a load, and
//!   the scanned tokens, matched to the braced argument holding their key;
//! - the flow through the project's macro bodies: an argument handed on,
//!   behind a literal prefix or not, to a role-bearing argument has it too;
//! - a seed of kernel and package conventions, for commands the project
//!   does not redefine.

use crate::analysis::machine::Analysis;
use crate::engine::builtins::{LoadKind, OccKind};
use crate::engine::tex::{Catcode, MacroDef, ParamItem, RegKind, Sym, Tok, Token, group_end};
use std::rc::Rc;

/// What one argument is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoleKind {
    Occ(OccKind),
    Load(LoadKind),
    Type(Ty),
}

impl RoleKind {
    /// The type the role gives its argument: a key is a key, what a tool
    /// or load reads as a file is a file of the kind it reads.
    pub fn ty(self) -> Ty {
        use FileKind as F;
        match self {
            RoleKind::Occ(OccKind::Bibliography) => Ty::File(F::Bib),
            RoleKind::Occ(OccKind::BibStyle) => Ty::File(F::Bst),
            RoleKind::Occ(OccKind::Graphics) => Ty::File(F::Graphic),
            RoleKind::Occ(OccKind::Ref | OccKind::Label) => Ty::Key(KeyKind::Label),
            RoleKind::Occ(OccKind::Cite | OccKind::BibItem) => Ty::Key(KeyKind::Cite),
            RoleKind::Occ(OccKind::BeginEnvironment | OccKind::EndEnvironment) => Ty::Key(KeyKind::Environment),
            RoleKind::Occ(OccKind::Key | OccKind::KeyUse) => Ty::Key(KeyKind::Declared),
            RoleKind::Occ(OccKind::Entry) => Ty::Key(KeyKind::Entry),
            // What a tool's input line or a message carries says nothing of the argument's kind.
            RoleKind::Occ(OccKind::Write | OccKind::Message) => Ty::Bottom,
            RoleKind::Occ(_) => Ty::Key(KeyKind::Any),
            RoleKind::Load(LoadKind::Class) => Ty::File(F::Cls),
            RoleKind::Load(LoadKind::Package) => Ty::File(F::Sty),
            RoleKind::Load(LoadKind::Input | LoadKind::Include) => Ty::File(F::Tex),
            RoleKind::Load(_) => Ty::File(F::Any),
            RoleKind::Type(t) => t,
        }
    }
}

/// What a key names, which conventions and lints match on. `Any` joins two kinds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum KeyKind {
    Label,
    Cite,
    Option,
    /// A key pgfkeys stores under its family's path (`/tikz/thick`), below `Option`.
    Pgf,
    Environment,
    /// A key a document command declares and others read by its name
    /// (`\\newglossaryentry{k}`, `\\gls{k}`, `\\newacronym`).
    Declared,
    /// A term an index or glossary program sorts (`\\index{term}`).
    Entry,
    /// A color's name, which a `\\csname` forms for the color's definition (xcolor's `\\color@⟨name⟩`).
    Color,
    /// A programming language a code listing highlights: listings' `language=`, a minted lexer.
    Language,
    Any,
}

named_enum! {
    /// What an expl3 variable holds, by the module of the function that made or
    /// set it (`\tl_set:Nn`, `\seq_new:N`).
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
    pub enum VarKind {
        Tl => "tl",
        Str => "str",
        Clist => "clist",
        Seq => "seq",
        Prop => "prop",
        Fp => "fp",
        Bool => "bool",
        Regex => "regex",
        Coffin => "coffin",
        Flag => "flag",
        Intarray => "intarray",
        Cctab => "cctab",
        Int => "int",
        Dim => "dim",
        Skip => "skip",
        Muskip => "muskip",
    }
}

impl VarKind {
    /// The kind whose variable an expl3 function takes as its first
    /// argument: `\tl_set:Nn`, `\seq_gput_right:cn`. None for another
    /// module or a function of no variable (`\tl_if_empty:nTF`).
    pub fn of_function(name: &str) -> Option<VarKind> {
        let (base, sig) = name.trim_start_matches('\\').split_once(':')?;
        let module = base.split('_').next()?;
        if !sig.starts_with(['N', 'c']) {
            return None;
        }
        VarKind::parse(module)
    }

    /// The type of a token that names a variable of this kind: TeX types the registers itself ([`Ty::Reg`]).
    pub fn ty(self) -> Ty {
        match self {
            VarKind::Int | VarKind::Dim | VarKind::Skip | VarKind::Muskip => Ty::Cs,
            kind => Ty::Var(kind),
        }
    }
}

/// What a file argument is read as: the extension its program adds and the
/// kpathsea path it searches (`TEXINPUTS`, `BIBINPUTS`, `BSTINPUTS`). `Any` joins two kinds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum FileKind {
    Tex,
    Sty,
    Cls,
    Bib,
    Bst,
    Bbx,
    Cbx,
    /// A package the code names by a prefix around the argument: beamer's
    /// `\\usetheme{x}` loads `beamerthemex.sty`.
    Theme,
    /// A figure: the extensions come from the run's own graphics.
    Graphic,
    Any,
}

/// Each kind's extension, label and installed tree. Empty where none: the run
/// decides a graphic's extension, and `.tex` trees are documentation.
const FILE_KINDS: [(FileKind, &str, &str, &str); 10] = [
    (FileKind::Tex, "tex", "TeX file", ""),
    (FileKind::Sty, "sty", "package", "tex"),
    (FileKind::Cls, "cls", "class", "tex"),
    (FileKind::Bib, "bib", "bibliography database", "bibtex/bib"),
    (FileKind::Bst, "bst", "bibliography style", "bibtex/bst"),
    (FileKind::Bbx, "bbx", "biblatex bibliography style", "tex"),
    (FileKind::Cbx, "cbx", "biblatex citation style", "tex"),
    (FileKind::Theme, "sty", "theme", "tex"),
    (FileKind::Graphic, "", "graphic file", ""),
    (FileKind::Any, "", "file", ""),
];

impl FileKind {
    fn row(self) -> (&'static str, &'static str, &'static str) {
        FILE_KINDS.iter().find(|r| r.0 == self).map_or(("", "file", ""), |r| (r.1, r.2, r.3))
    }

    pub fn ext(self) -> Option<&'static str> {
        Some(self.row().0).filter(|e| !e.is_empty())
    }

    pub fn label(self) -> &'static str {
        self.row().1
    }

    pub fn tree(self) -> Option<&'static str> {
        Some(self.row().2).filter(|t| !t.is_empty())
    }

    /// The kind whose extension is `ext`.
    pub fn of_ext(ext: &str) -> Option<FileKind> {
        FILE_KINDS.iter().find(|r| !ext.is_empty() && r.1 == ext).map(|r| r.0)
    }
}

impl std::fmt::Display for RoleKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RoleKind::Occ(k) => f.write_str(k.as_str()),
            RoleKind::Load(k) => f.write_str(k.as_str()),
            RoleKind::Type(t) => t.fmt(f),
        }
    }
}

/// What text an argument holds, as TeX reads it. A join goes up to the
/// nearest common text: a register's name is text of its value's kind, and a
/// dimension is glue without stretch (tex.web §§ 440, 448, 461, 1224).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum Ty {
    Bottom,
    /// ⟨number⟩ (`scan_int`, § 440).
    Number,
    /// ⟨dimen⟩ (`scan_dimen`, § 448).
    Dimen,
    /// ⟨glue⟩ (`scan_glue`, § 461).
    Glue,
    /// ⟨mudimen⟩ or ⟨muglue⟩ (§ 461 with `mu`).
    MuGlue,
    /// Any of the four.
    Quantity,
    /// A register an assignment names (§ 1224).
    Reg(RegKind),
    /// A register of a kind the text does not fix: what a body assigns
    /// `#i` to (`#1#2\relax`).
    Register,
    /// A box register's number (`\box`, `\copy`, `\setbox`, § 1079).
    Box,
    /// The characters of a register's name a `\csname` forms (LaTeX's
    /// `c@⟨counter⟩`).
    Named(RegKind),
    /// A key of a kind the role fixes.
    Key(KeyKind),
    /// A file of a kind the program reading it fixes.
    File(FileKind),
    /// Characters forming a name.
    Name,
    /// A control sequence an assignment defines (`get_r_token`, § 1215).
    Cs,
    /// A conditional `\newif` defines (`\if⟨name⟩`).
    Switch,
    /// An expl3 variable of a kind ([`VarKind`]): a control sequence the
    /// module's functions made or set.
    Var(VarKind),
    /// The key list a loading command takes in its optional argument.
    Options,
    /// Text a command reads between `<` and `>`: beamer's overlay specification (`<2->`).
    Overlay,
    /// A release date a body compares with the one a file provides
    /// (`2020/01/01`, read as a number): the file must be at least that new.
    Date,
    /// A definition's replacement text (tex.web § 473): code.
    Body,
    /// Balanced text of any kind, names and code alike.
    Text,
    Top,
}

impl Ty {
    /// Every type, from `Top` down, children after their parents.
    pub fn all() -> Vec<Ty> {
        use Ty::*;
        let regs = RegKind::ALL
            .iter()
            .copied()
            .filter(|k| !matches!(k, RegKind::Char | RegKind::MathChar | RegKind::UMathChar));
        let keys = [
            KeyKind::Any,
            KeyKind::Label,
            KeyKind::Cite,
            KeyKind::Option,
            KeyKind::Pgf,
            KeyKind::Environment,
            KeyKind::Declared,
            KeyKind::Entry,
            KeyKind::Color,
            KeyKind::Language,
        ];
        let files = FILE_KINDS.iter().map(|r| r.0).filter(|k| *k != FileKind::Any);
        let mut out = vec![
            Top, Quantity, Number, Dimen, Glue, MuGlue, Box, Register, Cs, Switch, Options, Date, Text, Name, Body,
            Overlay,
        ];
        out.extend(VarKind::ALL.iter().map(|k| Var(*k)));
        out.extend(regs.clone().map(Reg));
        out.extend(regs.map(Named));
        out.extend(keys.map(Key));
        out.push(File(FileKind::Any));
        out.extend(files.map(File));
        out.push(Bottom);
        out
    }

    /// The next type up.
    /// The family charts and chips colour the type by.
    pub fn family(self) -> &'static str {
        match self {
            Ty::Top | Ty::Bottom => "top",
            Ty::Number | Ty::Dimen | Ty::Glue | Ty::MuGlue | Ty::Quantity | Ty::Box => "quantity",
            Ty::Reg(_) | Ty::Register | Ty::Named(_) => "register",
            Ty::Key(_) | Ty::Options => "key",
            Ty::File(_) => "file",
            Ty::Var(_) => "expl3",
            Ty::Cs | Ty::Switch => "cs",
            _ => "text",
        }
    }

    /// What the type stands for and an example, for the table of the types
    /// in the wiki (the example marks the argument with `⟨…⟩`).
    pub fn about(self) -> (&'static str, &'static str) {
        use Ty::*;
        match self {
            Top => ("no information, the join of unrelated types", ""),
            Quantity => {
                ("a number, dimen, glue or muglue", "`\\numexpr1+⟨\\dimexpr 1pt\\relax⟩` is read as a quantity")
            }
            Number => ("⟨number⟩, read by `scan_int`", "`\\penalty⟨100⟩`"),
            Dimen => ("⟨dimen⟩, read by `scan_dimen`", "`\\kern⟨2pt⟩`"),
            Glue => ("⟨glue⟩, a dimen with optional stretch and shrink", "`\\hskip⟨1pt plus 1fil⟩`"),
            MuGlue => ("⟨mudimen⟩ or ⟨muglue⟩", "`\\mskip⟨3mu⟩`"),
            Reg(RegKind::Count) => ("a count register an assignment names", "`\\advance⟨\\count@⟩ by 1`"),
            Box => ("a box register's number", "`\\setbox⟨0⟩\\hbox{}`"),
            Reg(RegKind::Dimen) => ("a dimen register an assignment names", "`\\advance⟨\\parindent⟩ by 1pt`"),
            Reg(RegKind::Skip) => ("a skip register an assignment names", "`\\advance⟨\\parskip⟩ by 1pt`"),
            Reg(RegKind::MuSkip) => ("a muskip register an assignment names", "`\\advance⟨\\medmuskip⟩ by 1mu`"),
            Reg(_) => ("the other registers an assignment names", "`⟨\\toks@⟩={a}`"),
            Register => (
                "a register of a kind the text does not fix, what a body assigns `#1` to",
                "`\\def\\x#1#2{\\advance⟨#1⟩ by #2}`",
            ),
            Text => ("balanced text of any kind", "`\\textbf{⟨a name or code⟩}`"),
            Name => ("characters forming a name", "`\\csname ⟨foo⟩\\endcsname`"),
            Named(RegKind::Count) => ("the name of a LaTeX counter, `c@⟨counter⟩`", "`\\setcounter{⟨section⟩}{1}`"),
            Named(_) => ("the name of a register of that kind a `\\csname` forms", "`\\csname dimen⟨foo⟩\\endcsname`"),
            Key(KeyKind::Any) => ("a key of no known kind", "`\\mykey{⟨x⟩}` of unknown role"),
            Key(KeyKind::Label) => ("a label a command defines or references", "`\\ref{⟨sec:intro⟩}`"),
            Key(KeyKind::Cite) => ("a bibliography entry's key", "`\\cite{⟨knuth84⟩}`"),
            Key(KeyKind::Option) => ("an option or key a key list names", "`\\usepackage[⟨draft⟩]{x}`"),
            Key(KeyKind::Pgf) => ("a key pgfkeys stores under its family's path", "`\\draw[⟨thick⟩]` is `/tikz/thick`"),
            Key(KeyKind::Environment) => ("an environment's name", "`\\begin{⟨itemize⟩}`"),
            Key(KeyKind::Declared) => (
                "a key a document command declares and others read by its name",
                "`\\gls{⟨graph⟩}` after `\\newglossaryentry{graph}`",
            ),
            Key(KeyKind::Entry) => ("a term an index or glossary program sorts", "`\\index{⟨source⟩}`"),
            Key(KeyKind::Color) => {
                ("a color's name, which a `\\csname` forms for its definition", "`\\color{⟨brand⟩}`")
            }
            Key(KeyKind::Language) => (
                "a programming language a code listing highlights",
                "`\\begin{lstlisting}[language=⟨Python⟩]`, `\\begin{minted}{⟨python⟩}`",
            ),
            File(FileKind::Any) => ("a file of no known kind", "`\\input{⟨a⟩}` read as `.bib` and `.tex`"),
            File(FileKind::Tex) => ("a file read as TeX source", "`\\input{⟨chapter1⟩}`"),
            File(FileKind::Sty) => ("a package", "`\\usepackage{⟨amsmath⟩}`"),
            File(FileKind::Cls) => ("a document class", "`\\documentclass{⟨article⟩}`"),
            File(FileKind::Bib) => ("a BibTeX database", "`\\bibliography{⟨refs⟩}`"),
            File(FileKind::Bst) => ("a BibTeX style", "`\\bibliographystyle{⟨plain⟩}`"),
            File(FileKind::Bbx) => ("a biblatex bibliography style", "`\\usepackage[style=⟨authoryear⟩]{biblatex}`"),
            File(FileKind::Cbx) => ("a biblatex citation style", "`\\usepackage[citestyle=⟨numeric⟩]{biblatex}`"),
            File(FileKind::Graphic) => ("a figure, its extension decided by the run", "`\\includegraphics{⟨fig⟩}`"),
            File(FileKind::Theme) => ("a package the code names by a prefix around the text", "`\\usetheme{⟨Madrid⟩}`"),
            Overlay => {
                ("text a command reads between `<` and `>`, beamer's overlay specification", "`\\only<⟨2-⟩>{x}`")
            }
            Cs => ("a control sequence an assignment defines", "`\\def⟨\\foo⟩{}`"),
            Switch => ("a conditional `\\newif` defines, `\\if⟨name⟩`", "`\\newif⟨\\ifdraft⟩`"),
            Var(VarKind::Str | VarKind::Clist) => {
                ("a string or comma list, which expl3 keeps as token lists", "`\\str_set:Nn⟨\\l_my_str⟩{x}`")
            }
            Var(_) => (
                "an expl3 variable, by the module of the function that made or set it in the run (`\\tl_set:Nn`, `\\seq_new:N`)",
                "`\\tl_set:Nn⟨\\l_my_tl⟩{x}`",
            ),
            Options => ("the key list a load takes in its optional argument", "`\\usepackage⟨[a,b]⟩{x}`"),
            Date => ("a release date a body compares with the one a file provides, read as a number", ""),
            Body => ("a definition's replacement text, code", "`\\def\\x{⟨\\kern1pt⟩}`"),
            Bottom => ("no text, below every type", ""),
        }
    }

    pub fn parent(self) -> Ty {
        use Ty::*;
        match self {
            Bottom => Bottom,
            Dimen | Reg(RegKind::Skip) => Glue,
            Number | Glue | MuGlue => Quantity,
            Reg(RegKind::Count) | Box => Number,
            Reg(RegKind::Dimen) => Dimen,
            Reg(RegKind::MuSkip) => MuGlue,
            Named(_) | Key(KeyKind::Any) | File(FileKind::Any) => Name,
            Name | Body | Date | Overlay => Text,
            Key(_) => Key(KeyKind::Any),
            File(_) => File(FileKind::Any),
            Switch
            | Var(
                VarKind::Tl
                | VarKind::Seq
                | VarKind::Prop
                | VarKind::Fp
                | VarKind::Bool
                | VarKind::Regex
                | VarKind::Coffin
                | VarKind::Flag
                | VarKind::Intarray
                | VarKind::Cctab,
            ) => Cs,
            // registers (interface3)
            Var(VarKind::Int) => Reg(RegKind::Count),
            Var(VarKind::Dim) => Reg(RegKind::Dimen),
            Var(VarKind::Skip) => Reg(RegKind::Skip),
            Var(VarKind::Muskip) => Reg(RegKind::MuSkip),
            // A string and a comma list are token lists (interface3).
            Var(VarKind::Str | VarKind::Clist) => Var(VarKind::Tl),
            Reg(_) | Register | Quantity | Text | Cs | Options | Top => Top,
        }
    }

    /// The least type above both.
    pub fn join(self, other: Ty) -> Ty {
        let up = |t: Ty| std::iter::successors(Some(t), |t| (*t != Ty::Top).then(|| t.parent()));
        match (self, other) {
            (Ty::Bottom, t) | (t, Ty::Bottom) => t,
            _ => up(other).find(|t| up(self).any(|s| s == *t)).unwrap_or(Ty::Top),
        }
    }

    pub fn leq(self, other: Ty) -> bool {
        self.join(other) == other
    }

    /// The type of a name's own text: a register or parameter is text of
    /// its kind, a `\chardef` constant a number.
    pub fn of_meaning(meaning: &crate::engine::tex::Meaning) -> Option<Ty> {
        use crate::engine::builtins::Primitive as P;
        Some(match meaning {
            crate::engine::tex::Meaning::Register(k, _) if k.is_constant() => Ty::Number,
            crate::engine::tex::Meaning::Register(k, _) => Ty::Reg(*k),
            m => match m.prim()? {
                P::IntegerParameter => Ty::Reg(RegKind::Count),
                P::DimenParameter => Ty::Reg(RegKind::Dimen),
                P::GlueParameter { mu } => Ty::Reg(if mu { RegKind::MuSkip } else { RegKind::Skip }),
                _ => return None,
            },
        })
    }

    /// What a scanner calls the quantity it reads ([`crate::analysis::machine::Machine::probe_scans`]).
    pub fn scanned(what: &str) -> Option<Ty> {
        Some(match what {
            "number" => Ty::Number,
            "dimen" => Ty::Dimen,
            "glue" => Ty::Glue,
            "mudimen" | "muglue" => Ty::MuGlue,
            _ => return None,
        })
    }
}

impl std::fmt::Display for Ty {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Ty::Reg(k) => write!(f, "{} register", k.as_str()),
            Ty::Named(RegKind::Count) => f.write_str("counter"),
            Ty::Named(k) => write!(f, "{} name", k.as_str()),
            Ty::Var(k) => write!(f, "{} variable", k.as_str()),
            Ty::File(k) if *k != FileKind::Any => match k.ext() {
                Some(ext) => write!(f, "{} (.{ext})", k.label()),
                None => f.write_str(k.label()),
            },
            t => f.write_str(match t {
                Ty::Bottom => "nothing",
                Ty::Number => "number",
                Ty::Dimen => "dimen",
                Ty::Glue => "glue",
                Ty::MuGlue => "muglue",
                Ty::Quantity => "quantity",
                Ty::Box => "box",
                Ty::Register => "register",
                Ty::Key(KeyKind::Label) => "label",
                Ty::Key(KeyKind::Cite) => "citation key",
                Ty::Key(KeyKind::Option) => "option key",
                Ty::Key(KeyKind::Pgf) => "pgf key",
                Ty::Key(KeyKind::Environment) => "environment name",
                Ty::Key(KeyKind::Declared) => "declared key",
                Ty::Key(KeyKind::Entry) => "index entry",
                Ty::Key(KeyKind::Color) => "color name",
                Ty::Key(KeyKind::Language) => "code language",
                Ty::Key(KeyKind::Any) => "key",
                Ty::File(_) => "file",
                Ty::Name => "name",
                Ty::Cs => "control sequence",
                Ty::Switch => "conditional",
                Ty::Var(_) => unreachable!("written above"),
                Ty::Options => "options",
                Ty::Overlay => "overlay specification",
                Ty::Date => "date, at least",
                Ty::Body => "definition body",
                Ty::Text => "text",
                _ => "any",
            }),
        }
    }
}

impl std::fmt::Display for Role {
    /// `#1 ref`, or with the text a wrapper puts before it, `#1 ref after sec:`.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "#{} {}", self.arg + 1, self.kind)?;
        if !self.prefix.is_empty() {
            write!(f, " after {}", self.prefix)?;
        }
        if !self.suffix.is_empty() {
            write!(f, " before {}", self.suffix)?;
        }
        Ok(())
    }
}

/// Argument `arg` (counting braced arguments from 0) of a command is a
/// `kind`; its key is `prefix`, then what the argument holds (an item of
/// it, for a list), then `suffix`: `\usetikzlibrary{calc}` loads
/// `tikzlibrarycalc.code.tex`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Role {
    pub arg: usize,
    pub kind: RoleKind,
    pub prefix: String,
    pub suffix: String,
}

impl Role {
    /// The type it gives its argument: a package the code names behind a prefix is a theme.
    pub fn ty(&self) -> Ty {
        match self.kind {
            RoleKind::Load(LoadKind::Package) if !self.prefix.is_empty() => Ty::File(FileKind::Theme),
            k => k.ty(),
        }
    }
}

/// How deep the flow follows macros calling macros.
const DEPTH: usize = 6;

/// The roles of `cmd`'s arguments.
pub fn roles(analysis: &Analysis, cmd: &str) -> Vec<Role> {
    roles_typed(analysis, sources(analysis), cmd)
}

/// [`roles`] for a command the run never saw name anything: what one probe
/// call shows, once per command and analysis, for the argument at the cursor
/// only (never lists, see [`roles`]).
pub fn roles_probed(analysis: &Analysis, cmd: &str) -> Vec<Role> {
    let names = |r: &Role| match r.kind {
        RoleKind::Occ(_) | RoleKind::Load(_) => true,
        RoleKind::Type(t) => matches!(t, Ty::Key(_) | Ty::File(_)),
    };
    let seen = roles(analysis, cmd);
    if seen.iter().any(names) {
        return seen;
    }
    let probed =
        analysis.interner.lookup(cmd).map(|s| crate::analysis::probe::argument_roles(analysis, s)).unwrap_or_default();
    // what the probe found stands for the conventions' guess, the typed roles stay
    seen.into_iter().filter(|r| !names(r)).chain(probed).collect()
}

/// The types the run read in `cmd`'s `[…]` arguments, by their place
/// among those, joined per place.
pub fn optional_types(analysis: &Analysis, cmd: &str) -> Vec<(usize, Ty)> {
    let mut out: Vec<(usize, Ty)> = Vec::new();
    for (arg, ty, _) in sources(analysis).typed_in(cmd).filter(|(.., optional)| *optional) {
        join_at(&mut out, arg, ty);
    }
    out
}

/// Joins `ty` into `arg`'s type in `types`, or adds it.
fn join_at(types: &mut Vec<(usize, Ty)>, arg: usize, ty: Ty) {
    match types.iter_mut().find(|(a, _)| *a == arg) {
        Some((_, t)) => *t = t.join(ty),
        None => types.push((arg, ty)),
    }
}

fn roles_typed(analysis: &Analysis, sources: &Sources, cmd: &str) -> Vec<Role> {
    let mut out = roles_at(analysis, sources, cmd, 0);
    // A defining argument is no use of its key, even when the run reads it back.
    let defines = |arg: usize, out: &[Role]| {
        out.iter()
            .any(|r| r.arg == arg && matches!(r.kind, RoleKind::Occ(OccKind::Label | OccKind::BibItem | OccKind::Key)))
    };
    let all = out.clone();
    out.retain(|r| !(matches!(r.kind, RoleKind::Occ(OccKind::Ref | OccKind::KeyUse)) && defines(r.arg, &all)));
    // Types an argument was seen to take join to one.
    let mut joined: Vec<Role> = Vec::new();
    for r in out.iter().filter(|r| matches!(r.kind, RoleKind::Type(_))) {
        match joined.iter_mut().find(|j| j.arg == r.arg) {
            Some(j) => j.kind = RoleKind::Type(j.kind.ty().join(r.kind.ty())),
            None => joined.push(r.clone()),
        }
    }
    out.retain(|r| !matches!(r.kind, RoleKind::Type(_)));
    // What the body does with an argument no use typed.
    let body = analysis.interner.lookup(cmd).and_then(|s| analysis.env.meaning(s).as_macro().cloned());
    let (statics, pairs) = body.map(|m| assigned(analysis, &m.replacement_text)).unwrap_or_default();
    // The value of a register a use named is of that register's kind.
    for (reg, value) in pairs {
        let named = joined.iter().find(|j| j.arg == reg).map(|j| j.kind.ty());
        if let Some(Ty::Reg(kind)) = named
            && !joined.iter().any(|j| j.arg == value)
            && Ty::Reg(kind).parent().leq(Ty::Quantity)
        {
            joined.push(Role {
                arg: value,
                kind: RoleKind::Type(Ty::Reg(kind).parent()),
                prefix: String::new(),
                suffix: String::new(),
            });
        }
    }
    for (arg, ty) in statics {
        if !joined.iter().any(|j| j.arg == arg) {
            joined.push(Role { arg, kind: RoleKind::Type(ty), prefix: String::new(), suffix: String::new() });
        }
    }
    out.extend(joined);
    out.sort_by_key(|r| (r.arg, r.prefix.clone(), r.kind.to_string()));
    out.dedup();
    out
}

/// The type of each argument `roles` names: what TeX read it as, else
/// what its other roles make it (a key, a file). Sorted by argument.
pub fn arg_types(roles: &[Role]) -> Vec<(usize, Ty)> {
    // A bare name takes its type from its uses, a key read as a file included.
    let read = |r: &&Role| {
        let others = |f: &dyn Fn(&Role) -> bool| roles.iter().any(|o| o.arg == r.arg && f(o));
        let file = |o: &Role| !matches!(o.kind, RoleKind::Type(_)) && matches!(o.ty(), Ty::File(_));
        match r.kind {
            RoleKind::Type(t) => t != Ty::Name || !others(&|o| !matches!(o.kind, RoleKind::Type(_))),
            // a key some call declared is of the kind another read of it names (`\\begin{mybox}` reads `\\mybox`)
            _ if r.ty() == Ty::Key(KeyKind::Declared)
                && others(&|o| matches!(o.ty(), Ty::Key(k) if k != KeyKind::Declared && k != KeyKind::Any)) =>
            {
                false
            }
            _ => !others(&|o| matches!(o.kind, RoleKind::Type(t) if t != Ty::Name)) && (file(r) || !others(&file)),
        }
    };
    let mut out: Vec<(usize, Ty)> = Vec::new();
    for r in roles.iter().filter(read) {
        join_at(&mut out, r.arg, r.ty());
    }
    // a message or a tool's line naming the argument types nothing
    out.retain(|(_, t)| *t != Ty::Bottom);
    out.sort_by_key(|(arg, _)| *arg);
    out
}

/// Each parameter with its type.
type ParamTypes = Vec<(usize, Ty)>;

/// Per command, the arguments its typed tokens stand in, in the run's order: the place among
/// the braced ones, or among the `[…]` ones when the last is `true`.
type Typed = crate::fixed::HashMap<String, Vec<(usize, Ty, bool)>>;

/// A file's text and where its lines start.
fn lined_text(analysis: &Analysis, file: crate::engine::tex::FileId) -> Option<(String, Vec<usize>)> {
    let path = &analysis.files.get(usize::from(file))?.path;
    let text = crate::project::overlay::read_to_string(std::path::Path::new(path)).ok()?;
    let starts = std::iter::once(0).chain(text.match_indices('\n').map(|(i, _)| i + 1)).collect();
    Some((text, starts))
}

/// The run's typed tokens ([`crate::analysis::facts::Facts::types`]), each matched to
/// the braced argument of the command its source text stands in. A
/// definition's body is no argument (`\def\x{…}`), and a name the run
/// left a register or constant is no command (`\setlength\x{…}`).
fn typed(analysis: &Analysis) -> (Typed, Vec<(String, Ty)>, Vec<Scanned>) {
    // Each file's text and where its lines start.
    let mut texts: crate::fixed::HashMap<crate::engine::tex::FileId, Option<(String, Vec<usize>)>> = Default::default();
    // Asked once per file, not per definition: a path walk and a file test each.
    let own: Vec<bool> =
        (0..analysis.files.len()).map(|f| analysis.project_file(f as crate::engine::tex::FileId)).collect();
    let own = |f: crate::engine::tex::FileId| own.get(usize::from(f)).copied().unwrap_or(false);
    let defs = analysis.facts.defs.iter().filter(|d| own(d.span.file));
    let bodies: Vec<crate::engine::tex::Span> =
        defs.filter_map(|d| d.mac.as_ref()?.replacement_text.first().map(|t| t.span)).collect();
    for at in bodies.iter().chain(analysis.facts.types.keys()) {
        texts.entry(at.file).or_insert_with(|| lined_text(analysis, at.file));
    }
    let source = |at: crate::engine::tex::Span| -> Option<(&str, usize)> {
        let (text, lines) = texts.get(&at.file)?.as_ref()?;
        let start = *lines.get(usize::try_from(at.line).ok()?.checked_sub(1)?)?;
        Some((text, start + crate::engine::source::byte_of_col(&text[start..], at.col)))
    };
    let bodies: crate::fixed::HashSet<(crate::engine::tex::FileId, usize)> =
        bodies.iter().filter_map(|at| Some((at.file, source(*at)?.1))).collect();
    let mut out = Typed::default();
    // A body that stands in another command's argument makes that argument
    // a body (`\newcommand{\x}{…}`); `\def\x{…}` names no other command.
    for d in analysis.facts.defs.iter().filter(|d| own(d.span.file)) {
        let Some(at) = d.mac.as_ref().and_then(|m| m.replacement_text.first()).map(|t| t.span) else { continue };
        let Some((text, byte)) = source(at) else { continue };
        let Some((cmd, arg, _, optional)) = enclosing_call(text, byte) else { continue };
        let name = analysis.interner.name(d.name);
        // A robust command's body stands under its own name with a space (`\\rob `).
        if cmd != name && name.strip_suffix(' ') != Some(cmd) && analysis.defined(cmd) {
            out.entry(cmd.to_string()).or_default().push((arg, Ty::Body, optional));
        }
    }
    let mut values = Vec::new();
    let mut scanned = Vec::new();
    // in span order: the table's own order is its hash's
    let mut typed: Vec<_> = analysis.facts.types.iter().collect();
    typed.sort_unstable_by_key(|(at, _)| **at);
    for (at, ty) in typed {
        let Some((text, byte)) = source(*at) else { continue };
        if let Some(key) = value_key(text, byte) {
            values.push((key.to_string(), *ty));
        }
        let Some((cmd, arg, open, optional)) = enclosing_call(text, byte) else { continue };
        // an environment's arguments are its command's: `\begin{minted}{python}` is `\minted{python}`
        let (cmd, arg) = match environment(text, cmd) {
            Some(env) if optional => (env, arg),
            Some(env) if arg > 0 => (env, arg - 1),
            _ => (cmd, arg),
        };
        if !optional && matches!(ty, Ty::Number | Ty::Dimen | Ty::Glue | Ty::MuGlue | Ty::Quantity) {
            let (_, lines) = texts.get(&at.file).and_then(Option::as_ref).expect("read");
            scanned.extend(group_columns(text, lines, at.file, open));
        }
        let first = text.len() - text[open + 1..].trim_start().len();
        let Some(sym) = analysis.interner.lookup(cmd) else { continue };
        let meaning = analysis.env.meaning(sym);
        let command = !matches!(meaning, crate::engine::tex::Meaning::Register(..))
            && !matches!(meaning.prim(), Some(crate::engine::builtins::Primitive::Register(_)));
        if command && !bodies.contains(&(at.file, first)) {
            out.entry(cmd.to_string()).or_default().push((arg, *ty, optional));
        }
    }
    scanned.sort_unstable();
    scanned.dedup();
    (out, values, scanned)
}

/// Where an argument TeX scanned a number or length from stands: the brace group opening at byte `open` of `text`,
/// per line, as file, line and the columns it covers. What the scan left over (`,2-2` of `\\cline{1-1,2-2}`) is data too.
fn group_columns(text: &str, lines: &[usize], file: crate::engine::tex::FileId, open: usize) -> Vec<Scanned> {
    let b = text.as_bytes();
    let (mut depth, mut close) = (0, text.len());
    for (i, c) in b.iter().enumerate().skip(open) {
        match c {
            b'{' if i == 0 || b[i - 1] != b'\\' => depth += 1,
            b'}' if b[i - 1] != b'\\' => depth -= 1,
            // an argument does not span a paragraph
            b'\n' if b.get(i + 1) == Some(&b'\n') => return Vec::new(),
            _ => {}
        }
        if depth == 0 {
            close = i;
            break;
        }
    }
    let line_of = |byte: usize| lines.partition_point(|&start| start <= byte);
    (line_of(open)..=line_of(close))
        .map(|line| {
            let start = lines[line - 1];
            let text_line = text[start..].lines().next().unwrap_or("");
            let from = if start <= open { open + 1 } else { start };
            let to = close.min(start + text_line.len());
            let col = |byte: usize| crate::engine::source::col_of_byte(text_line, byte - start);
            (file, line as u32, col(from.min(to)), col(to))
        })
        .collect()
}

/// A column range of one line: file, line, first column, column after the last.
pub type Scanned = (crate::engine::tex::FileId, u32, u32, u32);

/// The environment a `\begin` at `cmd` (a slice of `text`) opens.
fn environment<'a>(text: &'a str, cmd: &str) -> Option<&'a str> {
    let end = (cmd.as_ptr() as usize).checked_sub(text.as_ptr() as usize)? + cmd.len();
    (cmd == "begin").then(|| text.get(end..)?.trim_start().strip_prefix('{')?.split_once('}').map(|(e, _)| e.trim()))?
}

/// The key whose value in a key list holds byte `at` of `text` (`language={[LaTeX]TeX}`): the
/// name before the `=` its item opens with.
pub fn value_key(text: &str, at: usize) -> Option<&str> {
    let b = text.as_bytes();
    let mut depth = 0i32;
    for i in (0..at.min(b.len())).rev() {
        match b[i] {
            b'}' | b']' => depth += 1,
            b'{' | b'[' if depth > 0 => depth -= 1,
            // the value's own braces
            b'{' | b'[' if text[..i].trim_end().ends_with('=') => {}
            b'=' if depth == 0 => {
                let lead = text[..i].trim_end();
                let start = lead.rfind(|c: char| !(c.is_alphanumeric() || " -_".contains(c))).map_or(0, |k| k + 1);
                let key = lead[start..].trim();
                let opens = lead[..start].is_empty() || lead[..start].ends_with([',', '[', '{']);
                return (opens && !key.is_empty()).then_some(key);
            }
            b',' | b'{' | b'[' | b'\\' | b'\n' if depth == 0 => return None,
            _ => {}
        }
    }
    None
}

/// The type the run read a value of `key` in a key list as, joined over the values: only a kind of
/// key, which names what the value is.
pub fn value_type(analysis: &Analysis, key: &str) -> Option<Ty> {
    let named = |t: &Ty| matches!(t, Ty::Key(k) if !matches!(k, KeyKind::Option | KeyKind::Pgf | KeyKind::Any));
    let seen = sources(analysis).values.iter().filter(|(k, t)| k == key && named(t)).map(|(_, t)| *t);
    // the conventions (an editor seed) where the run read none: listings' language keys
    let seed = matches!(key, "language" | "alsolanguage" | "defaultdialect").then_some(Ty::Key(KeyKind::Language));
    seen.reduce(Ty::join).filter(named).or(seed)
}

/// The command whose argument holds byte `at` of `text`: its name, the
/// argument's place among those of its kind (braced, or `[…]` when the
/// last is `true`) and where it opens. It looks back no further than the
/// paragraph: an argument that spans one is rare, and so is not worth a
/// scan of the whole file per token.
fn enclosing_call(text: &str, at: usize) -> Option<(&str, usize, usize, bool)> {
    let b = text.as_bytes();
    let back = |i: usize| i.checked_sub(1).filter(|j| !(b[*j] == b'\n' && b.get(j + 1) == Some(&b'\n')));
    // Out to the group `at` stands in: braces nest, a `[` counts outside them.
    let (mut i, mut depth, mut bracket) = (at, 0, 0);
    loop {
        i = back(i)?;
        match b[i] {
            b'}' => depth += 1,
            b'{' if depth == 0 => break,
            b'{' => depth -= 1,
            b']' if depth == 0 => bracket += 1,
            b'[' if depth == 0 && bracket == 0 => break,
            b'[' if depth == 0 => bracket -= 1,
            _ => {}
        }
    }
    let (open, optional) = (i, b[i] == b'[');
    // The groups before it, back to the command's name.
    let mut arg = 0;
    loop {
        while back(i).is_some_and(|j| b[j].is_ascii_whitespace()) {
            i -= 1;
        }
        let (open, close) = match b.get(back(i)?)? {
            b'}' => (b'{', b'}'),
            b']' => (b'[', b']'),
            _ => break,
        };
        arg += usize::from((open == b'[') == optional);
        let mut depth = 0;
        loop {
            i = back(i)?;
            depth += i32::from(b[i] == close) - i32::from(b[i] == open);
            if depth == 0 {
                break;
            }
        }
    }
    if back(i).is_some_and(|j| b[j] == b'*') {
        i -= 1;
    }
    let end = i;
    while back(i).is_some_and(|j| b[j].is_ascii_alphabetic() || b[j] == b'@') {
        i -= 1;
    }
    (back(i).is_some_and(|j| b[j] == b'\\') && i < end).then(|| (&text[i..end], arg, open, optional))
}

fn roles_at(analysis: &Analysis, sources: &Sources, cmd: &str, depth: usize) -> Vec<Role> {
    let mut out = evidence(analysis, sources, cmd);
    out.extend(sources.typed_in(cmd).filter(|(.., optional)| !optional).map(|(arg, ty, _)| Role {
        arg,
        kind: RoleKind::Type(ty),
        prefix: String::new(),
        suffix: String::new(),
    }));
    let body = project_body(analysis, sources, cmd);
    if let Some(body) = &body
        && depth < DEPTH
    {
        out.extend(flow(analysis, sources, body, depth));
    }
    // A command the project defines anew is what its body says; the
    // conventions stand in only where the run saw nothing of it. Names the
    // call builds from the argument (TeX Live 2019's `\ver@x.sty` for a
    // missing `x`) say nothing of what it is.
    let decides = |r: &Role| match r.kind {
        RoleKind::Occ(k) => !matches!(k, OccKind::Key | OccKind::KeyUse),
        RoleKind::Load(_) => true,
        RoleKind::Type(_) => false,
    };
    if body.is_none() && !out.iter().any(decides) {
        out.extend(seed(analysis, cmd));
    }
    out
}

/// What the roles read of the run's sources, once per analysis: the typed tokens, the calls that made an occurrence
/// or a load, and the project's macros. Each is found by its command: a list asks the roles of hundreds of names.
#[derive(Clone, Default)]
pub struct Sources {
    typed: Typed,
    /// Each key whose value in a key list the run typed, with the type.
    values: Vec<(String, Ty)>,
    /// Only for [`evidence`]: most runs ask no role of a command the run left open.
    calls: crate::project::told::Told<Calls>,
    /// The arguments TeX scanned a number or length from ([`group_columns`]).
    scanned: Vec<Scanned>,
    /// The last macro definition of each name in the project's files, by its place in `facts.defs`.
    bodies: crate::project::told::Told<crate::fixed::HashMap<crate::engine::tex::Sym, usize>>,
}

impl Sources {
    fn typed_in(&self, cmd: &str) -> impl Iterator<Item = (usize, Ty, bool)> {
        self.typed.get(cmd).into_iter().flatten().copied()
    }
}

/// Each occurrence and load, and the files their calls stand in, once: a line of a thousand occurrences is held
/// once, not by each of them.
#[derive(Clone, Default)]
struct Calls {
    texts: Vec<String>,
    calls: Vec<Call>,
    /// The calls whose lines start with each [`name_run`], in order.
    named: crate::fixed::HashMap<String, Vec<usize>>,
}

/// The letters and `@` a name starts with: [`call_arguments`] takes a line for a command only where both agree in it.
fn name_run(name: &str) -> &str {
    &name[..name.find(|c: char| !c.is_ascii_alphabetic() && c != '@').unwrap_or(name.len())]
}

/// An occurrence or a load: its key and kind, and the line from the `\` of
/// the call that made it on, then from its own place on: the text and where in it.
#[derive(Clone)]
struct Call {
    lines: Vec<(usize, std::ops::Range<usize>)>,
    key: String,
    kind: RoleKind,
}

/// The source columns of the arguments TeX scanned a number or length from, which hold data, not prose.
pub fn scanned_arguments(analysis: &Analysis) -> &[Scanned] {
    &sources(analysis).scanned
}

fn sources(analysis: &Analysis) -> &Sources {
    analysis.role_sources.get_or_init(|| {
        let (typed, values, scanned) = typed(analysis);
        Sources { typed, values, scanned, ..Default::default() }
    })
}

/// Each occurrence and load, with the rest of the lines where a call may
/// stand: each file read once.
fn calls(analysis: &Analysis) -> Calls {
    let occurrences = analysis
        .facts
        .occurrences
        .iter()
        .map(|o| (o.call.map_or(o.span, |c| c.1), Some(o.span), o.key.as_str(), RoleKind::Occ(o.kind)));
    // a name the call formed xcolor's `\color@⟨name⟩` of is a color's, whatever relation also keys it
    let colors = (analysis.facts.color_uses.iter())
        .filter_map(|u| Some((u.call?, None, u.name.as_str(), RoleKind::Type(Ty::Key(KeyKind::Color)))));
    let loads =
        analysis.facts.loads.iter().map(|l| (l.call.unwrap_or(l.span), None, l.name.as_str(), RoleKind::Load(l.kind)));
    let mut texts: Vec<(String, Vec<usize>)> = Vec::new();
    let mut known: crate::fixed::HashMap<crate::engine::tex::FileId, Option<usize>> = Default::default();
    let calls: Vec<Call> = occurrences
        .chain(colors)
        .chain(loads)
        .filter_map(|(at, own, key, kind)| {
            let file = (*known.entry(at.file).or_insert_with(|| {
                texts.push(lined_text(analysis, at.file)?);
                Some(texts.len() - 1)
            }))?;
            let (text, starts) = &texts[file];
            // A value written later (biblatex's `.bcf`, at the start of the
            // document) stands where the document's call gave it.
            let rest = |at: crate::engine::tex::Span| {
                let start = *starts.get(usize::try_from(at.line).ok()?.checked_sub(1)?)?;
                let line = text[start..].lines().next()?;
                let from = crate::engine::source::byte_of_col(line, at.col);
                line.get(from..)?.starts_with('\\').then_some((file, start + from..start + line.len()))
            };
            let lines: Vec<_> =
                [Some(at), own.filter(|o| o.file == at.file)].into_iter().flatten().filter_map(rest).collect();
            (!lines.is_empty()).then(|| Call { lines, key: key.to_string(), kind })
        })
        .collect();
    let mut named: crate::fixed::HashMap<String, Vec<usize>> = Default::default();
    for (i, call) in calls.iter().enumerate() {
        for (text, line) in &call.lines {
            let at = named.entry(name_run(&texts[*text].0[line.start + 1..line.end]).to_string()).or_default();
            if at.last() != Some(&i) {
                at.push(i);
            }
        }
    }
    Calls { texts: texts.into_iter().map(|(text, _)| text).collect(), calls, named }
}

/// The roles the run saw `cmd`'s calls take: each occurrence or load made
/// by a call of `cmd`, at the braced argument that held its key.
fn evidence(analysis: &Analysis, sources: &Sources, cmd: &str) -> Vec<Role> {
    let calls = sources.calls.get_or_init(|| calls(analysis));
    let named = calls.named.get(name_run(cmd)).into_iter().flatten();
    named.filter_map(|&i| held_role(&calls.texts, &calls.calls[i], cmd)).collect()
}

/// The role of the argument that held the key of `call`, if that is a call of `cmd`.
fn held_role(texts: &[String], Call { lines, key, kind }: &Call, cmd: &str) -> Option<Role> {
    let (arg, prefix, suffix) = lines.iter().find_map(|(text, line)| {
        call_arguments(&texts[*text][line.clone()], cmd)?.iter().enumerate().find_map(|(i, held)| {
            if let Some(prefix) = key.strip_suffix(held.as_str()).filter(|_| !held.is_empty()) {
                return Some((i, prefix.to_string(), String::new()));
            }
            // TeX adds the `.tex` of `\input` itself (tex.web § 530): the argument is the whole name
            if matches!(kind, RoleKind::Load(_)) && key.strip_suffix(".tex") == Some(held.as_str()) {
                return Some((i, String::new(), String::new()));
            }
            // A load per item of a list (`\usetikzlibrary{calc,arrows}`), its
            // name the item between a fixed prefix and suffix.
            let item = held.split(',').map(str::trim).filter(|t| !t.is_empty()).find(|t| key.contains(*t))?;
            let (prefix, suffix) = key.rsplit_once(item)?;
            (matches!(kind, RoleKind::Load(_)) && !(prefix.is_empty() && matches!(suffix, "" | ".tex")))
                .then(|| (i, prefix.to_string(), suffix.to_string()))
        })
    })?;
    Some(Role { arg, kind: *kind, prefix, suffix })
}

/// The braced arguments of a call of `cmd` that `line` starts with; `None`
/// where it starts with none.
fn call_arguments(line: &str, cmd: &str) -> Option<Vec<String>> {
    let rest = line.strip_prefix('\\')?.strip_prefix(cmd)?;
    if rest.starts_with(|c: char| c.is_ascii_alphabetic() || c == '@') {
        return None;
    }
    Some(braced_groups(rest.trim_start_matches('*')))
}

/// The `{…}` groups at the start of `text`, `[…]` ones skipped.
pub fn braced_groups(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = text.trim_start();
    while let Some(open) = rest.chars().next().filter(|c| matches!(c, '{' | '[')) {
        let close = if open == '{' { '}' } else { ']' };
        let mut depth = 0;
        let end = rest.char_indices().find_map(|(i, c)| {
            depth += i32::from(c == open) - i32::from(c == close);
            (c == close && depth == 0).then_some(i)
        });
        let Some(end) = end else { break };
        if open == '{' {
            out.push(rest[1..end].trim().to_string());
        }
        rest = rest[end + 1..].trim_start();
    }
    out
}

/// The body of the project's own definition of `cmd`, if it has one.
fn project_body(analysis: &Analysis, sources: &Sources, cmd: &str) -> Option<std::rc::Rc<[Token]>> {
    let bodies = sources.bodies.get_or_init(|| {
        let defs = analysis.facts.defs.iter().enumerate();
        defs.filter(|(_, d)| d.mac.is_some() && analysis.project_file(d.span.file)).map(|(i, d)| (d.name, i)).collect()
    });
    let at = bodies.get(&analysis.interner.lookup(cmd)?)?;
    Some(analysis.facts.defs[*at].mac.as_ref()?.replacement_text.rc())
}

/// The roles a body gives its parameters: `#i` in a braced argument of a
/// command with a role there, after literal characters or not.
fn flow(analysis: &Analysis, sources: &Sources, body: &[Token], depth: usize) -> Vec<Role> {
    let mut out = Vec::new();
    for (at, t) in body.iter().enumerate() {
        let Tok::Cs(sym) = t.tok else { continue };
        let callee = analysis.interner.name(sym);
        let groups = body_groups(&body[at + 1..]);
        if groups.iter().all(|g| param_after(analysis, g).is_none()) {
            continue;
        }
        let known = roles_at(analysis, sources, callee, depth + 1);
        for (j, group) in groups.iter().enumerate() {
            let Some((i, prefix)) = param_after(analysis, group) else { continue };
            // A type is the whole argument's, not of what follows a prefix.
            let whole = |r: &&Role| !matches!(r.kind, RoleKind::Type(_)) || prefix.is_empty() && r.prefix.is_empty();
            for r in known.iter().filter(|r| r.arg == j).filter(whole) {
                out.push(Role {
                    arg: i,
                    kind: r.kind,
                    prefix: format!("{}{prefix}", r.prefix),
                    suffix: r.suffix.clone(),
                });
            }
        }
    }
    out
}

/// The types a body's own assignments and scanners give its parameters
/// (tex.web §§ 1224, 1057): `#i` after a register heading an assignment
/// is its value, after `\penalty`, `\kern` or `\hskip` a number, dimen or
/// glue; `#i` heading an assignment (after `\advance`, or with `\relax`
/// ending the value) names a register and the `#j` after it is a
/// quantity; `#i` in `\csname…\endcsname` is a name, and the `#j` after
/// such a name heading an assignment a quantity.
/// Also each register parameter with the parameter of its value.
fn assigned(analysis: &Analysis, body: &[Token]) -> (ParamTypes, Vec<(usize, usize)>) {
    use crate::engine::builtins::{Primitive as P, Typeset};
    let toks: Vec<&Token> =
        body.iter().filter(|t| !matches!(t.tok, Tok::Chr(_, Catcode::Space) | Tok::Chr('=', Catcode::Other))).collect();
    let prim = |k: usize| match toks.get(k)?.tok {
        Tok::Cs(s) => analysis.env.meaning(s).prim(),
        _ => None,
    };
    let starts = |k: usize| {
        k == 0
            || matches!(toks[k - 1].tok, Tok::Chr(_, Catcode::Begin | Catcode::End))
            || matches!(prim(k - 1), Some(P::Relax | P::Prefix(_) | P::Arith(_)))
    };
    let param = |k: usize| match toks.get(k)?.tok {
        Tok::Param(n) => Some(usize::from(n).saturating_sub(1)),
        _ => None,
    };
    let mut out = Vec::new();
    let mut pairs = Vec::new();
    let mut csname = None;
    for k in 0..toks.len() {
        match prim(k) {
            Some(P::Csname) => csname = Some(k),
            Some(P::Endcsname) => csname = None,
            _ => {}
        }
        let Some(i) = param(k) else { continue };
        if csname.is_some() {
            out.push((i, Ty::Name));
            continue;
        }
        let Some(before) = k.checked_sub(1) else { continue };
        // The operand before `#i`: a register, a parameter or a formed name.
        let head = match prim(before) {
            Some(P::Endcsname) => (0..before).rev().find(|&h| prim(h) == Some(P::Csname)),
            _ => Some(before),
        };
        let reg = match toks[before].tok {
            Tok::Cs(s) => Ty::of_meaning(&analysis.env.meaning(s)),
            _ => None,
        };
        let scans = prim(before).and_then(crate::engine::builtins::pdf_string_skip);
        let ty = match (prim(before), reg, param(before)) {
            _ if scans == Some(Typeset::Number) => Some(Ty::Number),
            _ if scans == Some(Typeset::Dimen) => Some(Ty::Dimen),
            _ if scans == Some(Typeset::Glue) => Some(Ty::Glue),
            _ if !head.is_some_and(starts) => None,
            (_, Some(Ty::Reg(kind)), _) => Some(Ty::Reg(kind).parent()).filter(|t| t.leq(Ty::Quantity)),
            // Text then text (`#1#2`) is an assignment only where `\advance`
            // heads it or `\relax` ends the value.
            _ if !(head.is_some_and(|h| h > 0 && matches!(prim(h - 1), Some(P::Arith(_))))
                || prim(k + 1) == Some(P::Relax)) =>
            {
                None
            }
            (_, _, Some(j)) if j != i => {
                out.push((j, Ty::Register));
                pairs.push((j, i));
                Some(Ty::Quantity)
            }
            (Some(P::Endcsname), ..) => Some(Ty::Quantity),
            _ => None,
        };
        out.extend(ty.map(|t| (i, t)));
    }
    let mut joined: Vec<(usize, Ty)> = Vec::new();
    for (i, t) in out {
        join_at(&mut joined, i, t);
    }
    (joined, pairs)
}

/// The braced groups that follow a command in a body, `[…]` ones skipped.
fn body_groups(tokens: &[Token]) -> Vec<&[Token]> {
    let mut out = Vec::new();
    let mut i = 0;
    while let Some(t) = tokens.get(i) {
        match t.tok {
            Tok::Chr(_, Catcode::Space) => i += 1,
            Tok::Chr('[', Catcode::Other) => {
                let Some(end) = tokens[i..].iter().position(|t| t.tok == Tok::Chr(']', Catcode::Other)) else { break };
                i += end + 1;
            }
            Tok::Chr(_, Catcode::Begin) => {
                let Some(end) = group_end(tokens, i + 1) else { break };
                out.push(&tokens[i + 1..end]);
                i = end + 1;
            }
            _ => break,
        }
    }
    out
}

/// A group that is literal characters and then one parameter `#i`: the
/// parameter (from 0) and the characters before it.
fn param_after(analysis: &Analysis, group: &[Token]) -> Option<(usize, String)> {
    let (last, before) = group.split_last()?;
    let Tok::Param(n) = last.tok else { return None };
    let prefix = crate::engine::tex::text_of(before, &analysis.interner);
    before.iter().all(|t| matches!(t.tok, Tok::Chr(..))).then(|| (usize::from(n).saturating_sub(1), prefix))
}

/// The conventions of the kernel and common packages, for a command whose
/// meaning is theirs: where its first braced argument is a key or a name.
fn seed(analysis: &Analysis, cmd: &str) -> Vec<Role> {
    use LoadKind as L;
    use OccKind as O;
    let first = |kind| vec![Role { arg: 0, kind, prefix: String::new(), suffix: String::new() }];
    match cmd {
        "documentclass" | "LoadClass" => first(RoleKind::Load(L::Class)),
        "usepackage" | "RequirePackage" => first(RoleKind::Load(L::Package)),
        "input" | "subfile" => first(RoleKind::Load(L::Input)),
        "include" | "includeonly" => first(RoleKind::Load(L::Include)),
        "begin" => first(RoleKind::Occ(O::BeginEnvironment)),
        "end" => first(RoleKind::Occ(O::EndEnvironment)),
        "includegraphics" => first(RoleKind::Occ(O::Graphics)),
        "label" => first(RoleKind::Occ(O::Label)),
        "crefrange" | "Crefrange" => (0..2)
            .map(|arg| Role { arg, kind: RoleKind::Occ(O::Ref), prefix: String::new(), suffix: String::new() })
            .collect(),
        "ref" | "eqref" | "pageref" | "autoref" | "nameref" | "cref" | "Cref" | "cpageref" | "Cpageref" | "vref"
        | "Vref" | "labelcref" | "subref" => first(RoleKind::Occ(O::Ref)),
        "cite" | "nocite" => first(RoleKind::Occ(O::Cite)),
        // a command no file defined: its name is all there is. A defined one is probed (`\citestyle` names no entry)
        c if c.contains("cite") && !analysis.defined(c) => first(RoleKind::Occ(O::Cite)),
        // minted's lexer, which only Pygments reads
        "minted" | "mintinline" | "inputminted" | "newminted" | "newmint" | "newmintinline" | "newmintedfile" => {
            first(RoleKind::Type(Ty::Key(KeyKind::Language)))
        }
        _ => Vec::new(),
    }
}

/// What a macro's expansion gives where TeX reads a quantity, as far as its
/// body shows it: `\\the` or `\\number` of a register, a register or constant
/// it stands for, or a number or dimension written out.
pub fn yields(analysis: &Analysis, mac: &crate::engine::tex::MacroDef) -> Option<Ty> {
    use crate::engine::builtins::{Primitive as P, TextOf};
    let toks = &mac.replacement_text;
    let quantity = |k: RegKind| match k {
        k if k == RegKind::Count || k.is_constant() => Some(Ty::Number),
        RegKind::Dimen => Some(Ty::Dimen),
        RegKind::Skip => Some(Ty::Glue),
        RegKind::MuSkip => Some(Ty::MuGlue),
        _ => None,
    };
    let of = |t: Option<&crate::engine::tex::Token>| match Ty::of_meaning(&analysis.env.meaning(t?.cs()?))? {
        Ty::Number => Some(Ty::Number),
        Ty::Reg(k) => quantity(k),
        _ => None,
    };
    match toks.first()?.tok {
        Tok::Cs(sym) => match analysis.env.meaning(sym).prim() {
            Some(P::Text(TextOf::Number)) => Some(Ty::Number),
            Some(P::Text(TextOf::The)) => of(toks.get(1)),
            _ if toks.len() == 1 => of(toks.first()),
            _ => None,
        },
        _ => {
            let text = crate::engine::tex::detokenize(toks, &analysis.interner);
            let text = text.trim();
            match (text.parse::<i64>().is_ok(), crate::engine::value::parse_dimen(text).is_some()) {
                (true, _) => Some(Ty::Number),
                (_, true) => Some(Ty::Dimen),
                _ => None,
            }
        }
    }
}

/// Whether `cmd` reads a release date from the text after it: its arguments
/// flow, through calls reading past their body, to a macro splitting them at
/// slashes (`\@ifl@t@r` via `\@parse@version`). Found from the bodies alone.
pub fn takes_release(analysis: &Analysis, cmd: &str) -> bool {
    let Some(sym) = analysis.interner.lookup(cmd) else { return false };
    let bodies = Bodies(analysis);
    // where the document writes it, any of its bodies may read the call
    bodies.all(sym).iter().any(|m| !body_date_slots(&bodies, m, DATE_DEPTH, &mut Default::default()).is_empty())
}

/// The macros as the preamble sees them: the format's meaning where it has
/// one, since the run replaces what only the preamble may use
/// (`\@onlypreamble`) with an error, else the run's.
struct Bodies<'a>(&'a Analysis);

impl Bodies<'_> {
    fn get(&self, sym: Sym) -> Option<Rc<MacroDef>> {
        let kernel = self.0.kernel.as_ref().and_then(|k| k.meaning(sym).as_macro().cloned());
        kernel.or_else(|| self.0.env.meaning(sym).as_macro().cloned())
    }

    /// Every body the run gave `sym` besides: `\documentclass` lets
    /// `\usepackage` be `\RequirePackage` for the preamble alone.
    fn all(&self, sym: Sym) -> Vec<Rc<MacroDef>> {
        let mut out: Vec<Rc<MacroDef>> = Vec::new();
        let defs = self.0.defs_of(sym);
        let made = defs.iter().filter_map(|&i| self.0.facts.defs[i].mac.clone());
        for m in self.get(sym).into_iter().chain(made) {
            if !out.iter().any(|o| Rc::ptr_eq(o, &m)) {
                out.push(m);
            }
        }
        out
    }

    fn is(&self, t: &Token, p: crate::engine::builtins::Primitive) -> bool {
        matches!(t.tok, Tok::Cs(s) if self.0.env.meaning(s).prim() == Some(p))
    }
}

/// The date slots found per macro, with the depth left when found.
type Known = crate::fixed::HashMap<Sym, (usize, Vec<usize>)>;

/// How deep [`date_slots`] follows a body's calls.
const DATE_DEPTH: usize = 9;

/// The places among the arguments of `sym` its body reads as a date.
fn date_slots(bodies: &Bodies<'_>, sym: Sym, depth: usize, known: &mut Known) -> Vec<usize> {
    // a result found with less depth left may miss what this one finds
    if let Some((_, done)) = known.get(&sym).filter(|(d, _)| *d >= depth) {
        return done.clone();
    }
    let Some(mac) = bodies.get(sym) else { return Vec::new() };
    known.insert(sym, (depth, Vec::new()));
    let out = body_date_slots(bodies, &mac, depth, known);
    known.insert(sym, (depth, out.clone()));
    out
}

/// The places among the arguments of `mac` (counting those a tail call reads
/// past its own parameters) its body reads as a date: one a macro splits at
/// `/`, or one passed to a place that is itself such a date. A `\csname`
/// forms a name, so no date.
fn body_date_slots(bodies: &Bodies<'_>, mac: &MacroDef, depth: usize, known: &mut Known) -> Vec<usize> {
    use crate::engine::builtins::Primitive as P;
    if mac.parameter_text.items.iter().any(|i| matches!(i, ParamItem::Lit(Tok::Chr('/', _)))) {
        return vec![0];
    }
    let mut out: Vec<usize> = Vec::new();
    if depth == 0 {
        return out;
    }
    let toks: Vec<&Token> =
        mac.replacement_text.iter().filter(|t| !matches!(t.tok, Tok::Chr(_, Catcode::Space))).collect();
    let param = |t: &&Token| match t.tok {
        Tok::Param(n) => Some(usize::from(n).saturating_sub(1)),
        _ => None,
    };
    for (k, t) in toks.iter().enumerate() {
        let Tok::Cs(c) = t.tok else { continue };
        let slots = date_slots(bodies, c, depth - 1, known);
        let Some(&last) = slots.iter().max() else { continue };
        if let Some(callee) = bodies.get(c) {
            let (args, _) = call_args(bodies, &toks[k + 1..], &callee, last + 1);
            for arg in slots.iter().filter_map(|&p| args.get(p)) {
                if !arg.iter().any(|t| bodies.is(t, P::Csname)) {
                    out.extend(arg.iter().filter_map(param));
                }
            }
        }
    }
    // a call that ends the body reads the rest of its arguments from after this macro's own
    let arity = usize::from(mac.arity());
    let branch = toks.last().is_some_and(|t| bodies.is(t, P::Fi));
    for (c, supplied) in tails(bodies, &toks, branch) {
        let slots = date_slots(bodies, c, depth - 1, known);
        out.extend(slots.into_iter().filter(|q| *q >= supplied).map(|q| arity + q - supplied));
    }
    out.sort_unstable();
    out.dedup();
    out
}

/// The calls in `toks` that read on past its end, each with how many
/// arguments `toks` gives it: the last call, and the calls that end the
/// arguments it is handed (`\@ifnextchar[{\a#1}{\a#1[]}` continues in
/// `\a`). With `branch`, a call that ends a conditional's arm counts too.
fn tails(bodies: &Bodies<'_>, toks: &[&Token], branch: bool) -> Vec<(Sym, usize)> {
    use crate::engine::builtins::Primitive as P;
    let mut out = Vec::new();
    let mut depth = 0i32;
    for (k, t) in toks.iter().enumerate() {
        match t.tok {
            Tok::Chr(_, Catcode::Begin) => depth += 1,
            Tok::Chr(_, Catcode::End) => depth -= 1,
            Tok::Cs(c) if depth == 0 => {
                let rest = &toks[k + 1..];
                if let Some(callee) = bodies.get(c) {
                    let (args, end) = call_args(bodies, rest, &callee, usize::from(callee.arity()));
                    let ends_arm = rest.get(end).is_some_and(|t| bodies.is(t, P::Else) || bodies.is(t, P::Fi));
                    if end == rest.len() || branch && ends_arm {
                        out.push((c, args.len()));
                        for arg in args.iter().filter(|a| !a.is_empty()) {
                            out.extend(tails(bodies, arg, false));
                        }
                    }
                }
            }
            _ => {}
        }
    }
    out
}

/// The first `n` arguments written after a call of `callee`, and where they
/// end, matched against its parameter text (tex.web § 392): a delimited one
/// runs to its delimiter, an undelimited one past the parameters is a group
/// without its braces, a `\csname…\endcsname` or a single token. Fewer than
/// `n` where the text ends first: the call reads on past it.
fn call_args<'a>(bodies: &Bodies<'_>, toks: &[&'a Token], callee: &MacroDef, n: usize) -> (Vec<Vec<&'a Token>>, usize) {
    use crate::engine::builtins::Primitive as P;
    let items = &callee.parameter_text.items;
    let mut out = Vec::new();
    let mut i = 0;
    let mut j = 0;
    // one balanced item from `i`: a group, a `\csname…\endcsname` or a token
    let item = |i: usize| -> usize {
        let mut e = i;
        let mut depth = 0i32;
        let csname = bodies.is(toks[i], P::Csname);
        while let Some(t) = toks.get(e) {
            e += 1;
            match t.tok {
                Tok::Chr(_, Catcode::Begin) => depth += 1,
                Tok::Chr(_, Catcode::End) => depth -= 1,
                _ if csname && bodies.is(t, P::Endcsname) => break,
                _ => {}
            }
            if depth <= 0 && !csname {
                break;
            }
        }
        e
    };
    let unbrace =
        |i: usize, e: usize| match e >= i + 2 && matches!(toks[i].tok, Tok::Chr(_, Catcode::Begin)) && item(i) == e {
            true => toks[i + 1..e - 1].to_vec(),
            false => toks[i..e].to_vec(),
        };
    while out.len() < n && i < toks.len() {
        match items.get(j) {
            Some(ParamItem::Lit(lit)) => {
                if toks[i].tok != *lit {
                    break;
                }
                i += 1;
                j += 1;
            }
            Some(ParamItem::Param(..)) => {
                let delim: Vec<&Tok> = items[j + 1..]
                    .iter()
                    .map_while(|d| match d {
                        ParamItem::Lit(t) => Some(t),
                        ParamItem::Param(..) => None,
                    })
                    .collect();
                j += 1 + delim.len();
                if delim.is_empty() {
                    let e = item(i);
                    out.push(unbrace(i, e));
                    i = e;
                    continue;
                }
                let mut e = i;
                while e < toks.len() && !toks[e..].iter().map(|t| &t.tok).take(delim.len()).eq(delim.iter().copied()) {
                    e = item(e);
                }
                if e >= toks.len() {
                    return (out, toks.len());
                }
                out.push(unbrace(i, e));
                i = e + delim.len();
            }
            None => {
                let e = item(i);
                out.push(unbrace(i, e));
                i = e;
            }
        }
    }
    (out, i)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Intuition: what a command's arguments are is found by its name, not by a look through the whole run: a
    /// completion list asks it of 300 names, each several times. Bug pinned: each asked name read every definition,
    /// every typed token and every call of the run. The look by name says what the look through all says, for each name
    /// the run knows, names with characters that are no letters too.
    #[test]
    fn a_name_finds_what_a_look_through_the_run_finds() {
        let dir = std::env::temp_dir().join(format!("satex-roles-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for file in ["one.tex", "two.tex"] {
            std::fs::write(dir.join(file), "\\relax\n").unwrap();
        }
        let source = "\\catcode`\\{=1 \\catcode`\\}=2 \\catcode`\\#=6 \\catcode`\\_=11 \\def\\take#1{\\input{#1}}\\def\\take_two#1#2{\\count1=#2 \\input{#1}}\\def\\taker#1{#1}\n\
            \\take{one}\n\\take_two{two}{12}\n\\input{one}\n\\taker{x}\n\\def\\taker#1{\\take{#1}}\n\\taker{two}\n";
        let mut cfg = crate::project::config::Config::default();
        (cfg.load.format, cfg.record_arguments) = (false, true);
        let main = dir.join("main.tex");
        // a call's arguments are read off its file
        std::fs::write(&main, source).unwrap();
        let analysis = crate::analysis::machine::Machine::analyze(source, Some(&main), &cfg);
        let sources = sources(&analysis);
        let seen = sources.calls.get_or_init(|| calls(&analysis));
        let (mut found, mut looked) = (0, 0);
        for i in 0..analysis.interner.len() as u32 {
            let name = analysis.interner.name(crate::engine::tex::Sym(i));
            let through: Vec<Role> = seen.calls.iter().filter_map(|c| held_role(&seen.texts, c, name)).collect();
            assert_eq!(evidence(&analysis, sources, name), through, "\\{name}");
            let mut defs = analysis.facts.defs.iter().rev();
            let body = defs.find(|d| {
                analysis.interner.name(d.name) == name && analysis.project_file(d.span.file) && d.mac.is_some()
            });
            let body = body.and_then(|d| Some(d.mac.as_ref()?.replacement_text.rc()));
            assert_eq!(format!("{:?}", project_body(&analysis, sources, name)), format!("{body:?}"), "\\{name}");
            found += through.len();
            // the source's own `\\catcode` calls only set up the characters INITEX has not
            if name != "catcode" {
                looked += seen.named.get(name_run(name)).map_or(0, Vec::len);
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
        assert!(found >= 3, "the calls are seen: {found}");
        assert!(looked <= 2 * found, "{looked} calls looked at for {found}");
        assert!(roles(&analysis, "taker").iter().any(|r| r.arg == 0 && matches!(r.kind, RoleKind::Load(_))));
    }
}
