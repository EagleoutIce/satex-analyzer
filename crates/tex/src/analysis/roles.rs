//! What a command's arguments are: the label, key, file or [`Ty`] each one
//! holds. Completion and signatures ask this. Three sources, in order:
//! - the run's evidence: the calls that made an occurrence or a load, and
//!   the scanned tokens, matched to the braced argument holding their key;
//! - the flow through the project's macro bodies: an argument handed on,
//!   behind a literal prefix or not, to a role-bearing argument has it too;
//! - a seed of kernel and package conventions, for commands the project
//!   does not redefine.

use crate::engine::tex::RegKind;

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
pub const FILE_KINDS: [(FileKind, &str, &str, &str); 10] = [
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
    pub fn row(self) -> (&'static str, &'static str, &'static str) {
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

/// The environment a `\begin` at `cmd` (a slice of `text`) opens.
pub fn environment<'a>(text: &'a str, cmd: &str) -> Option<&'a str> {
    let end = (cmd.as_ptr() as usize).checked_sub(text.as_ptr() as usize)? + cmd.len();
    (cmd == "begin").then(|| text.get(end..)?.trim_start().strip_prefix('{')?.split_once('}').map(|(e, _)| e.trim()))?
}
