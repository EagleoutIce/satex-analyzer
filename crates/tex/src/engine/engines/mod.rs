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
            #[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Deserialize, serde::Serialize)]
            #[serde(rename_all = "lowercase", remote = "Self")]
            pub enum Engine {
                $($variant => $name),*
            }
        }

        pub const DEFS: &[&EngineDef] = &[$(&$def),*];

        impl Engine {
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

#[derive(PartialEq, Eq, Debug)]
pub struct Manual {
    pub title: &'static str,
    pub texdoc: &'static str,
    pub anchors: bool,
}

impl Manual {
    pub const fn new(title: &'static str, texdoc: &'static str) -> Manual {
        Manual { title, texdoc, anchors: false }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Checked {
    Range { start: i64, lo: i64, hi: i64, bad: Option<i64> },
    FixedMode(i64),
    MathCode,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MathUse {
    Only,
    Never,
}

#[derive(Clone, Copy, Debug)]
pub struct Entry {
    pub name: &'static str,
    pub means: Primitive,
    pub about: &'static str,
    pub alias: Option<&'static str>,
    /// Where INITEX starts the parameter, if not at zero. Measured with `\showthe`.
    pub start: Option<i64>,
    pub checked: Option<Checked>,
    pub pdf: bool,
    pub math: Option<MathUse>,
    pub declared: &'static Location<'static>,
}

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

pub struct Taken {
    pub from: &'static EngineDef,
    pub names: &'static [&'static str],
    pub manual: Option<&'static Manual>,
}

pub const fn take(from: &'static EngineDef, names: &'static [&'static str]) -> Taken {
    Taken { from, names, manual: None }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MathCodes {
    Tex,
    Xetex,
    Luatex,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Prints {
    Bytes,
    Unicode,
    All,
}

pub struct ReleaseMacros {
    pub version: &'static str,
    pub revision: &'static str,
    pub banner: &'static str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fonts {
    Tfm,
    System,
    Luaotfload,
}

pub struct Dump {
    pub ini: &'static str,
    pub format: &'static str,
}

pub struct Latexmk {
    pub command: &'static str,
    pub flag: &'static str,
}

pub struct Assumed {
    pub version: i64,
    pub revision: &'static str,
    pub banner: Option<&'static str>,
    pub development: Option<i64>,
}

pub struct Lua {
    pub jit: bool,
    pub harfbuzz: bool,
    pub sets: &'static [(&'static str, &'static str)],
}

pub struct Format {
    pub program: &'static str,
    pub latex_ini: Option<&'static str>,
    pub plain_ini: Option<&'static str>,
    pub picks_build: bool,
    pub bundle: &'static str,
    pub dump: Dump,
    pub latexmk: Latexmk,
}

pub struct Release {
    pub macros: Option<ReleaseMacros>,
    pub assumed: Assumed,
}

pub struct Pdf {
    pub marks_spaces: bool,
    pub microtype: Option<[&'static str; 2]>,
}

/// What other code asks of an engine. A declaration takes its base's and overrides what differs.
pub struct Props {
    pub dvi: bool,
    pub encoding: Encoding,
    pub prints: Prints,
    pub math_codes: MathCodes,
    pub fonts: Fonts,
    pub japanese: bool,
    pub latex_choice: bool,
    pub lua: Option<Lua>,
    pub format: Format,
    pub release: Release,
    pub pdf: Pdf,
}

impl Props {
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
        release: Release {
            macros: None,
            assumed: Assumed { version: 0, revision: "", banner: None, development: None },
        },
        pdf: Pdf { marks_spaces: false, microtype: None },
    };
}

pub struct Program {
    pub name: &'static str,
    pub format: Kernel,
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
    pub title: &'static str,
    pub programs: &'static [Program],
    pub includes: &'static [&'static EngineDef],
    pub primitives: &'static [Entry],
    pub takes: &'static [Taken],
    pub lacks: &'static [&'static str],
    pub manual: Option<&'static Manual>,
    pub keeps_manual: bool,
    pub build_of: Option<Engine>,
    pub props: Props,
}

impl EngineDef {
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

#[derive(Clone, Copy)]
pub struct Row {
    pub entry: Entry,
    manual: Option<&'static Manual>,
    kept: bool,
}

pub type Table = BTreeMap<&'static str, Row>;

impl EngineDef {
    pub fn includes(&self, other: &EngineDef) -> bool {
        self.name == other.name || self.includes.iter().any(|i| i.includes(other))
    }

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

    pub fn manual(&self) -> Option<&'static Manual> {
        self.manual.or_else(|| self.includes.iter().find_map(|i| i.manual()))
    }

    pub fn manual_of(&self, table: &Table, name: &str) -> Option<&'static Manual> {
        table.get(name).and_then(|r| r.manual).or_else(|| self.manual())
    }
}

impl Engine {
    pub fn table(self) -> &'static Table {
        static TABLES: [OnceLock<Table>; DEFS.len()] = [const { OnceLock::new() }; DEFS.len()];
        TABLES[self as usize].get_or_init(|| self.def().table())
    }

    /// Asked of every command, so the names are not looked up first.
    pub fn pdf_means(self, p: Primitive) -> bool {
        static MEANS: [OnceLock<HashSet<Primitive>>; DEFS.len()] = [const { OnceLock::new() }; DEFS.len()];
        let all = || self.table().values().filter(|r| r.entry.pdf).map(|r| r.entry.means).collect();
        MEANS[self as usize].get_or_init(all).contains(&p)
    }

    pub fn entry(self, name: &str) -> Option<&'static Entry> {
        self.table().get(name).map(|r| &r.entry)
    }

    pub fn props(self) -> &'static Props {
        &self.def().props
    }

    pub fn includes(self, other: &EngineDef) -> bool {
        self.def().includes(other)
    }
}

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

pub fn primitives_json() -> serde_json::Value {
    let row = |entry: &Entry| serde_json::json!({ "file": entry.declared.file(), "line": entry.declared.line(), "about": entry.about });
    entries_of_any()
        .iter()
        .map(|(name, entry)| (name.to_string(), row(entry)))
        .collect::<serde_json::Map<_, _>>()
        .into()
}

impl Engine {
    pub fn program_named(name: &str) -> Option<&'static Program> {
        DEFS.iter().flat_map(|def| def.programs).find(|program| program.name == name)
    }

    pub fn latex_choices() -> impl Iterator<Item = Engine> {
        Engine::ALL.iter().copied().filter(|e| e.props().latex_choice)
    }
}

const PROGRAM_COUNT: usize = {
    let (mut count, mut i) = (0, 0);
    while i < DEFS.len() {
        count += DEFS[i].programs.len();
        i += 1;
    }
    count
};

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
