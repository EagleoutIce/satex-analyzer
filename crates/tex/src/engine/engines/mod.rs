//! The engines, one [`EngineDef`] per file: the programs that start it, the engines it includes, the
//! primitives it adds, those it takes from another, its manual and its properties ([`Props`]). Whose a
//! primitive is, where it is documented and whether an engine has it follow from that.
//!
//! A new engine is one file with its declaration and one line in [`engines!`]:
//!
//! ```ignore
//! // engines/mytex.rs
//! pub const MYTEX: EngineDef = EngineDef {
//!     name: "mytex",
//!     programs: &[program("mylatex", Kernel::Latex)],
//!     includes: &[&ETEX],
//!     primitives: &[primitive("myprimitive", P::Relax, "Does nothing.")],
//!     manual: Some(&Manual::new("The MyTeX manual", "mytex")),
//!     props: Props { format: Format { program: "mylatex", ..ETEX.props.format }, ..ETEX.props },
//!     ..EngineDef::EMPTY
//! };
//! // engines/mod.rs, in `engines!`
//!     MyTeX "mytex" => MYTEX,
//! ```

use std::collections::BTreeMap;
use std::panic::Location;
use std::sync::OnceLock;

use crate::engine::Kernel;
use crate::engine::builtins::Primitive;
use crate::fixed::HashSet;
use crate::text::Encoding;

mod eptex;
mod etex;
mod euptex;
mod luatex;
mod pdftex;
mod ptex;
mod tex;
mod uptex;
mod xetex;

pub use eptex::EPTEX;
pub use etex::ETEX;
pub use euptex::EUPTEX;
pub use luatex::{LUAHBTEX, LUAJITHBTEX, LUAJITTEX, LUATEX};
pub use pdftex::PDFTEX;
pub use ptex::PTEX;
pub use tex::TEX;
pub use uptex::UPTEX;
pub use xetex::XETEX;

macro_rules! engines {
    ($($variant:ident $name:literal => $def:ident),* $(,)?) => {
        named_enum! {
            /// Which TeX engine runs. Its [`Engine::family`] is whose primitives the run assumes
            /// ([`crate::plugins::Plugins::engine`]), and the engine itself is the program that answers for its release
            /// ([`crate::plugins::Plugins::binary`]). LuaTeX is built with HarfBuzz or LuaJIT too. pTeX typesets Japanese,
            /// upTeX all of Unicode, both also with ε-TeX's extensions (ptex-guide-en.pdf § 3).
            #[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Deserialize, serde::Serialize)]
            #[serde(rename_all = "lowercase", remote = "Self")]
            pub enum Engine {
                $($variant => $name),*
            }
        }

        /// Every engine's declaration, in [`Engine::ALL`]'s order.
        pub const DEFS: &[&EngineDef] = &[$(&$def),*];

        impl Engine {
            /// The engine where nothing names one, as latexmk has it.
            pub const DEFAULT: Engine = Engine::PdfTeX;

            pub fn def(self) -> &'static EngineDef {
                match self {
                    $(Engine::$variant => &$def),*
                }
            }
        }
    };
}

engines! {
    Tex "tex" => TEX,
    PdfTeX "pdftex" => PDFTEX,
    LuaTeX "luatex" => LUATEX,
    XeTeX "xetex" => XETEX,
    LuaHBTeX "luahbtex" => LUAHBTEX,
    LuaJitTeX "luajittex" => LUAJITTEX,
    LuaJitHBTeX "luajithbtex" => LUAJITHBTEX,
    PTeX "ptex" => PTEX,
    EPTeX "eptex" => EPTEX,
    UpTeX "uptex" => UPTEX,
    EUpTeX "euptex" => EUPTEX,
}

/// A manual that documents primitives.
#[derive(PartialEq, Eq, Debug)]
pub struct Manual {
    pub title: &'static str,
    /// The name `texdoc` opens it under.
    pub texdoc: &'static str,
    /// It has a page with an anchor for every primitive, so links do not go through `texdoc`.
    pub anchors: bool,
}

impl Manual {
    pub const fn new(title: &'static str, texdoc: &'static str) -> Manual {
        Manual { title, texdoc, anchors: false }
    }
}

/// What an engine checks of a parameter's assigned value ([`crate::engine::builtins::limit`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Checked {
    /// Takes `lo..=hi`, see [`crate::engine::builtins::Limit::Range`].
    Range { start: i64, lo: i64, hi: i64, bad: Option<i64> },
    /// Read-only as this value where the release's math modes cannot be assigned.
    FixedMode(i64),
    /// A packed math code.
    MathCode,
}

/// Where the main loop takes a command: tex.web § 1046.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MathUse {
    Only,
    Never,
}

/// One primitive of an engine. Its signature and category follow from its meaning
/// ([`crate::engine::builtins::takes`], [`crate::engine::builtins::category`]).
#[derive(Clone, Copy, Debug)]
pub struct Entry {
    pub name: &'static str,
    pub means: Primitive,
    /// One line: what it does.
    pub about: &'static str,
    /// The primitive this is a second spelling of; `\meaning` shows that one's name.
    pub alias: Option<&'static str>,
    /// Where INITEX starts the parameter, if not at zero. Measured with `\showthe`.
    pub start: Option<i64>,
    pub checked: Option<Checked>,
    /// Writes into a PDF, so the engine refuses it while the output is DVI.
    pub pdf: bool,
    pub math: Option<MathUse>,
    /// The line of the engine's file that declares it.
    pub declared: &'static Location<'static>,
}

/// A primitive's entry.
#[track_caller]
pub const fn primitive(name: &'static str, means: Primitive, about: &'static str) -> Entry {
    Entry {
        name,
        means,
        about,
        alias: None,
        start: None,
        checked: None,
        pdf: false,
        math: None,
        declared: Location::caller(),
    }
}

impl Entry {
    pub const fn alias(mut self, of: &'static str) -> Entry {
        self.alias = Some(of);
        self
    }
    pub const fn start(mut self, value: i64) -> Entry {
        self.start = Some(value);
        self
    }
    pub const fn range(mut self, start: i64, lo: i64, hi: i64, bad: Option<i64>) -> Entry {
        self.checked = Some(Checked::Range { start, lo, hi, bad });
        self
    }
    pub const fn fixed_mode(mut self, reads: i64) -> Entry {
        self.checked = Some(Checked::FixedMode(reads));
        self
    }
    pub const fn math_code(mut self) -> Entry {
        self.checked = Some(Checked::MathCode);
        self
    }
    pub const fn pdf(mut self) -> Entry {
        self.pdf = true;
        self
    }
    pub const fn math_only(mut self) -> Entry {
        self.math = Some(MathUse::Only);
        self
    }
    pub const fn not_in_math(mut self) -> Entry {
        self.math = Some(MathUse::Never);
        self
    }
}

/// Primitives an engine took over from another, by name.
pub struct Taken {
    pub from: &'static EngineDef,
    pub names: &'static [&'static str],
    /// The manual that says so, where it is not the taking engine's own.
    pub manual: Option<&'static Manual>,
}

pub const fn take(from: &'static EngineDef, names: &'static [&'static str]) -> Taken {
    Taken { from, names, manual: None }
}

/// How an engine packs a math code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MathCodes {
    /// TeX82's fifteen bits (tex.web § 1232).
    Tex,
    /// 21-bit characters, with an active marker of its own (XeTeX reference, "Math").
    Xetex,
    /// 21-bit characters, recomposed from their fields (LuaTeX manual, "Math").
    Luatex,
}

/// What an engine prints of a character as it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Prints {
    /// ASCII without a format, every byte with one.
    Bytes,
    /// Every Unicode character XeTeX can print.
    Unicode,
    All,
}

/// The macros an INITEX run states the engine's release with.
pub struct ReleaseMacros {
    pub version: &'static str,
    pub revision: &'static str,
    /// Further text, empty for none.
    pub banner: &'static str,
}

/// Where `\font` finds a font by its name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fonts {
    /// TFM files only (tex.web § 563).
    Tfm,
    /// Installed fonts too (xetex.web `load_native_font`).
    System,
    /// What luaotfload's `define_font` callback reads.
    Luaotfload,
}

/// How a format with a preamble is dumped: the `ini` program and the format it starts from.
pub struct Dump {
    pub ini: &'static str,
    pub format: &'static str,
}

/// latexmk's command variable for the engine and the option that selects it (latexmk(1)).
pub struct Latexmk {
    pub command: &'static str,
    pub flag: &'static str,
}

/// The release assumed where no engine can be asked: a browser, a machine without TeX.
pub struct Assumed {
    pub version: i64,
    pub revision: &'static str,
    /// Further release text, as pTeX has it.
    pub banner: Option<&'static str>,
}

/// The Lua built into an engine.
pub struct Lua {
    /// It is LuaJIT's, of Lua 5.1.
    pub jit: bool,
    /// With HarfBuzz, as `luaharfbuzz`.
    pub harfbuzz: bool,
    /// The sets `tex.extraprimitives` lists these in, where that is not the engine that declares them.
    pub sets: &'static [(&'static str, &'static str)],
}

/// The formats an engine starts from and dumps.
pub struct Format {
    /// The program that starts it with the LaTeX format.
    pub program: &'static str,
    /// The `.ini` files TeX Live's `fmtutil.cnf` makes the LaTeX and plain formats from.
    pub latex_ini: Option<&'static str>,
    pub plain_ini: Option<&'static str>,
    /// The installation's `fmtutil.cnf` says which build of the engine its program starts.
    pub picks_build: bool,
    /// The format bundle the playground runs it on.
    pub bundle: &'static str,
    pub dump: Dump,
    pub latexmk: Latexmk,
}

/// An engine's version: how a real one states it, and what is assumed without one.
pub struct Release {
    pub macros: Option<ReleaseMacros>,
    pub assumed: Assumed,
}

/// What an engine writes into its PDF.
pub struct Pdf {
    /// Interword spaces as characters, which tagging needs.
    pub marks_spaces: bool,
    /// The parameters that switch character protrusion and font expansion on.
    pub microtype: Option<[&'static str; 2]>,
}

/// What other code asks of an engine. A declaration takes its base's and overrides what differs.
pub struct Props {
    /// Writes DVI unless told otherwise.
    pub dvi: bool,
    pub encoding: Encoding,
    pub prints: Prints,
    pub math_codes: MathCodes,
    pub fonts: Fonts,
    /// Kanji tokens, JFM fonts and writing directions.
    pub japanese: bool,
    /// One a LaTeX document is commonly built with.
    pub latex_choice: bool,
    pub lua: Option<Lua>,
    pub format: Format,
    pub release: Release,
    pub pdf: Pdf,
}

impl Props {
    /// An eight-bit engine that adds nothing.
    pub const EMPTY: Props = Props {
        dvi: false,
        encoding: Encoding::Bytes,
        prints: Prints::Bytes,
        math_codes: MathCodes::Tex,
        fonts: Fonts::Tfm,
        japanese: false,
        latex_choice: false,
        lua: None,
        format: Format {
            program: "",
            latex_ini: None,
            plain_ini: None,
            picks_build: false,
            bundle: "",
            dump: Dump { ini: "", format: "" },
            latexmk: Latexmk { command: "", flag: "" },
        },
        release: Release { macros: None, assumed: Assumed { version: 0, revision: "", banner: None } },
        pdf: Pdf { marks_spaces: false, microtype: None },
    };
}

/// A program that drives an engine.
pub struct Program {
    pub name: &'static str,
    /// The format it starts with.
    pub format: Kernel,
    /// Writes DVI rather than PDF.
    pub dvi: bool,
}

pub const fn program(name: &'static str, format: Kernel) -> Program {
    Program { name, format, dvi: false }
}

impl Program {
    pub const fn dvi(mut self) -> Program {
        self.dvi = true;
        self
    }
}

pub struct EngineDef {
    pub name: &'static str,
    /// As its banner and messages spell it.
    pub title: &'static str,
    pub programs: &'static [Program],
    /// The engines it is made of: all their primitives are its own.
    pub includes: &'static [&'static EngineDef],
    pub primitives: &'static [Entry],
    pub takes: &'static [Taken],
    /// Included primitives it does not have.
    pub lacks: &'static [&'static str],
    /// `None`: its first include's.
    pub manual: Option<&'static Manual>,
    /// The included engines' primitives stay documented by their own manual, also where another takes them.
    pub keeps_manual: bool,
    /// The engine this is another build of, with the same primitives.
    pub build_of: Option<Engine>,
    pub props: Props,
}

impl EngineDef {
    /// What a declaration leaves out.
    pub const EMPTY: EngineDef = EngineDef {
        name: "",
        title: "",
        programs: &[],
        includes: &[],
        primitives: &[],
        takes: &[],
        lacks: &[],
        manual: None,
        keeps_manual: false,
        build_of: None,
        props: Props::EMPTY,
    };
}

/// One primitive as an engine has it.
#[derive(Clone, Copy)]
pub struct Row {
    pub entry: Entry,
    /// `None`: the manual of the engine that has it.
    manual: Option<&'static Manual>,
    /// Another engine that takes it keeps that manual.
    kept: bool,
}

/// An engine's primitives by name, in the names' order.
pub type Table = BTreeMap<&'static str, Row>;

impl EngineDef {
    /// Whether this is `other` or made of it.
    pub fn includes(&self, other: &EngineDef) -> bool {
        self.name == other.name || self.includes.iter().any(|i| i.includes(other))
    }

    /// Every primitive: the included ones, then those taken, then its own, without what it lacks.
    pub fn table(&self) -> Table {
        let mut table = Table::default();
        for included in self.includes {
            table.extend(included.table());
        }
        for taken in self.takes {
            let from = taken.from.table();
            for &name in taken.names {
                let Some((name, row)) = from.get_key_value(name) else {
                    crate::invariant!(false, "{} takes {name}, which {} lacks", self.name, taken.from.name);
                    continue;
                };
                let manual = if row.kept { row.manual } else { taken.manual };
                let entry = Entry { pdf: false, ..row.entry };
                table.insert(*name, Row { entry, manual, kept: row.kept });
            }
        }
        let own_manual = self.manual.filter(|_| self.keeps_manual);
        let mut own = HashSet::default();
        for &entry in self.primitives {
            crate::invariant!(own.insert(entry.name), "{} is declared twice by {}", entry.name, self.name);
            // a primitive of Knuth's or ε-TeX's that this engine changes is still theirs to document
            let (manual, kept) = match table.get(entry.name) {
                Some(row) if row.kept => (row.manual, true),
                _ => (own_manual, self.keeps_manual),
            };
            table.insert(entry.name, Row { entry, manual, kept });
        }
        for name in self.lacks {
            table.remove(name);
        }
        table
    }

    /// Its own manual, or the first one of what it includes.
    pub fn manual(&self) -> Option<&'static Manual> {
        self.manual.or_else(|| self.includes.iter().find_map(|i| i.manual()))
    }

    /// The manual that documents the primitive `name` of `table`, which is this engine's.
    pub fn manual_of(&self, table: &Table, name: &str) -> Option<&'static Manual> {
        table.get(name).and_then(|r| r.manual).or_else(|| self.manual())
    }
}

impl Engine {
    /// [`EngineDef::table`], built once.
    pub fn table(self) -> &'static Table {
        static TABLES: [OnceLock<Table>; DEFS.len()] = [const { OnceLock::new() }; DEFS.len()];
        TABLES[self as usize].get_or_init(|| self.def().table())
    }

    pub fn entry(self, name: &str) -> Option<&'static Entry> {
        self.table().get(name).map(|r| &r.entry)
    }

    pub fn props(self) -> &'static Props {
        &self.def().props
    }

    /// Whether the engine is made of `other`.
    pub fn includes(self, other: &EngineDef) -> bool {
        self.def().includes(other)
    }
}

/// Every engine's primitives by name; where engines differ, the first one's in [`Engine::ALL`].
fn entries_of_any() -> &'static BTreeMap<&'static str, &'static Entry> {
    static ALL: OnceLock<BTreeMap<&'static str, &'static Entry>> = OnceLock::new();
    ALL.get_or_init(|| {
        let mut all = BTreeMap::new();
        for engine in Engine::ALL {
            for (name, row) in engine.table() {
                all.entry(*name).or_insert(&row.entry);
            }
        }
        all
    })
}

pub fn entry_of_any(name: &str) -> Option<&'static Entry> {
    entries_of_any().get(name).copied()
}

/// Every primitive with its description and declaring line, as the site's build reads them.
pub fn primitives_json() -> serde_json::Value {
    let row = |entry: &Entry| serde_json::json!({ "file": entry.declared.file(), "line": entry.declared.line(), "about": entry.about });
    entries_of_any()
        .iter()
        .map(|(name, entry)| (name.to_string(), row(entry)))
        .collect::<serde_json::Map<_, _>>()
        .into()
}

impl Engine {
    /// The declaration of the program `name`.
    pub fn program_named(name: &str) -> Option<&'static Program> {
        DEFS.iter().flat_map(|def| def.programs).find(|program| program.name == name)
    }

    /// The engines LaTeX documents are commonly built with.
    pub fn latex_choices() -> impl Iterator<Item = Engine> {
        Engine::ALL.iter().copied().filter(|e| e.props().latex_choice)
    }
}

/// How many programs drive any engine.
const PROGRAM_COUNT: usize = {
    let (mut count, mut i) = (0, 0);
    while i < DEFS.len() {
        count += DEFS[i].programs.len();
        i += 1;
    }
    count
};

/// The programs a magic comment or a build may name, with the engine each drives.
pub const PROGRAMS: [(&str, Engine); PROGRAM_COUNT] = {
    let mut all = [("", Engine::Tex); PROGRAM_COUNT];
    let (mut at, mut i) = (0, 0);
    while i < DEFS.len() {
        let mut k = 0;
        while k < DEFS[i].programs.len() {
            all[at] = (DEFS[i].programs[k].name, Engine::ALL[i]);
            at += 1;
            k += 1;
        }
        i += 1;
    }
    all
};

#[cfg(test)]
mod tests;
