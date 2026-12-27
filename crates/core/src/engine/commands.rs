//! Engine primitives beyond the interpreter's core: glue and token-list parameters,
//! `last_item` quantities, font tables, and typesetting, output and diagnostic commands.
//! Each reads exactly the operands the engine reads (tex.web parts 30 and 49, etex_man
//! § 3, the pdfTeX manual) and answers with the engine's value where typesetting does not decide it.

use crate::analysis::machine::{CondLimit, Machine, Unk, Whatsit};
use crate::caches::programs::Release;
use crate::engine::builtins::DefMode;
use crate::engine::builtins::{CodeTable, Cond, Convert, FontParam, LastItem, Primitive, Special, Syntax};
use crate::engine::env::GroupKind;
use crate::engine::exec::{Names, primitive_named};
use crate::engine::mode::group;
use crate::engine::source::{DEFAULT_ENCODING, Foreign};
use crate::engine::tex::{Body, Catcode, FROZEN, KeyKind, Meaning, RegKind, Span, Sym, Tok, Token};
use crate::engine::value::{Scaled, UNIT, Value};
use crate::project::config::Engine;
pub use satex_tex::engine::commands::*;
use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

/// The METAFONT files `name` can be made from: its own, else what the source `mktexmf` writes for a name
/// that ends in its size reads (the script's cases; `generate ecrm` of `ec` and `tc` reads `ecrm` too).
fn metafont_sources(name: &str) -> Vec<String> {
    let mut sources = vec![name.to_string()];
    let root = name.trim_end_matches(|c: char| c.is_ascii_digit());
    if root.len() < name.len() {
        let starts = |ps: &[&str]| ps.iter().any(|p| name.starts_with(p));
        let driver = if starts(&["cs", "lcsss", "icscsc", "icstt", "ilcsss"]) {
            "cscode"
        } else if starts(&["wn", "rx", "la", "lb", "lc", "ld", "lh", "ll"]) {
            "fikparm"
        } else if starts(&["gl", "gm", "go", "gr", "gs", "gt"]) {
            "cbgreek"
        } else {
            root
        };
        sources.extend([format!("b-{root}"), driver.to_string()]);
    }
    sources
}

/// Keeps font tables and other engine state out of the control-sequence namespace.
pub(crate) const ENGINE: char = '\u{4}';

/// `ENGINE` and `font`: the slot `\the\font` reads. A constant, so reading it per character formats nothing.
const FONT_SLOT: &str = "\u{4}font";

/// The [`crate::analysis::facts::FontState::font`] of a current font the run does not know: no font's number.
pub const UNKNOWN_FONT: u16 = u16::MAX;

/// The macros a character's [`crate::analysis::facts::FontState`] reads: LaTeX's five font
/// selection macros (fntguide § 2), the colors and babel's current language.
pub(crate) const NFSS: [&str; 8] =
    ["cf@encoding", "f@family", "f@series", "f@shape", "f@size", "current@color", "current@page@color", "languagename"];

/// etex_man § 3: `\eTeXversion` and `\eTeXrevision`.
/// The first `\luatexversion` of TeX Live whose `\mathoption` ends the run.
const MATHOPTION_ENDS: i64 = 124;

const ETEX_VERSION: i64 = 2;

const ETEX_REVISION: &str = ".6";

/// Assumed where no engine can be asked (a browser, a machine without TeX): pdfTeX 1.40.29,
/// XeTeX 0.999998 and LuaTeX 1.24.0.
const PDFTEX_VERSION: i64 = 140;

const PDFTEX_REVISION: &str = "29";

const XETEX_VERSION: i64 = 0;

const LUATEX_VERSION: i64 = 124;

/// XeTeX's math code packing: family from bit 24, class in bits 21-23, slot below (probed, XeTeX 0.999998).
const UMATH_FAMILY_SHIFT: i64 = 24;

const UMATH_CLASS_SHIFT: i64 = 21;

/// Class, family and slot of a packed `\Umathchar` code.
pub(crate) fn umath_parts(code: i64) -> (i64, i64, i64) {
    let family = code >> UMATH_FAMILY_SHIFT & 0xff;
    (code >> UMATH_CLASS_SHIFT & 7, family, code & ((1 << UMATH_CLASS_SHIFT) - 1))
}

/// A delimiter code: family from bit 21, flagged by bit 30.
pub(crate) const UDEL_FLAG: i64 = 1 << 30;

/// textcodes.c: the `\delcode` of a small variant LuaTeX's `\Udelcode` stored, family and character packed as TeX82's.
pub(crate) fn small_delimiter(code: i64) -> i64 {
    let family = (code - UDEL_FLAG) >> UDEL_FAMILY_SHIFT;
    crate::engine::value::wrap(((family << 8) + (code & UDEL_SLOT)) << 12)
}

/// textcodes.c: LuaTeX keeps family and character of both variants of a `\delcode`, each masked. Of a negative number
/// the parts read back as another (probed: `-1` as 2100991).
pub(crate) fn split_delimiter(code: i64) -> i64 {
    let family = (code / (1 << 20)) & 0xff;
    let slot = (code % (1 << 20) / (1 << 12)) & UDEL_SLOT;
    crate::engine::value::wrap(((family << 8) + slot) << 12) + (code & 0xf00) + ((code % (1 << 8)) & UDEL_SLOT)
}

const UDEL_FAMILY_SHIFT: i64 = 21;

/// The character in such a code.
const UDEL_SLOT: i64 = (1 << UDEL_FAMILY_SHIFT) - 1;

const XETEX_REVISION: &str = ".999998";

/// tex.web § 1259: `at` sizes must be below 2048pt.
const MAX_AT_SIZE: Scaled = 2048 * UNIT;

/// tex.web § 1259: `scaled` factors run from 1 to 32768.
const MAX_SCALED: i64 = 32768;

/// tex.web § 1259: 1000 means the design size.
const SCALE_UNITY: i64 = 1000;

/// tex.web § 1259: an improper `at` size is replaced by 10pt.
const DEFAULT_AT: Scaled = 10 * UNIT;

thread_local! {
    /// pdfTeX's `\ifincsname` depth: open `\csname`/`\ifcsname` scans, exact as they nest.
    pub static IN_CSNAME: Cell<usize> = const { Cell::new(0) };
    /// Conditionals reading their test, already on the condition stack (tex.web § 495).
    /// See `Machine::eval_condition`.
    pub static TESTING: Cell<usize> = const { Cell::new(0) };
}

/// One more level of a nesting depth, [`IN_CSNAME`] or [`TESTING`], until the result is dropped.
#[inline]
pub(crate) fn enter(depth: &'static std::thread::LocalKey<Cell<usize>>) -> impl Sized {
    crate::util::slot::Held::new(depth, depth.get() + 1)
}

/// The engine keys `\pdfmatch` leaves for `\pdflastmatch`: the groups
/// kept and each group's `⟨position⟩->⟨text⟩`.
const LAST_MATCH: &str = "lastmatch.";

const LAST_MATCH_COUNT: &str = "lastmatch.count";

/// What `\pdflastmatch` is for a group that did not take part.
const NO_MATCH: &str = "-1->";

/// The family of font table entries one write may reach: a font's
/// `\fontdimen`s, its `\lpcode`s, or one `\hyphenchar`/`\skewchar` entry,
/// written where asked for.
struct Family<'a>(u32, Key<'a>);

impl std::fmt::Display for Family<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let font = self.0;
        let field = match self.1 {
            Key::Param(_) => return write!(f, "font{font}.p"),
            Key::Static(s) | Key::Text(s) => s,
        };
        if let Some(rest) = field.strip_prefix('p')
            && !rest.is_empty()
            && rest.bytes().all(|b| b.is_ascii_digit())
        {
            return write!(f, "font{font}.p");
        }
        match field.split_once('.') {
            Some((name, _)) => write!(f, "font{font}.{name}."),
            None => write!(f, "font{font}.{field}"),
        }
    }
}

/// An engine key's or font field's text. A static one, and a `\fontdimen` by its
/// number, names its symbol once per interner ([`crate::engine::tex::Interner::keyed`]).
#[derive(Clone, Copy)]
pub(crate) enum Key<'a> {
    Static(&'static str),
    /// Font parameter `p⟨n⟩`.
    Param(u32),
    Text(&'a str),
}

impl From<&'static str> for Key<'static> {
    fn from(s: &'static str) -> Self {
        Key::Static(s)
    }
}

impl<'a> From<&'a String> for Key<'a> {
    fn from(s: &'a String) -> Self {
        Key::Text(s)
    }
}

impl std::fmt::Display for Key<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Key::Static(s) => f.write_str(s),
            Key::Param(n) => write!(f, "p{n}"),
            Key::Text(s) => f.write_str(s),
        }
    }
}

/// The static font fields [`name_cell`] gives a row each, `p` the parameters' family.
const FONT_FIELDS: [&str; 13] = [
    "name",
    "size",
    "dsize",
    "request",
    "native",
    "exists",
    "params",
    "hyphenchar",
    "skewchar",
    "cs",
    "p",
    "letterspace",
    "char",
];

/// The fields a character reads of its font, also kept together as the font's `char` record
/// ([`Machine::char_font`]): one read per character instead of one per field.
const CHAR_FIELDS: [&str; 5] = ["native", "name", "letterspace", "size", "hyphenchar"];

const FONT_ROWS: usize = FONT_FIELDS.len();

/// The code tables [`name_cell`] gives a row each.
const CODE_TABLES: [&str; 5] = ["lccode", "uccode", "sfcode", "mathcode", "delcode"];

/// The names code spells out that are read per assignment or per call ([`name_cell`]'s last row).
const LITERALS: [&str; 3] = ["globaldefs", "@nodocument", "endlinechar"];

/// The engine keys a character reads ([`name_cell`]).
const ENGINE_HOT: [&str; 2] = ["font", "page.set"];

/// `\fontdimen`s with a row each, fonts and characters with a column each.
const CELL_PARAMS: u64 = 16;

const CELL_FONTS: u64 = 1 << u16::BITS;

const CELL_CHARS: u64 = 256;

/// Where [`crate::engine::tex::Interner::keyed`] keeps the hottest keys (one cell per key):
/// a font's static fields, its unpinned field slots and first parameters by font, the code
/// tables' entries by character. Others go to the map.
pub(crate) fn name_cell((kind, text, n): &crate::engine::tex::NameKey) -> Option<(usize, usize)> {
    const PARAMS: usize = 2 * FONT_ROWS;
    const CODES: usize = PARAMS + CELL_PARAMS as usize;
    // By address first: a literal's text is one constant, so the text compare is rarely needed.
    let row = |rows: &[&str], t: &str| {
        rows.iter().position(|x| std::ptr::eq(*x, t)).or_else(|| rows.iter().position(|x| *x == t))
    };
    let font_field_row = |f: &str| row(&FONT_FIELDS, f);
    let code_row = |t: &str| row(&CODE_TABLES, t);
    let (row, col, limit) = match kind {
        KeyKind::FontField => (font_field_row(text.0)?, *n, CELL_FONTS),
        KeyKind::FontUnpinned => (FONT_ROWS + font_field_row(text.0)?, *n, CELL_FONTS),
        KeyKind::FontParam if (n & 0xffff_ffff) < CELL_PARAMS => {
            (PARAMS + (n & 0xffff_ffff) as usize, n >> 32, CELL_FONTS)
        }
        KeyKind::Code => (CODES + code_row(text.0)?, *n, CELL_CHARS),
        KeyKind::Literal => {
            (CODES + CODE_TABLES.len(), LITERALS.iter().position(|x| *x == text.0)? as u64, LITERALS.len() as u64)
        }
        KeyKind::AnyCode => (CODES + CODE_TABLES.len() + 1, code_row(text.0)? as u64, CODE_TABLES.len() as u64),
        KeyKind::Engine if *n == 0 => (CODES + CODE_TABLES.len() + 2, row(&ENGINE_HOT, text.0)? as u64, 2),
        _ => return None,
    };
    (col < limit).then_some((row, col as usize))
}

fn text_of_value(value: &Value) -> Option<String> {
    match value {
        Value::Toks(toks) => Some(
            toks.iter()
                .filter_map(|t| match t.tok {
                    Tok::Chr(c, _) => Some(c),
                    _ => None,
                })
                .collect(),
        ),
        _ => None,
    }
}

/// The character `\kcatcode` calls `n`: a code below 256 is one of Unicode's here, not a byte.
fn kanji_of(n: i64) -> Option<char> {
    if n > 0xFF { crate::engine::tex::char_of(n) } else { char::from_u32(n.try_into().ok()?) }
}

/// What `\font` finds for a name.
enum FontSource {
    Tfm(Rc<crate::engine::tfm::Metrics>),
    /// An OpenType or AAT font: [`crate::engine::otf`] reads what it can of it.
    Native,
    /// Found or not, satex cannot tell.
    Unknown,
    Missing,
}

impl Machine<'_> {
    /// The engine that runs as `engine`: a build of LuaTeX goes by its own name.
    fn build_of(&self, engine: Engine) -> Engine {
        let plugins = &self.out.plugins;
        plugins.build_of_engine().filter(|_| plugins.engine == engine).unwrap_or(engine)
    }

    /// What the installation's `engine` says of its release; `None` without one to ask.
    pub(crate) fn asked_release(&mut self, engine: Engine) -> Option<Arc<Release>> {
        let program = self.build_of(engine).as_str();
        let binary = self.resolver_mut().distribution().program(program)?;
        let cache = crate::caches::format::enabled_cache_dir(&self.cfg);
        crate::caches::programs::release(engine, &binary, cache.as_deref())
    }

    /// [`Machine::asked_release`], else the assumed release, which is said.
    pub(crate) fn release(&mut self, engine: Engine) -> Arc<Release> {
        if let Some(release) = self.asked_release(engine) {
            return release;
        }
        let build = self.build_of(engine);
        let distribution = self.resolver_mut().distribution();
        let year = distribution.year.map(|year| format!(" (TeX Live {year})")).unwrap_or_default();
        let (version, revision, banner) = match engine {
            Engine::LuaTeX => {
                let (major, minor) = (LUATEX_VERSION / 100, LUATEX_VERSION % 100);
                let name = match build {
                    Engine::LuaHBTeX => "LuaHBTeX",
                    Engine::LuaJitTeX => "LuajitTeX",
                    Engine::LuaJitHBTeX => "LuajitHBTeX",
                    _ => "LuaTeX",
                };
                let banner = format!("This is {name}, Version {major}.{minor}.0{year}");
                (LUATEX_VERSION, "0", Some(banner))
            }
            Engine::XeTeX => (XETEX_VERSION, XETEX_REVISION, None),
            _ if engine.has_ptex() => {
                (super::ptex::VERSION, super::ptex::REVISION, Some(super::ptex::RELEASES.to_string()))
            }
            _ => (PDFTEX_VERSION, PDFTEX_REVISION, None),
        };
        // A machine with no installation at all has nothing to be wrong about.
        if distribution.indexed > 0 {
            let name = build.as_str();
            crate::project::config::warn(format!(
                "satex: no `{name}` of the installation can be asked: assuming version {version}, revision {revision}"
            ));
        }
        Arc::new(Release { version, revision: revision.to_string(), banner })
    }

    /// `\pdftexbanner` (pdftex.web `pdftex_banner`), as the installation's pdfTeX has it.
    fn pdftex_banner(&mut self) -> Option<String> {
        self.asked_release(Engine::PdfTeX)?.banner.clone()
    }

    /// Whether `\creationdate` of this XeTeX appends pool bytes after the date: 0.999991 (TeX Live 2019)
    /// does, 0.999994 (TeX Live 2022) does not. Releases between count as 0.999991.
    pub(crate) fn xetex_date_overreads(&mut self) -> bool {
        let revision = &self.release(Engine::XeTeX).revision;
        revision.strip_prefix('.').and_then(|r| r.parse::<u32>().ok()).is_some_and(|r| r < 999_994)
    }

    /// [`crate::engine::builtins::limit`] of the parameter `name` in this run's engine.
    pub(crate) fn limit_of(&mut self, name: Sym) -> Option<crate::engine::builtins::Limit> {
        let engine = self.out.plugins.engine;
        // LuaTeX 1.22 and before takes its math mode parameters as ordinary integers (probed).
        let assignable = engine == Engine::LuaTeX && self.asked_release(engine).is_some_and(|r| r.version <= 122);
        crate::engine::builtins::limit(self.name(name), engine, assignable)
    }

    pub(crate) fn engine_sym(&mut self, key: &str) -> Sym {
        self.engine_sym_fmt(format_args!("{key}"))
    }

    /// [`Machine::engine_sym`] of a key built in place: typesetting reads
    /// engine keys per character, and a new string for each was a hot cost.
    pub(crate) fn engine_sym_fmt(&mut self, key: std::fmt::Arguments) -> Sym {
        use std::fmt::Write;
        thread_local! { static NAME: Cell<String> = const { Cell::new(String::new()) }; }
        let mut name = NAME.take();
        name.clear();
        name.push(ENGINE);
        _ = name.write_fmt(key);
        let sym = self.intern(&name);
        NAME.set(name);
        sym
    }

    /// [`Machine::engine_sym`] of `key` of kind `kind` and number `n`: a static or parameter
    /// key formats and hashes no text once its name was asked for.
    fn engine_key(&mut self, kind: crate::engine::tex::KeyKind, key: Key, n: u64, name: std::fmt::Arguments) -> Sym {
        let parts = match key {
            Key::Static(s) => (s, n),
            Key::Param(k) => ("", n << 32 | u64::from(k)),
            Key::Text(_) => return self.engine_sym_fmt(name),
        };
        self.intern_keyed((kind, crate::engine::tex::StaticText(parts.0), parts.1), |s| {
            use std::fmt::Write;
            s.push(ENGINE);
            _ = s.write_fmt(name);
        })
    }

    pub(crate) fn engine_int(&mut self, key: &str) -> Option<i64> {
        let sym = self.engine_sym(key);
        self.env.value(sym).as_int()
    }

    /// A saved image, or a box LuaTeX saved, gets the next number: its width, height and depth.
    fn save_resource(&mut self, kind: &str, dims: [Option<i64>; 3]) -> Option<i64> {
        let n = self.engine_slot_int("ximages", "ximages").map(|n| n + 1);
        let value = n.map_or(Value::Unknown, Value::Int);
        self.set_engine("ximages", value.clone(), true);
        self.set_engine(&format!("resource.{kind}"), value, true);
        for (k, sp) in n.into_iter().flat_map(|_| ["w", "h", "d"].into_iter().zip(dims)) {
            self.set_engine(&format!("ximage.{}.{k}", n?), sp.map_or(Value::Unknown, Value::Int), true);
        }
        n
    }

    /// The image or box of number `n`, scaled to the lengths given: one alone scales the others,
    /// a depth alone takes from the height (probed, LuaTeX 1.24).
    fn use_resource(&mut self, n: Option<i64>, spec: [Option<Option<i64>>; 3], span: Span) {
        use crate::engine::mode::{Dim, Item};
        let name = n.map(|n| self.engine_sym(&format!("ximage.{n}.name")));
        if let Some(name) = name.and_then(|sym| text_of_value(&self.env.value(sym))) {
            crate::analysis::observe::placed_image(self, &name, span);
        }
        let own = ["w", "h", "d"].map(|k| self.engine_int(&format!("ximage.{}.{k}", n?)));
        let dims = match (own, spec) {
            ([Some(w), Some(h), Some(d)], [None, None, None]) => Some([w, h, d].map(Dim::exact)),
            ([Some(w), Some(h), Some(d)], spec) if spec.iter().all(|s| *s != Some(None)) => {
                let given = spec.map(Option::flatten);
                // The engine's rounding is not followed: a unit more or less.
                let by = |v: i64, to: i64, of: i64| {
                    if v == 0 {
                        return Some(Dim::exact(0));
                    }
                    let scaled = (i128::from(v) * i128::from(to)).checked_div(of.into())? as i64;
                    Some(Dim::range(scaled - 1, scaled + 1))
                };
                let scaled = match given {
                    [Some(to), None, None] => [Some(Dim::exact(to)), by(h, to, w), by(d, to, w)],
                    [None, Some(to), None] => [by(w, to, h), Some(Dim::exact(to)), by(d, to, h)],
                    [None, None, Some(to)] => [w, h + d - to, to].map(|v| Some(Dim::exact(v))),
                    [to, high, deep] => {
                        let scale = |v, to: i64, of| if to == of { Some(Dim::exact(v)) } else { by(v, to, of) };
                        [
                            to.map(Dim::exact),
                            high.map_or_else(|| scale(h, to?, w), |v| Some(Dim::exact(v))),
                            deep.map_or_else(|| high.and_then(|v| scale(d, v, h)), |v| Some(Dim::exact(v))),
                        ]
                    }
                };
                Some(scaled.map(|s| s.unwrap_or(Dim::ANY)))
            }
            _ => None,
        };
        let luatex = self.out.plugins.engine.has_luatex();
        let item = match dims.map(|dims| (dims, dims.map(|d| d.known()))) {
            // LuaTeX places a rule.
            Some((_, [Some(w), Some(h), Some(d)])) if luatex => {
                Item::Rule { width: Some(Some(w)), height: Some(Some(h)), depth: Some(Some(d)) }
            }
            Some((dims, _)) if !luatex || self.list_kind() == Some(true) => Item::Box(dims),
            _ => Item::Unknown,
        };
        self.note_content(&item);
        self.append_item(item);
    }

    pub(crate) fn set_engine(&mut self, key: &str, value: Value, global: bool) {
        let sym = self.engine_sym(key);
        self.env.set_value(sym, value, global);
    }

    /// Sets `key` to 0, as an unset key reads, where it is not. A state that came back is then the one
    /// before it: a cached package loaded under one holds under the other.
    pub(crate) fn clear_engine(&mut self, key: &str) {
        let sym = self.engine_sym(key);
        if self.env.get(sym).is_some_and(|b| b.value != Value::Int(0)) {
            self.env.set_value(sym, Value::Int(0), true);
        }
    }

    /// The slot standing for a whole family of engine keys, e.g. every
    /// `charclass.⟨n⟩`. A real key never holds an `ENGINE` character, so this is none of them.
    fn unpinned_sym(&mut self, family: &str) -> Sym {
        self.engine_sym_fmt(format_args!("{family}{ENGINE}any"))
    }

    /// A write through a number satex could not pin down: any key of the
    /// family may hold it, and an unwritten one is no longer at its default.
    pub(crate) fn weaken_engine(&mut self, family: &str, global: bool) {
        let prefix = format!("{ENGINE}{family}");
        let (bound, any) = (self.bound_shaped(&prefix, ""), self.unpinned_sym(family));
        let others = bound.into_iter().filter(|&sym| sym != any);
        self.env.weaken_each(others.chain([any]), &Value::Unknown, Value::Unknown, global);
    }

    /// `\openout` of `name`, else `\closeout`, acting (tex.web § 1374).
    pub(crate) fn open_or_close(&mut self, stream: Option<i64>, name: Option<&str>) {
        match (stream, name) {
            (Some(stream), Some(name)) => {
                self.set_engine(&format!("write_open.{stream}"), Value::Int(1), true);
                // The file exists from here on: `\input` of it (the `.aux` at `\end{document}`) finds it.
                self.set_engine(&format!("written.{}", name.trim()), Value::Int(1), true);
                if self.stream_files.insert(stream, name.trim().to_string()).is_some() {
                    self.spoil_recording("it opened a stream open before");
                }
                self.open_output(name, true);
            }
            // Any stream may be the one opened.
            (None, Some(name)) => {
                self.set_engine(&format!("written.{}", name.trim()), Value::Int(1), true);
                self.open_output(name, false);
                self.weaken_engine("write_open.", true);
            }
            (Some(stream), None) => {
                self.generated(stream);
                self.set_engine(&format!("write_open.{stream}"), Value::Int(0), true)
            }
            // Any stream may be the one closed.
            (None, None) => self.weaken_engine("write_open.", true),
        }
    }

    /// The file `stream` closes was made from the files the run read line by line, where its lines' origins are
    /// kept ([`Analysis::origins`]): one `generate` occurrence, as for each file docstrip writes.
    fn generated(&mut self, stream: i64) {
        let Some(name) = self.stream_file(stream).map(|n| Self::output_name(n)) else { return };
        let Some(lines) = self.out.origins.as_ref().and_then(|origins| origins.get(&name)) else { return };
        let mut sources: Vec<&str> = Vec::new();
        for at in lines {
            let path = self.out.file_name(at.file);
            let short = self.out.short_name(at.file);
            if self.out.facts.raw_read.contains(path) && !sources.contains(&short) {
                sources.push(short);
            }
        }
        if sources.is_empty() {
            return;
        }
        let detail = format!("from {}", sources.join(", "));
        let span = self.file_call.map_or_else(Span::default, |(_, at)| at);
        self.occurrence(crate::engine::builtins::OccKind::Generate, name, Some(detail), span);
    }

    /// Whether such a write may have reached this family.
    pub(crate) fn engine_unpinned<'a>(&mut self, family: impl Into<Key<'a>>) -> bool {
        let family = family.into();
        let sym = self.engine_key(KeyKind::Unpinned, family, 0, format_args!("{family}{ENGINE}any"));
        self.env.get(sym).is_some()
    }

    /// An engine integer, 0 for a never-set key.
    /// `None` if the key, or an unpinned write, left it unknown.
    pub(crate) fn engine_slot_int<'a, 'b>(
        &mut self,
        family: impl Into<Key<'a>>,
        key: impl Into<Key<'b>>,
    ) -> Option<i64> {
        if self.engine_unpinned(family) {
            return None;
        }
        self.fixed_engine_int(key)
    }

    /// [`Machine::engine_slot_int`] of a key in no family [`Machine::weaken_engine`] reaches:
    /// no unpinned write can reach it, so only the key itself is read.
    pub(crate) fn fixed_engine_int<'b>(&mut self, key: impl Into<Key<'b>>) -> Option<i64> {
        let key = key.into();
        let sym = self.engine_key(KeyKind::Engine, key, 0, format_args!("{key}"));
        // One read: a value a join left a set or an interval is not known.
        match self.env.get(sym).map(|b| &b.value) {
            None => Some(0),
            Some(Value::Num { .. } | Value::OneOf(_)) => None,
            Some(v) => v.as_int(),
        }
    }

    /// Whether `\openout` left the stream open (tex.web § 1374).
    /// `None` if an unpinned number opened or closed one.
    pub(crate) fn write_open(&mut self, stream: i64) -> Option<bool> {
        self.engine_slot_int("write_open.", &format!("write_open.{stream}")).map(|n| n == 1)
    }

    /// `\globaldefs` (tex.web § 1214): positive makes every assignment
    /// global, negative every one local, `\global` and `\gdef` included. 0 leaves it to the prefix.
    /// So whether an assignment with (`global`) or without a prefix is global. `None` if it may be either.
    pub(crate) fn scope(&mut self, global: bool) -> Option<bool> {
        let sym = self.intern_static("globaldefs");
        let Some(b) = self.env.get(sym) else { return Some(global) };
        let (lo, hi) = match b.value.as_int() {
            Some(n) => (n, n),
            None => b.value.num().map_or((i64::MIN, i64::MAX), |(_, n)| (n.lo, n.hi)),
        };
        let kept = lo <= 0 && hi >= 0;
        match (hi > 0 || kept && global, lo < 0 || kept && !global) {
            (true, true) => None,
            (global, _) => Some(global),
        }
    }

    /// Whether the next assignment may be local or global ([`Machine::scope`]). Then it is made locally, and
    /// [`crate::engine::env::Env::maybe_global`] follows.
    pub fn apply_global_defs(&mut self) -> bool {
        let scope = self.scope(self.prefixes.global);
        self.prefixes.either = scope.is_none();
        self.prefixes.global = scope == Some(true);
        self.prefixes.either
    }

    pub(crate) fn take_global(&mut self) -> bool {
        std::mem::take(&mut self.prefixes).global
    }

    /// `scan_optional_equals` (tex.web § 405).
    pub fn scan_optional_equals(&mut self) {
        if let Some(token) = self.next_non_blank_x_token()
            && !matches!(token.tok, Tok::Chr('=', Catcode::Other))
        {
            self.probe_scans(token, "=");
            self.unread(token);
        }
    }

    /// tex.web §§ 1101, 1012-1014: a mark the page builder or `\vsplit`
    /// hands back is a copy of one put on a list, or empty: one of the
    /// texts of its class so far.
    fn note_mark(&mut self, class: Option<i64>, text: Vec<Token>, span: Span) {
        // tex.web § 1101: the mark goes onto the list.
        let t = self.kp.texts.len() as u32;
        self.kp.texts.push(Rc::from(text.as_slice()));
        self.append_item(crate::engine::mode::Item::Mark(class.map(|c| crate::engine::linebreak::Kp::Mark(c, t))));
        let sym = self.marks_sym(class);
        let token = match self.mark_texts(sym) {
            Some(before) => {
                let mut texts: Vec<Rc<[Token]>> = vec![Rc::from(Vec::new()), Rc::from(text)];
                texts.extend(before);
                self.one_of(texts, span)
            }
            None => self.unknown_text(Unk::Any, span),
        };
        let meaning = self.make_macro(Default::default(), vec![token]);
        self.env.set(sym, crate::engine::env::Binding::builtin(meaning), true);
    }

    /// tex.web §§ 1012-1014, 979 with etex.ch classes: mark `code` (§ 382)
    /// of `class` off the recorded lists: the marks of earlier pages, the
    /// page's, and the part `\vsplit` split off; else [`Self::marks_of`].
    fn mark_text(&mut self, code: u8, class: Option<i64>, span: Span) -> Vec<Token> {
        let [split, hist, page] = ["marks.split", "marks.hist", "marks.page"].map(|k| self.list_slot(k));
        let find = |list: &Option<crate::engine::linebreak::VList>, first: bool| {
            let (items, texts) = list.as_ref()?;
            let mut found = items.iter().filter_map(|k| match *k {
                crate::engine::linebreak::Kp::Mark(c, t) if Some(c) == class => Some(texts[t as usize].clone()),
                _ => None,
            });
            Some(if first { found.next() } else { found.next_back() })
        };
        let top = find(&hist, false);
        let text = match code {
            0 => top,
            1 | 2 => find(&page, code == 1).zip(top).map(|(p, t)| p.or(t)),
            _ => find(&split, code == 3),
        };
        match text {
            Some(t) if class.is_some() => t.map_or_else(Vec::new, |t| t.to_vec()),
            _ => self.marks_of(class, span),
        }
    }

    /// The text a mark of `class` reads: empty before any is put.
    fn marks_of(&mut self, class: Option<i64>, span: Span) -> Vec<Token> {
        let any = self.marks_sym(None);
        if class.is_none() || self.env.slot(any).is_some() {
            return vec![self.unknown_text(Unk::Any, span)];
        }
        let sym = self.marks_sym(class);
        match self.mark_texts(sym) {
            Some(texts) if texts.len() < 2 => texts.first().map(|t| t.to_vec()).unwrap_or_default(),
            Some(texts) => vec![self.one_of(texts, span)],
            None => vec![self.unknown_text(Unk::Any, span)],
        }
    }

    /// The texts mark slot `sym` may hold, one per path a join left apart: none before any mark, `None` where any.
    fn mark_texts(&self, sym: Sym) -> Option<Vec<Rc<[Token]>>> {
        let Some(slot) = self.env.slot(sym) else { return Some(Vec::new()) };
        let may = slot.may.as_deref().unwrap_or(std::slice::from_ref(&slot.meaning));
        may.iter()
            .map(|m| match m {
                Meaning::Macro(m) => Some(m.replacement_text.rc()),
                Meaning::Undefined => Some(Rc::from(Vec::new())),
                _ => None,
            })
            .collect()
    }

    /// Where the texts of mark class `class` are kept; `None`, a class not
    /// known, which every class may then hold.
    fn marks_sym(&mut self, class: Option<i64>) -> Sym {
        match class {
            Some(n) => self.intern(&format!("\u{4}marks.{n}")),
            None => self.intern("\u{4}marks.any"),
        }
    }

    /// A ⟨general text⟩, expanded as an `\edef` body is (tex.web § 473, `scan_toks(false, true)`).
    fn expanded_general_text(&mut self) -> Vec<Token> {
        let body = self.read_general_text();
        self.expand_tokens(Rc::from(body))
    }

    /// The text of an expanded general text, `None` when it is unknown.
    fn expanded_text(&mut self) -> Option<String> {
        let body = self.expanded_general_text();
        self.text_known(&body)
    }

    /// What is known of the start of a text: the characters before its
    /// first unknown token, and whether that is all of it.
    pub(crate) fn known_prefix(&mut self, tokens: &[Token]) -> (String, bool) {
        let known = tokens.iter().take_while(|t| !self.has_unknown(std::slice::from_ref(t))).count();
        match self.text_known(&tokens[..known]) {
            Some(text) => (text, known == tokens.len()),
            None => (String::new(), false),
        }
    }

    /// Tokens as `\detokenize` writes them. `None` if unknown, a control sequence under an unknown `\escapechar`,
    /// or a one-character one that may be a letter or not ([`Machine::settle_letters`]).
    pub(crate) fn text_known(&mut self, tokens: &[Token]) -> Option<String> {
        let letter = |t: &Token| t.cs().is_some_and(|s| self.undecided_letter(s).is_some());
        // A `\csname` of one of several names prints any of them.
        let several = |t: &Token| t.cs().is_some_and(|s| self.is_one_of_names(s));
        if self.has_unknown(tokens)
            || tokens.iter().any(several)
            || !self.catcodes.all_known() && tokens.iter().any(letter)
        {
            return None;
        }
        let escape = match self.escape_state() {
            Some(escape) => escape,
            None if tokens.iter().any(|t| t.cs().is_some()) => return None,
            None => None,
        };
        Some(crate::engine::tex::detokenize_in(
            tokens,
            &self.out.interner,
            escape,
            &self.catcodes,
            crate::engine::tex::Selector::NewString,
        ))
    }

    // ---- parameters ------------------------------------------------------

    fn assign_value(&mut self, by: Sym, value: Value, span: Span) {
        let value = crate::engine::value::trap_zero_glue(value);
        let global = self.take_global();
        self.assign(by, value, global, span);
    }

    // ---- the level and value of an internal quantity ----------------------

    /// The level of the quantities this module defines, for
    /// [`Machine::internal_level`].
    pub fn extra_level(p: Primitive) -> Option<RegKind> {
        use LastItem as L;
        Some(match p {
            Primitive::GlueParameter { mu: false } => RegKind::Skip,
            Primitive::GlueParameter { mu: true } => RegKind::MuSkip,
            Primitive::TokensParameter => RegKind::Toks,
            Primitive::LastItem(item) => match item {
                L::Kern
                | L::GlueStretch
                | L::GlueShrink
                | L::FontCharWd
                | L::FontCharHt
                | L::FontCharDp
                | L::FontCharIc
                | L::ParShapeIndent
                | L::ParShapeLength
                | L::ParShapeDimen
                | L::Xetex(crate::engine::builtins::XeQuery::GlyphBounds) => RegKind::Dimen,
                L::Skip | L::MuToGlue => RegKind::Skip,
                L::Ptex(crate::engine::builtins::PtexNumber::PageStretch) => RegKind::Dimen,
                L::GlueToMu => RegKind::MuSkip,
                _ => RegKind::Count,
            },
            Primitive::Special(Special::BoxDimen) => RegKind::Dimen,
            Primitive::Special(Special::InterCharToks) => RegKind::Toks,
            Primitive::Special(Special::MathParam(p)) => crate::engine::umath::level(p),
            Primitive::Special(Special::Direction { named: true } | Special::BoxDirection { named: true }) => {
                RegKind::Toks
            }
            Primitive::Special(_) => RegKind::Count,
            Primitive::FontParam(FontParam::Dimen) => RegKind::Dimen,
            Primitive::FontParam(_) => RegKind::Count,
            _ => return None,
        })
    }

    /// The value of one of this module's internal quantities, its operands
    /// read here. `None` if the engine's answer depends on typesetting.
    pub fn extra_quantity(&mut self, p: Primitive, sym: Sym) -> Option<Value> {
        match p {
            Primitive::GlueParameter { .. } | Primitive::TokensParameter => {
                Some(self.env.value(self.env.identity(sym)))
            }
            // pdfTeX's last object, annotation, link, form and image numbers: at least 0,
            // under `\maxdimen`, so an expl3 store of one (`\intarray_gset:Nnn`) does not overflow.
            Primitive::LastItem(_)
                if self.name(self.env.identity(sym)) == "pdflastximage"
                    && let Some(n) = self.engine_slot_int("ximages", "ximages") =>
            {
                Some(Value::Int(n))
            }
            Primitive::LastItem(_)
                if matches!(
                    self.name(self.env.identity(sym)),
                    "pdflastobj"
                        | "pdflastannot"
                        | "pdflastlink"
                        | "pdflastxform"
                        | "pdflastximage"
                        | "pdflastximagepages"
                ) =>
            {
                Some(Value::int_range(0, crate::engine::value::MAX_DIMEN))
            }
            // pdfTeX's return code and an image's colour depth are no positions: any integer.
            Primitive::LastItem(_)
                if matches!(self.name(self.env.identity(sym)), "pdfretval" | "pdflastximagecolordepth") =>
            {
                Some(Value::int_range(-crate::engine::value::MAX_INT - 1, crate::engine::value::MAX_INT))
            }
            Primitive::LastItem(LastItem::Resource) => {
                let key = match self.name(self.env.identity(sym)) {
                    "lastsavedboxresourceindex" => "resource.box",
                    "lastsavedimageresourceindex" => "resource.image",
                    _ => "resource.pages",
                };
                Some(if self.engine_value_set(key) { self.engine_value(key) } else { Value::Int(0) })
            }
            Primitive::LastItem(item) => self.last_item(item).or_else(|| last_item_range(item)),
            Primitive::Special(special) => self.special_value(special, sym),
            Primitive::FontParam(param) => self.font_param_value(param, sym),
            _ => None,
        }
    }

    fn last_item(&mut self, item: LastItem) -> Option<Value> {
        use LastItem as L;
        // Where a call stands, not what it was given: no summary of its runs holds elsewhere.
        if matches!(
            item,
            L::InputLineNo
                | L::GroupLevel
                | L::GroupType
                | L::IfLevel
                | L::IfType
                | L::IfBranch
                | L::Skip
                | L::Kern
                | L::Penalty
                | L::NodeType
        ) {
            self.leak_call_summaries();
        }
        let int = |n: i64| Some(Value::Int(n));
        // What the input, the clock or the conditionals say: no kept effect holds it. What the list
        // ends in, one does: its last item, the mode and whether the page holds anything are
        // compared where it replays (`Stand` in `machine::calls`).
        if !matches!(
            item,
            L::Skip
                | L::Kern
                | L::Penalty
                | L::NodeType
                | L::EtexVersion
                | L::PdftexVersion
                | L::XetexVersion
                | L::LuatexVersion
                | L::ShellEscape
                | L::GlueStretch
                | L::GlueShrink
                | L::GlueStretchOrder
                | L::GlueShrinkOrder
                | L::EtexGlueOrder { .. }
                | L::GlueToMu
                | L::MuToGlue
                | L::FontCharWd
                | L::FontCharHt
                | L::FontCharDp
                | L::FontCharIc
        ) {
            self.side_effects += 1;
        }
        match item {
            // What the last node of the current list is: typesetting.
            // etex.ch: `\lastnodetype` of an empty list is -1.
            L::NodeType if *self.material == 0 && self.mode == crate::engine::mode::Modes::VERTICAL => int(-1),
            L::Skip => self.last_value(crate::engine::mode::Removed::Glue),
            L::Kern => self.last_value(crate::engine::mode::Removed::Kern),
            L::Penalty => self.last_value(crate::engine::mode::Removed::Penalty),
            // etex.ch: 0 a character, 7 a ligature, 11 glue, 12 a kern, 13 a
            // penalty, read off the tail of the list.
            L::NodeType => {
                let n = (*self.natural.end())?;
                // A word being set ends in its character (tex.web § 1034).
                let (tail, ligature) = match n.pending {
                    Some(_) => (crate::engine::mode::Last::Char(None), None),
                    None => (n.tail[0], n.ligature),
                };
                match tail {
                    // Not known which: 0 or 7, never glue, a kern or a penalty.
                    crate::engine::mode::Last::Char(_) => {
                        Some(ligature.map_or(Value::int_range(0, 7), |lig| Value::Int(if lig != 0 { 7 } else { 0 })))
                    }
                    crate::engine::mode::Last::Glue(..) => int(11),
                    crate::engine::mode::Last::Kern(_) => int(12),
                    crate::engine::mode::Last::Penalty(_) => int(13),
                    // -1 an empty list, 1 an hlist.
                    crate::engine::mode::Last::Empty => int(-1),
                    crate::engine::mode::Last::Box | crate::engine::mode::Last::HBox(None) => int(1),
                    crate::engine::mode::Last::VBox => int(2),
                    // A row: unset (14) while its alignment is open.
                    crate::engine::mode::Last::HBox(Some(_)) => Some(Value::int_range(1, 14)),
                    // LuaTeX's boundary nodes have a type ε-TeX does not number.
                    crate::engine::mode::Last::Node(t) => int(t.max(-1).into()),
                    // A box, rule, insertion, mark, adjust, discretionary or
                    // math node, and in math a noad (etex.ch: 15).
                    crate::engine::mode::Last::Other => {
                        let hi = if self.mode.meets(crate::engine::mode::Modes::ANY_MATH) { 15 } else { 10 };
                        Some(Value::int_range(1, hi))
                    }
                    // An item of an internal vertical list (etex.ch: 1-14).
                    crate::engine::mode::Last::Unknown(_)
                        if n.held > 0 && self.mode == crate::engine::mode::Modes::INTERNAL_VERTICAL =>
                    {
                        Some(Value::int_range(1, 14))
                    }
                    crate::engine::mode::Last::Unknown(_) => None,
                }
            }
            L::Badness => {
                let sym = self.intern("badness");
                match self.env.value(sym) {
                    Value::Int(b) => int(b),
                    _ => None,
                }
            }
            L::InputLineNo => self.input_line().map(|line| Value::Int(line.into())),
            L::EtexVersion => int(ETEX_VERSION),
            L::PdftexVersion => int(self.release(Engine::PdfTeX).version),
            // A group standing for any number of groups: at least the rest.
            L::GroupLevel => match self.env.many_groups() {
                false => int(self.env.group_level() as i64),
                true => Some(Value::int_range(self.env.group_level() as i64, i32::MAX.into())),
            },
            L::GroupType => match (self.env.group_kind(), self.env.nest()) {
                (None, _) => int(0),
                (Some(_), Some(nest)) => nest.code.map(|code| Value::Int(code.into())),
                (Some(GroupKind::Simple), None) => int(group::SIMPLE.into()),
                (Some(GroupKind::SemiSimple), None) => int(group::SEMI_SIMPLE.into()),
                (Some(GroupKind::Math { .. }), None) => int(group::MATH_SHIFT.into()),
                (Some(GroupKind::MathLeft), None) => int(group::MATH_LEFT.into()),
            },
            // A conditional standing for any number of them: at least the rest.
            L::IfLevel => {
                self.note_conds(false);
                let level = (self.conds.iter().filter(|c| !c.many).count() + TESTING.with(Cell::get)) as i64;
                match self.conds.iter().any(|c| c.many) {
                    false => int(level),
                    true => Some(Value::int_range(level, i32::MAX.into())),
                }
            }
            // etex.ch: the innermost conditional, which is the one whose test
            // is being read if there is one.
            L::IfType | L::IfBranch => {
                let testing = self.testing.last() == Some(&self.conds.len()) && !self.testing_kind.is_empty();
                if testing {
                    return match item {
                        L::IfType => self.testing_kind.last().copied().flatten().map(|k| Value::Int(k.into())),
                        _ => int(0),
                    };
                }
                self.note_conds(true);
                let Some((kind, limit)) = self.conds.last().map(|frame| (frame.kind, frame.limit)) else {
                    return int(0);
                };
                match item {
                    L::IfType => kind.map(|k| Value::Int(k.into())),
                    _ => int(match limit {
                        CondLimit::Else | CondLimit::Or => 1,
                        CondLimit::Fi => -1,
                    }),
                }
            }
            L::GlueStretch | L::GlueShrink | L::GlueStretchOrder | L::GlueShrinkOrder | L::EtexGlueOrder { .. } => {
                let glue = self.scan_glue_spec(false)?;
                use crate::engine::value::{Num, Quantity};
                // LuaTeX's `fi` comes before `fil`, which is order 2 there.
                let luatex = self.out.plugins.engine.has_luatex();
                let order = |n: Num| {
                    let up = |k: i64| k + i64::from(luatex && k > 0);
                    Value::from_num(Quantity::Int, Num::range(up(n.lo), up(n.hi)))
                };
                Some(match item {
                    L::GlueStretch => Value::from_num(Quantity::Dimen, glue.stretch),
                    L::GlueShrink => Value::from_num(Quantity::Dimen, glue.shrink),
                    L::GlueStretchOrder => order(glue.stretch_order),
                    L::GlueShrinkOrder => order(glue.shrink_order),
                    L::EtexGlueOrder { shrink: true } => Value::from_num(Quantity::Int, glue.shrink_order),
                    _ => Value::from_num(Quantity::Int, glue.stretch_order),
                })
            }
            L::GlueToMu => self.scan_glue_spec(false).map(|g| g.value(true)),
            L::MuToGlue => self.scan_glue_spec(true).map(|g| g.value(false)),
            L::FontCharWd | L::FontCharHt | L::FontCharDp | L::FontCharIc => {
                let font = self.scan_font_ident();
                let c = self.scan_named(Names::Char, self.read_at);
                let (font, c) = (font?, u32::try_from(c?).ok()?);
                let size = self.font_size(font)?;
                // A native font's width is its glyph's advance, `.notdef`'s for a missing character, its height and
                // depth the outline's, snapped. The italic correction is not read.
                if let Some(map) = self.native_charmap(font) {
                    return match item {
                        L::FontCharWd => map.advance(c).map(|units| Value::Dimen(map.points(units, size))),
                        L::FontCharHt | L::FontCharDp
                            if self.out.plugins.engine.has_xetex() && keeps_outlines(&self.font_name(font)?) =>
                        {
                            map.snapped(c, item == L::FontCharHt, size).map(Value::Dimen)
                        }
                        _ => None,
                    };
                }
                let metrics = self.font_metrics(font);
                // A character the font lacks measures 0 (etex_man § 3.10).
                let b = metrics?.char_box(c, size).unwrap_or_default();
                Some(Value::Dimen(match item {
                    L::FontCharWd => b.width,
                    L::FontCharHt => b.height,
                    L::FontCharDp => b.depth,
                    _ => b.italic,
                }))
            }
            L::ParShapeLength | L::ParShapeIndent | L::ParShapeDimen => {
                let n = self.scan_int()?;
                self.par_shape_item(item, n).map(Value::Dimen)
            }
            L::ShellEscape => int(self.shell_escape().level()),
            // pdfTeX's clock: scaled seconds since the run began, stopping
            // at 2^31-1, so never negative. Its interval is left to the
            // test or assignment that reads it, as a register's is.
            L::ElapsedTime => Some(Value::int_range(0, crate::engine::value::MAX_INT)),
            L::RandomSeed => None,
            L::Ptex(number) => self.ptex_number(number),
            // Where a mark lands on the page is layout, which satex does not follow.
            // The one point is the page's middle: arithmetic against the page's size stays on it.
            L::LastXPos | L::LastYPos if self.assumes("assume_positions", |a| a.assume_positions) => {
                let at = self.position_span();
                let text = "a saved position reads as the page's middle: marks are assumed to sit at one point (`analysis.assume_positions`)";
                self.diagnose(crate::analysis::facts::Severity::Assumption, "position-assumed", at, text.into());
                let size =
                    self.dimen_parameter(if matches!(item, L::LastXPos) { "pdfpagewidth" } else { "pdfpageheight" });
                int(if size.lo == size.hi && size.lo > 0 { size.lo / 2 } else { 0 })
            }
            // a mark may sit off the page too, so any number
            L::LastXPos | L::LastYPos => None,
            L::XetexVersion => int(self.release(Engine::XeTeX).version),
            // LuaTeX's version varies across installs, so it is read from `luatex --version`.
            L::LuatexVersion => int(self.release(Engine::LuaTeX).version),
            L::PdfPageCount => {
                self.read_file_name();
                None
            }
            L::Resource => unreachable!("`extra_quantity` reads it, which knows its name"),
            L::Xetex(query) => self.xetex_query(query),
        }
    }

    /// XeTeX's font queries. A TFM font answers without reading further
    /// operands (xetex.web, `not_native_font_error`). An installed font
    /// answers from the tables satex reads (`cmap`, `GSUB`'s scripts).
    fn xetex_query(&mut self, query: crate::engine::builtins::XeQuery) -> Option<Value> {
        use crate::engine::builtins::XeQuery as Q;
        let (has_font, numbers, name) = query.operands();
        let font = if has_font { self.scan_font_ident()? } else { self.current_font()? };
        // xetex.web § 1457: the variation queries scan their axis for an AAT font only, which no font file
        // named `[...]` is, and are 0 else.
        if matches!(query, Q::Variation | Q::VariationMin | Q::VariationMax | Q::VariationDefault)
            && self.font_name(font).is_some_and(|name| name.contains('['))
        {
            return Some(Value::Int(0));
        }
        if self.font_native(font) == Some(false) {
            let mut range = || self.font_metrics(font).map_or((1, 0), |m| m.char_range());
            return Some(match query {
                Q::GlyphBounds => Value::Dimen(0),
                Q::FirstFontChar => Value::Int(range().0),
                Q::LastFontChar => Value::Int(range().1),
                _ if query.is_text() => Value::Toks(Rc::from(Vec::new())),
                _ => Value::Int(query.tfm_answer()),
            });
        }
        // What the font's character map answers.
        if let Some(map) = self.native_charmap(font) {
            match query {
                _ if query.asks_aat() && !map.graphite => {
                    return Some(match query.is_text() {
                        true => Value::Toks(Rc::from(Vec::new())),
                        false => Value::Int(query.tfm_answer()),
                    });
                }
                Q::CharGlyph => {
                    let c = self.scan_int().and_then(|c| u32::try_from(c).ok());
                    return Some(Value::Int(c.and_then(|c| map.glyphs.get(&c)).map_or(0, |&g| g.into())));
                }
                Q::CountGlyphs => return Some(Value::Int(map.num_glyphs.into())),
                Q::OtCountScripts if !map.graphite => return Some(Value::Int(map.scripts().count() as i64)),
                Q::OtScriptTag if !map.graphite => {
                    let n = self.scan_int()?;
                    let tag = usize::try_from(n).ok().and_then(|n| map.scripts().nth(n));
                    return Some(Value::Int(tag.map_or(0, i64::from)));
                }
                Q::OtCountLanguages | Q::OtLanguageTag | Q::OtCountFeatures | Q::OtFeatureTag if !map.graphite => {
                    // Tags are read as 32-bit patterns.
                    let script = self.scan_int()? as u32;
                    return Some(Value::Int(match query {
                        Q::OtCountLanguages => map.count_languages(script) as i64,
                        Q::OtLanguageTag => {
                            let n = self.scan_int()?;
                            usize::try_from(n).map_or(0, |n| map.language_tag(script, n).into())
                        }
                        _ => {
                            let language = self.scan_int()? as u32;
                            let features = map.features(script, language);
                            if query == Q::OtCountFeatures {
                                features.len() as i64
                            } else {
                                let n = self.scan_int()?;
                                usize::try_from(n).ok().and_then(|n| features.get(n)).map_or(0, |&t| t.into())
                            }
                        }
                    }));
                }
                // xetex.web `XeTeX_glyph_bounds_code`: a bad edge is an error and leaves the glyph unread.
                Q::GlyphBounds if !map.graphite => {
                    let edge = self.scan_int()?;
                    if !(1..=4).contains(&edge) {
                        return Some(Value::Dimen(0));
                    }
                    let glyph = self.scan_int()?;
                    let size = self.font_size(font)?;
                    let plain = keeps_outlines(&self.font_name(font)?);
                    return plain.then(|| map.glyph_edge(edge, glyph, size).map(Value::Dimen)).flatten();
                }
                Q::GlyphIndex => {
                    let name = self.read_file_name();
                    return Some(Value::Int(map.glyph_index(&name).into()));
                }
                // XeTeX reference: 2 for a font laid out as OpenType.
                Q::FontType if !map.graphite => return Some(Value::Int(2)),
                Q::FirstFontChar => return Some(Value::Int(map.glyphs.keys().next().map_or(0, |&c| c.into()))),
                Q::LastFontChar => return Some(Value::Int(map.glyphs.keys().next_back().map_or(0, |&c| c.into()))),
                _ => {}
            }
        }
        for _ in 0..numbers {
            self.scan_int();
        }
        if name {
            self.read_file_name();
        }
        None
    }

    /// `\XeTeXglyphname font n`: empty for a glyph without a name. A TFM
    /// font answers empty and leaves `n` unread (`not_native_font_error`).
    fn xetex_glyph_name(&mut self) -> Option<String> {
        let font = self.scan_font_ident()?;
        if self.font_native(font) == Some(false) {
            return Some(String::new());
        }
        let map = self.native_charmap(font);
        let n = self.scan_int();
        Some(map?.glyph_name(n?).to_string())
    }

    /// Whether the next token, expanded, starts a dimension: a digit, sign or
    /// point, or an internal quantity (tex.web §§ 440-448). One of several
    /// texts is read a path per text; unknown text may be a dimension.
    fn dimen_follows(&mut self) -> bool {
        let Some(t) = self.next_non_blank_x_token() else { return false };
        // one of several texts (wrapfig's lines joined after its loop): a path per text
        if self.one_of_members(t).is_some() && self.split_one_of(t) {
            return self.dimen_follows();
        }
        self.unread(t);
        // unknown text may be the pairs: read as a dimension (wrapfig's joined `\WF@ps`)
        if self.is_unknown(t) {
            return true;
        }
        match t.tok {
            Tok::Chr(c, Catcode::Other) => c.is_ascii_digit() || ".,+-'\"`".contains(c),
            Tok::Cs(sym) => {
                let meaning = self.env.meaning(sym).clone();
                self.internal_level(&meaning).is_some_and(|k| k != RegKind::Toks)
            }
            _ => false,
        }
    }

    /// etex_man § 3.11: `\parshapelength n`, `\parshapeindent n` and
    /// `\parshapedimen n` read the current `\parshape`, the last line
    /// standing for all after it.
    fn par_shape_item(&mut self, item: LastItem, n: i64) -> Option<Scaled> {
        let lines = self.engine_int("parshape")?;
        if n <= 0 || lines <= 0 {
            return Some(0);
        }
        let (line, indent) = match item {
            LastItem::ParShapeDimen => ((n + n % 2) / 2, n % 2 == 1),
            LastItem::ParShapeIndent => (n, true),
            _ => (n, false),
        };
        let line = line.min(lines);
        if line > i64::from(self.limits.parshape_lines) {
            return None;
        }
        let key = format!("parshape.{}{line}", if indent { 'i' } else { 'l' });
        let sym = self.engine_sym(&key);
        self.env.value(sym).as_dimen()
    }

    /// Whether this is INITEX's state: a format is being made, or none was read.
    pub(crate) fn no_format(&self) -> bool {
        self.reading_format() || self.out.plugins.kernel == crate::plugins::Kernel::None
    }

    /// textcodes.c: `\Udelcodenum`'s number, 0 where family or character is out of range.
    fn scan_packed_delimiter(&mut self, span: Span) -> Option<i64> {
        let code = self.scan_int()?;
        if (0..1 << (UDEL_FAMILY_SHIFT + 8)).contains(&code) && code & UDEL_SLOT <= i64::from(char::MAX as u32) {
            return Some(UDEL_FLAG | code);
        }
        self.diagnose(crate::analysis::facts::Severity::Warning, "invalid-code", span, "Invalid delimiter code".into());
        Some(0)
    }

    fn special_value(&mut self, special: Special, by: Sym) -> Option<Value> {
        match special {
            Special::BoxDimen => {
                let n = self.scan_named(Names::Register, self.read_at);
                let which = self.box_dimen_name(by);
                use crate::engine::value::{Num, Quantity};
                // The box's own length, which adds up unchecked (tex.web §§ 651, 656): a test that reads it narrows it
                // on each arm.
                let any = Value::interval(Quantity::Dimen, Num::full(false));
                let value = self.box_dimen(which, n).or(n.map(|_| any));
                let slot = n.map(|n| self.box_key(which, n));
                self.abs_from = slot.map(|slot| (slot, Quantity::Dimen, 0));
                value
            }
            // tex.web § 1248: `\parshape` reads back the number of lines it
            // was given, 0 until it is given one.
            Special::ParShape => Some(self.engine_slot_int("parshape", "parshape").map_or(Value::Unknown, Value::Int)),
            Special::UCode { math, num } => {
                let c = self.scan_named(Names::Char, self.read_at)?;
                let c = crate::engine::tex::char_of(c)?;
                // LuaTeX reads either form as the packed code (probed).
                if !num && !self.out.plugins.engine.has_luatex() {
                    let name = if math { "Umathcode" } else { "Udelcode" };
                    let text = format!("Can't use \\{name} as a number (try \\{name}num)");
                    self.diagnose(crate::analysis::facts::Severity::Warning, "misused-command", self.read_at, text);
                    return Some(Value::Int(0));
                }
                let table = if math { CodeTable::Math } else { CodeTable::Delimiter };
                let code = self.char_code_known(table, c).map(|code| match code & UDEL_FLAG {
                    // LuaTeX packs family and character as the small ones of a `\delcode` (probed).
                    flag if !math && flag != 0 && code > 0 && self.out.plugins.engine.has_luatex() => {
                        small_delimiter(code)
                    }
                    _ => code,
                });
                Some(code.map_or(Value::Unknown, Value::Int))
            }
            Special::KcatCode => {
                let c = self.scan_named(Names::Char, self.read_at)?;
                let Some(key) = kanji_of(c).and_then(crate::engine::kanji::key) else {
                    // a byte: pTeX has no category 15
                    return Some(Value::Int(if self.out.plugins.engine.has_uptex() { 15 } else { 18 }));
                };
                Some(self.catcodes.cat(key).map_or(Value::Unknown, |cat| Value::Int(cat.kcatcode())))
            }
            Special::OmegaCode => {
                self.scan_named(Names::Char, self.read_at);
                None
            }
            Special::CharClass => {
                let c = self.scan_named(Names::Char, self.read_at)?;
                let class = self.engine_slot_int("charclass.", &format!("charclass.{c}"));
                Some(class.map_or(Value::Unknown, Value::Int))
            }
            Special::InterCharToks => {
                let [a, b] = [0; 2].map(|_| self.scan_named(Names::CharClass, self.read_at));
                let (a, b) = (a?, b?);
                if self.engine_unpinned("interchartoks.") {
                    return Some(Value::Unknown);
                }
                let sym = self.engine_sym_fmt(format_args!("interchartoks.{a}.{b}"));
                match self.env.value(sym) {
                    Value::Unknown if self.env.get(sym).is_none() => Some(Value::Toks(Rc::from(Vec::new()))),
                    value => Some(value),
                }
            }
            Special::HjCode | Special::LanguageNumber(_) => {
                let (of, c) = self.language_code(special, self.read_at)?;
                let key = format!("{of}.{c}");
                Some(match (special, c) {
                    _ if self.engine_value_set(&key) => self.engine_value(&key),
                    (Special::LanguageNumber(number), _) => Value::Int(number.initial()),
                    // texlang.c: a language given none reads `\lccode`.
                    (_, c) if !self.engine_value_set(&format!("{of}.set")) => {
                        let c = crate::engine::tex::char_of(c).unwrap_or('\0');
                        self.char_code_known(CodeTable::Lower, c).map_or(Value::Unknown, Value::Int)
                    }
                    _ => Value::Int(0),
                })
            }
            Special::Direction { named } => Some(self.direction_value(by, named)),
            Special::BoxDirection { named } => Some(self.box_direction(named)),
            Special::MathParam(p) => {
                let style = self.scan_math_style(self.read_at);
                Some(style.map_or(Value::Unknown, |s| self.math_param_value(p, s)))
            }
            Special::Penalties => {
                let n = self.scan_int()?;
                let name = self.name(by).to_string();
                let family = format!("{name}.");
                let Some(count) = self.engine_slot_int(&family, &format!("{name}.count")) else {
                    return Some(Value::Unknown);
                };
                if n <= 0 {
                    return Some(Value::Int(if n == 0 { count } else { 0 }));
                }
                if count == 0 {
                    return Some(Value::Int(0));
                }
                let k = n.min(count);
                let value = self.engine_slot_int(&family, &format!("{name}.{k}"));
                Some(value.map_or(Value::Unknown, Value::Int))
            }
        }
    }

    /// tex.web § 1248 takes the room for all `count` lines before it reads the first: too many end the run.
    fn shape_fits(&mut self, count: i64) -> bool {
        let fits = usize::try_from(count).is_ok_and(|n| n < self.cfg.limits.held_tokens);
        if !fits {
            self.halt_capacity("main memory");
        }
        fits
    }

    /// Where a code by language is kept, its character scanned.
    fn language_code(&mut self, special: Special, span: Span) -> Option<(String, i64)> {
        let c = match special {
            Special::HjCode => self.scan_named(Names::Char, span)?,
            Special::LanguageNumber(number) => -1 - number as i64,
            _ => return None,
        };
        let language = self.intern("language");
        Some((format!("hj.{}", self.env.value(language).as_int()?), c))
    }

    /// textoken.c `immediate_assignment_code`: the next command, or all up to `}`, run if they
    /// are assignments; another token is dropped.
    fn assign_in_expansion(&mut self, many: bool) {
        if many && !self.scan_left_brace() {
            self.next_x_token();
            return;
        }
        loop {
            let Some(token) = self.next_non_blank_x_token() else { return };
            let sym = token.cs().or_else(|| self.active_cs(token));
            match sym.map(|sym| (sym, self.env.meaning(sym))) {
                Some((_, Meaning::Primitive(Primitive::Relax))) => continue,
                Some((sym, Meaning::Primitive(p)))
                    if crate::engine::builtins::assignment(p) || matches!(p, Primitive::Prefix(_)) =>
                {
                    self.execute(p, sym, token.span);
                    // A prefix takes the command after it along.
                    if matches!(p, Primitive::Prefix(_)) {
                        continue;
                    }
                }
                Some((sym, Meaning::Register(..))) => self.do_control_sequence(sym, token.span),
                _ if many && self.category_of(token) == Some(Catcode::End) => return,
                _ => {}
            }
            if !many || self.over_budget() {
                return;
            }
        }
    }

    fn assign_special(&mut self, special: Special, by: Sym, span: Span) {
        match special {
            // tex.web § 1247: `\wd⟨n⟩=⟨dimen⟩` changes a box satex does not build.
            Special::BoxDimen => {
                let n = self.scan_named(Names::Register, span);
                self.scan_optional_equals();
                let value = self.scan_dimen();
                self.prefixes = Default::default();
                let which = self.box_dimen_name(by);
                self.set_box_dimen(which, n, value);
            }
            // texlang.c: global, and for the language in force. What it does to words is not followed.
            Special::HjCode | Special::LanguageNumber(_) => {
                let key = self.language_code(special, span);
                self.scan_optional_equals();
                let value = self.scan_int().map_or(Value::Unknown, Value::Int);
                self.prefixes = Default::default();
                // A number the language has already changes no break.
                let same = match (&key, special) {
                    (Some((of, c)), Special::LanguageNumber(number)) => {
                        let key = format!("{of}.{c}");
                        let set = self.engine_value_set(&key);
                        value == if set { self.engine_value(&key) } else { Value::Int(number.initial()) }
                    }
                    _ => false,
                };
                if !same {
                    self.set_engine("hyph.lost", Value::Unknown, true);
                }
                match key {
                    Some((of, c)) => {
                        self.set_engine(&format!("{of}.{c}"), value, true);
                        if special == Special::HjCode {
                            self.set_engine(&format!("{of}.set"), Value::Int(1), true);
                        }
                    }
                    None => self.note_gap("unknown-language-code", by, span),
                }
            }
            Special::Direction { named } => self.assign_direction(by, named, span),
            Special::BoxDirection { named } => self.assign_box_direction(named, span),
            // tex.web § 1248.
            Special::ParShape => {
                self.scan_optional_equals();
                let scanned = self.scan_int();
                let global = self.take_global();
                // tex.web § 1248: the count says how many ⟨dimen⟩ pairs
                // follow. An unpinned count leaves the shape unknown and is
                // assumed to name the pairs written after it: left unread,
                // they ran as assignments (wrapfig's `\z@ \hsize` set `\z@`).
                let Some(lines) = scanned.map(|n| n.max(0)) else {
                    self.weaken_engine("parshape", global);
                    while self.dimen_follows() {
                        let _ = (self.scan_dimen(), self.scan_dimen());
                        self.out.steps += 1;
                        if self.over_budget() || self.cutting() {
                            break;
                        }
                    }
                    return self.diagnose(
                        crate::analysis::facts::Severity::Unsupported,
                        "unknown-parshape",
                        span,
                        "\\parshape was given a number satex could not pin down: its lines are unknown, and the dimensions written after it were read as them".into(),
                    );
                };
                if !self.shape_fits(lines) {
                    return;
                }
                // Lines past `limits.parshape_lines` are read, not kept; a count the
                // budgets stop before its end leaves the shape unknown.
                let kept = i64::from(self.limits.parshape_lines);
                for k in 1..=lines {
                    let indent = self.scan_dimen().map_or(Value::Unknown, Value::Dimen);
                    let length = self.scan_dimen().map_or(Value::Unknown, Value::Dimen);
                    if k <= kept {
                        self.set_engine(&format!("parshape.i{k}"), indent, global);
                        self.set_engine(&format!("parshape.l{k}"), length, global);
                    }
                    self.out.steps += 1;
                    if self.over_budget() || self.cutting() {
                        return self.weaken_engine("parshape", global);
                    }
                }
                self.set_engine("parshape", Value::Int(lines), global);
            }
            Special::UCode { math, num } => {
                let c = self.scan_named(Names::Char, span);
                let c = c.and_then(crate::engine::tex::char_of);
                self.scan_optional_equals();
                let code = match (num, math) {
                    (true, false) if self.out.plugins.engine.has_luatex() => self.scan_packed_delimiter(span),
                    (true, _) => self.scan_int(),
                    (false, true) => self.scan_umath_char(),
                    (false, false) => {
                        let (family, slot) = (self.scan_int(), self.scan_int());
                        family.zip(slot).map(|(f, s)| UDEL_FLAG | f << UDEL_FAMILY_SHIFT | s)
                    }
                };
                let global = self.take_global();
                let table = if math { CodeTable::Math } else { CodeTable::Delimiter };
                let named = self.env.identity(by);
                let limit = self.limit_of(named);
                match c {
                    Some(c) => {
                        let sym = self.char_code_sym(table, c);
                        let stored = match limit {
                            Some(limit) => self.limited(named, sym, limit, code, span),
                            None => Some(code.map_or(Value::Unknown, Value::Int)),
                        };
                        if let Some(stored) = stored {
                            self.env.set_value(sym, stored, global);
                        }
                    }
                    // Any character may be the one assigned.
                    None => {
                        // A checked code may be stored as something else.
                        let value =
                            if limit.is_some() { Value::Unknown } else { code.map_or(Value::Unknown, Value::Int) };
                        self.weaken_code_table(table, None, &value, global)
                    }
                }
            }
            Special::KcatCode => {
                let c = self.scan_named(Names::Char, span);
                self.scan_optional_equals();
                let code = self.scan_int();
                let global = self.take_global();
                let cats = match code {
                    Some(n) => match crate::engine::tex::Catcode::from_kcatcode(n) {
                        Some(cat) => 1 << cat as u8,
                        None => {
                            let text = format!("invalid code ({n}) for \\kcatcode, which takes 14 to 20");
                            self.diagnose(crate::analysis::facts::Severity::Warning, "invalid-code", span, text);
                            return;
                        }
                    },
                    None => crate::engine::tex::ANY_KCAT,
                };
                match c {
                    Some(c) => {
                        if let Some(key) = kanji_of(c).and_then(crate::engine::kanji::key) {
                            self.set_catcode_may(key, cats, Some(global));
                        }
                    }
                    None => {
                        self.set_catcode_may(crate::engine::kanji::MODE, crate::engine::tex::ANY_KCAT, Some(global))
                    }
                }
            }
            Special::OmegaCode => {
                self.scan_named(Names::Char, span);
                self.scan_optional_equals();
                self.scan_int();
                self.take_global();
            }
            Special::CharClass => {
                let c = self.scan_named(Names::Char, span);
                self.scan_optional_equals();
                let class = self.scan_named(Names::CharClass, span).map_or(Value::Unknown, Value::Int);
                let global = self.take_global();
                match c {
                    Some(c) => self.set_engine(&format!("charclass.{c}"), class, global),
                    // Any character's class may be the one assigned.
                    None => self.weaken_engine("charclass.", global),
                }
            }
            Special::InterCharToks => {
                let [a, b] = [0; 2].map(|_| self.scan_named(Names::CharClass, span));
                self.scan_optional_equals();
                let toks = self.read_toks_value();
                let global = self.take_global();
                match (a, b) {
                    (Some(a), Some(b)) => {
                        self.set_engine(&format!("interchartoks.{a}.{b}"), Value::Toks(Rc::from(toks)), global)
                    }
                    // Any pair of classes may be the one assigned.
                    _ => self.weaken_engine("interchartoks.", global),
                }
            }
            Special::MathParam(p) => self.assign_math_param(p, span),
            // etex_man § 3.12.
            Special::Penalties => {
                self.scan_optional_equals();
                let scanned = self.scan_int();
                let global = self.take_global();
                let name = self.name(by).to_string();
                // etex_man § 3.12: the count says how many penalties follow.
                let Some(count) = scanned.map(|n| n.max(0)) else {
                    self.weaken_engine(&format!("{name}."), global);
                    return self.diagnose(
                        crate::analysis::facts::Severity::Unsupported,
                        "unknown-penalties",
                        span,
                        format!("\\{name} was given a number satex could not pin down, so its penalties were not read"),
                    );
                };
                if !self.shape_fits(count) {
                    return;
                }
                for k in 1..=count {
                    let value = self.scan_int().map_or(Value::Unknown, Value::Int);
                    self.set_engine(&format!("{name}.{k}"), value, global);
                    self.out.steps += 1;
                    if self.over_budget() || self.cutting() {
                        return self.weaken_engine(&format!("{name}."), global);
                    }
                }
                self.set_engine(&format!("{name}.count"), Value::Int(count), global);
            }
        }
    }

    // ---- fonts -------------------------------------------------------------

    fn font_key(&mut self, font: u32, field: Key) -> Sym {
        let kind = if matches!(field, Key::Param(_)) { KeyKind::FontParam } else { KeyKind::FontField };
        self.engine_key(kind, field, font.into(), format_args!("font{font}.{field}"))
    }

    pub(crate) fn font_field<'a>(&mut self, font: u32, field: impl Into<Key<'a>>) -> Value {
        let field = field.into();
        let param = matches!(field, Key::Param(_)) || matches!(field, Key::Text(f) if f.starts_with('p'));
        let sym = self.font_key(font, field);
        let own = self.env.value(sym);
        match param && self.font_unpinned_written(font, Key::Param(0)) {
            true => self.array_value(font, own),
            false => own,
        }
    }

    /// `own`, the value of a cell of `font`'s parameters, joined with what an unpinned write stored in one of them.
    fn array_value(&mut self, font: u32, own: Value) -> Value {
        let any = self.unpinned_sym(&Family(font, Key::Param(0)).to_string());
        let written = self.written_sym(any);
        match self.env.get(written) {
            Some(b) => own.join(&b.value.clone(), self.env.sets),
            None => own,
        }
    }

    /// Whether an unpinned write may have reached `field`'s entry.
    fn font_unpinned_written(&mut self, font: u32, field: Key) -> bool {
        // Every parameter's family is the font's `p`.
        let family = if let Key::Param(_) = field { Key::Static("p") } else { field };
        let name = Family(font, field);
        let unpinned = self.engine_key(KeyKind::FontUnpinned, family, font.into(), format_args!("{name}{ENGINE}any"));
        self.env.get(unpinned).is_some()
    }

    /// Whether the entry was assigned at all. An entry set to an unknown
    /// value, or reachable by an unpinned write, is no longer the font
    /// file's value.
    fn font_field_set(&mut self, font: u32, field: Key) -> bool {
        if self.font_unpinned_written(font, field) {
            return true;
        }
        let sym = self.font_key(font, field);
        self.env.get(sym).is_some()
    }

    /// Font data is not subject to grouping (tex.web § 1253).
    fn set_font_field<'a>(&mut self, font: u32, field: impl Into<Key<'a>>, value: Value) {
        let field = field.into();
        let sym = self.font_key(font, field);
        self.env.set_value(sym, value, true);
        if let Key::Static(f) | Key::Text(f) = field
            && CHAR_FIELDS.contains(&f)
        {
            self.keep_char_font(font);
        }
    }

    /// Writes the `char` record anew from the fields it copies. Every write to one of them
    /// comes here, so the record never says other than the fields.
    fn keep_char_font(&mut self, font: u32) {
        let fields = CHAR_FIELDS.map(|f| {
            let sym = self.font_key(font, Key::Static(f));
            match self.env.get(sym) {
                Some(b) => b.value.clone(),
                // An absent `letterspace` is no copy's: nothing is added.
                None if f == "letterspace" => Value::Dimen(0),
                None => Value::Unknown,
            }
        });
        let sym = self.font_key(font, Key::Static("char"));
        self.env.set_value(sym, Value::Facts(Rc::from(fields)), true);
    }

    /// What a character set in `font` reads of it: its metrics, size and `\hyphenchar`.
    /// One read of the `char` record where it is kept, else one per field.
    pub(crate) fn char_font(&mut self, font: u32) -> (Option<Rc<crate::engine::tfm::Metrics>>, Option<Scaled>, Value) {
        let sym = (font != 0).then(|| self.font_key(font, Key::Static("char")));
        let record = match sym.and_then(|sym| self.env.read_value(sym)).map(|b| &b.value) {
            Some(Value::Facts(r)) if r.len() == CHAR_FIELDS.len() => r.clone(),
            _ => {
                let hyph = self.font_entry_value(FontParam::HyphenChar, font, "hyphenchar");
                return (self.font_metrics(font), self.font_size(font), hyph.unwrap_or(Value::Unknown));
            }
        };
        let [native, name, add, size, hyph] = &record[..] else { unreachable!("checked length") };
        let metrics = self.metrics_of(font, native, name).and_then(|base| match add.as_dimen() {
            Some(0) => Some(base),
            Some(add) => Some(self.spaced(base, add)),
            None => None,
        });
        (metrics, size.as_dimen(), hyph.clone())
    }

    /// How many fonts are loaded (`None`: the paths disagree).
    fn font_count(&mut self) -> Option<u32> {
        self.fixed_engine_int("fonts").and_then(|n| u32::try_from(n).ok())
    }

    pub(crate) fn font_name(&mut self, font: u32) -> Option<String> {
        if font == 0 {
            return Some("nullfont".into());
        }
        text_of_value(&self.font_field(font, "name"))
    }

    pub(crate) fn font_size(&mut self, font: u32) -> Option<Scaled> {
        if font == 0 {
            return Some(0);
        }
        self.font_field(font, "size").as_dimen()
    }

    /// The metrics characters of `font` take: a letterspaced copy's
    /// widths grow by its amount, an amount not known leaves them unknown.
    pub(crate) fn font_metrics(&mut self, font: u32) -> Option<Rc<crate::engine::tfm::Metrics>> {
        let base = self.file_metrics(font)?;
        match self.letterspace(font) {
            None | Some(Some(0)) => Some(base),
            Some(add) => Some(self.spaced(base, add?)),
        }
    }

    /// `base` letterspaced by `add`, the last one made kept.
    fn spaced(&mut self, base: Rc<crate::engine::tfm::Metrics>, add: Scaled) -> Rc<crate::engine::tfm::Metrics> {
        if let Some((b, a, spaced)) = &self.scratch.tfm_spaced
            && Rc::ptr_eq(b, &base)
            && *a == add
        {
            return spaced.clone();
        }
        let spaced = Rc::new(base.letterspaced(add));
        self.scratch.tfm_spaced = Some((base, add, spaced.clone()));
        spaced
    }

    /// `\letterspacefont`'s width added to each character: `None` for a
    /// font that is no such copy, `Some(None)` where it is not known.
    fn letterspace(&mut self, font: u32) -> Option<Option<Scaled>> {
        let sym = self.font_key(font, Key::Static("letterspace"));
        self.env.get(sym).map(|b| b.value.as_dimen())
    }

    fn file_metrics(&mut self, font: u32) -> Option<Rc<crate::engine::tfm::Metrics>> {
        if font == 0 {
            return Some(crate::engine::tfm::Metrics::null());
        }
        if self.font_native(font) != Some(false) {
            return None;
        }
        let name = self.font_field(font, "name");
        self.metrics_of(font, &Value::Int(0), &name)
    }

    /// The TFM metrics of a font that is `native` or not and named `name`.
    fn metrics_of(&mut self, font: u32, native: &Value, name: &Value) -> Option<Rc<crate::engine::tfm::Metrics>> {
        if font == 0 || native.as_int().map(|n| n != 0) != Some(false) {
            return None;
        }
        let Value::Toks(toks) = name else { return None };
        let toks = toks.clone();
        if !self.capturing_package()
            && let Some((last, found)) = &self.scratch.tfm_last
            && Rc::ptr_eq(last, &toks)
        {
            let (path, metrics) = found.as_ref()?;
            if self.scratch.tfm_file.is_some_and(|id| self.out.files.get(id as usize).is_some_and(|f| f.path == *path))
            {
                return metrics.clone();
            }
        }
        let name = text_of_value(&Value::Toks(toks.clone()))?;
        let metrics = self.find_tfm(&name);
        if let Some(found) = self.scratch.tfm.get(&name).filter(|_| !self.capturing_package()) {
            self.scratch.tfm_last = Some((toks, found.clone()));
        }
        metrics
    }

    /// The character map of a native font, looked up by its name.
    pub(crate) fn native_charmap(&mut self, font: u32) -> Option<Rc<crate::engine::otf::CharMap>> {
        if font == 0 || self.font_native(font) != Some(true) {
            return None;
        }
        let name = self.font_name(font)?;
        self.native_file(&name)
    }

    /// The character map of a `[file]:features` name, or of the face fontconfig finds for a name
    /// (`DejaVu Serif/B:features`), as XeTeX opens it.
    pub(crate) fn native_file(&mut self, name: &str) -> Option<Rc<crate::engine::otf::CharMap>> {
        if name.trim_matches('"').starts_with("name:") {
            // One file it may pick: that is the face.
            let files = self.named_font_files(name)?;
            let [path] = &files[..] else { return None };
            self.register_file(path.display().to_string(), crate::engine::builtins::LoadKind::Font);
            return crate::engine::otf::load(path);
        }
        let Some(file) = name.strip_prefix('[') else {
            let spec = name.trim_matches('"').split(':').next()?;
            let mut parts = spec.split('/');
            let family = parts.next()?.trim();
            let flags: String = parts.filter(|p| matches!(*p, "B" | "I" | "BI" | "IB")).collect();
            let path = crate::engine::tfm::installed_font_file(family, flags.contains('B'), flags.contains('I'))?;
            self.register_file(path.display().to_string(), crate::engine::builtins::LoadKind::Font);
            return crate::engine::otf::load(&path);
        };
        let file = file.split(']').next()?.to_string();
        let base = self.base().to_path_buf();
        let path = if crate::project::overlay::is_file(&base.join(&file)) {
            base.join(&file)
        } else {
            let bare = std::path::Path::new(&file).file_name()?.to_str()?.to_string();
            ["", "otf", "ttf"].iter().find_map(|ext| self.resolver_mut().font(&bare, ext, &base))?
        };
        self.register_file(path.display().to_string(), crate::engine::builtins::LoadKind::Font);
        crate::engine::otf::load(&path)
    }

    /// The files of the faces luaotfload may pick for `name:Family/style:features`.
    fn named_font_files(&mut self, name: &str) -> Option<Rc<[std::path::PathBuf]>> {
        let spec = name.trim_matches('"').strip_prefix("name:")?.split(':').next()?;
        let (family, style) = spec.split_once('/').unwrap_or((spec, ""));
        let roots = self.resolver_mut().distribution().roots.clone();
        crate::engine::tfm::named_files(&roots, family, style)
    }

    fn find_tfm(&mut self, name: &str) -> Option<Rc<crate::engine::tfm::Metrics>> {
        // A package being cached looks again: its record must hold the lookup's probes.
        // The file registered last is the one a font's next character finds again.
        if !self.capturing_package()
            && let Some(found) = self.scratch.tfm.get(name)
        {
            let (path, metrics) = found.as_ref()?;
            let id =
                self.scratch.tfm_file.filter(|&id| self.out.files.get(id as usize).is_some_and(|f| f.path == *path));
            if id.is_some() {
                return metrics.clone();
            }
        }
        let found = match self.scratch.tfm.get(name) {
            Some(found) if !self.capturing_package() => found.clone(),
            _ => {
                let base = self.base().to_path_buf();
                let found = (self.resolver_mut().font(name, "tfm", &base))
                    .map(|path| (path.display().to_string(), crate::engine::tfm::load(&path)));
                self.scratch.tfm.insert(name.to_string(), found.clone());
                self.scratch.tfm_last = None;
                found
            }
        };
        let (path, metrics) = found?;
        // A file the run reads, as `satex query files` lists it.
        self.scratch.tfm_file = Some(self.register_file(path, crate::engine::builtins::LoadKind::Font));
        metrics
    }

    /// Whether the font is an OpenType or AAT font (XeTeX's native fonts),
    /// `None` when that is unknown.
    pub(crate) fn font_native(&mut self, font: u32) -> Option<bool> {
        if font == 0 {
            return Some(false);
        }
        self.font_field(font, "native").as_int().map(|n| n != 0)
    }

    /// A font whose loading satex could not decide may be `\nullfont`.
    pub(crate) fn font_may_be_null(&mut self, meaning: &Meaning) -> bool {
        match meaning {
            Meaning::Primitive(Primitive::FontIdent(font)) if *font > 0 => {
                matches!(self.font_field(*font, "exists"), Value::Unknown) && !self.luaotfload_font(*font)
            }
            _ => false,
        }
    }

    /// The font the next font-valued operand names (tex.web § 577,
    /// `scan_font_ident`): `\font` for the current one, a font identifier,
    /// or `\textfont⟨n⟩` and its relatives.
    pub fn scan_font_ident(&mut self) -> Option<u32> {
        let token = self.next_non_blank_x_token()?;
        let name = token.cs().or_else(|| self.active_cs(token));
        let meaning = name.map_or(Meaning::Undefined, |sym| self.env.meaning(sym));
        match meaning {
            // pdftex.web: `\pdfcopyfont` and `\letterspacefont` are `def_font` commands (§ 577).
            Meaning::Primitive(Primitive::FontDef) => self.font_named_by(name?),
            Meaning::Primitive(Primitive::Command(Syntax::CopyFont { .. })) => self.current_font(),
            Meaning::Primitive(Primitive::FontIdent(font)) => Some(font),
            Meaning::Primitive(Primitive::Command(Syntax::FamilyFont)) => {
                let by = name?;
                let family = self.scan_named(Names::Family, token.span)?;
                self.family_font(by, family)
            }
            // A name of unknown meaning may be a font identifier: which
            // font it selects is not known.
            Meaning::Unknown => {
                self.unread(token);
                None
            }
            _ => {
                // "Missing font identifier": the token goes back and the
                // null font is used.
                self.unread(token);
                Some(0)
            }
        }
    }

    /// tex.web § 232: `\nullfont` until a font is selected; `None` where a
    /// selection satex could not follow left the current font unknown.
    pub(crate) fn current_font(&mut self) -> Option<u32> {
        // Fonts are selected by identifier, never through an unknown number.
        u32::try_from(self.fixed_engine_int("font")?).ok()
    }

    /// The `font` slot where it has a name, by the key [`Machine::current_font`] reads it by.
    fn font_slot(&mut self) -> Option<Sym> {
        let key = (KeyKind::Engine, crate::engine::tex::StaticText("font"), 0);
        self.out.interner.lookup_keyed(key, name_cell(&key), FONT_SLOT)
    }

    /// Whether the current font is known to be `\nullfont`: no character
    /// set in it shows.
    pub(crate) fn in_nullfont(&mut self) -> bool {
        let Some(sym) = self.font_slot() else { return false };
        self.env.slot_value(sym) == Some(0)
    }

    /// The font id for [`crate::analysis::facts::FontState`], [`UNKNOWN_FONT`] where a join left it open.
    /// Read with `Env::slot` so observing adds no read a package cache would depend on.
    fn observed_font(&mut self) -> u16 {
        let Some(sym) = self.font_slot() else { return 0 };
        match self.env.slot(sym).map(|b| &b.value) {
            None => 0,
            Some(Value::Num { .. } | Value::OneOf(_)) => UNKNOWN_FONT,
            Some(v) => v.as_int().and_then(|f| u16::try_from(f).ok()).unwrap_or(UNKNOWN_FONT),
        }
    }

    /// The body of a macro, without recording a read.
    fn nfss_body(&self, name: Option<Sym>) -> Option<&Body> {
        match &self.env.slot(name?)?.meaning {
            Meaning::Macro(m) => Some(&m.replacement_text),
            _ => None,
        }
    }

    /// Where that body lives, which is all the per-character check needs.
    fn nfss_at(&self, name: Option<Sym>) -> Option<*const [Token]> {
        self.nfss_body(name).map(|body| std::ptr::from_ref(&**body))
    }

    /// Which row of [`crate::analysis::machine::Analysis::font_states`] the character
    /// about to be set belongs to. Called once per character; the [`NFSS`]
    /// macros are re-resolved only when a body's token list changed.
    pub(crate) fn observed_font_state(&mut self) -> u16 {
        // Interned, not looked up: a name not met yet (`\current@color` before xcolor loads) is
        // read once it is defined, and the moment of the lookup decides nothing.
        if self.font_watch.names.is_none() {
            self.font_watch.names = Some(NFSS.map(|name| Some(self.intern(name))));
            self.font_watch.stop = Some(self.intern(&format!("{}sfcode.", crate::engine::exec::CODE)));
        }
        let names = self.font_watch.names.unwrap_or([None; NFSS.len()]);
        let at = names.map(|name| self.nfss_at(name));
        // `\font` selection moves no NFSS macro, so the engine's font is watched too.
        let font = self.observed_font();
        let stop = self.font_watch.stop.and_then(|s| self.env.slot(s)?.value.as_int());
        let french = stop.is_some_and(|f| f < 2000);
        if at == self.font_watch.at && (font, french) == (self.font_watch.font, self.font_watch.french) {
            return self.font_watch.state;
        }
        let bodies = names.map(|name| self.nfss_body(name).cloned());
        let text = |body: &Option<Body>| match body {
            Some(body) => Rc::from(crate::engine::tex::text_of(body, &self.out.interner)),
            None => Rc::from(""),
        };
        let state = crate::analysis::facts::FontState {
            encoding: text(&bodies[0]),
            family: text(&bodies[1]),
            series: text(&bodies[2]),
            shape: text(&bodies[3]),
            size: text(&bodies[4]),
            color: text(&bodies[5]),
            page: text(&bodies[6]),
            language: text(&bodies[7]),
            font,
            french,
        };
        self.font_watch.bodies = bodies;
        self.font_watch.at = at;
        (self.font_watch.font, self.font_watch.french) = (font, french);
        self.font_watch.state = self.font_state_row(state);
        self.font_watch.state
    }

    /// The [`crate::analysis::machine::Analysis::font_states`] row of `state`, added when new.
    pub(crate) fn font_state_row(&mut self, state: crate::analysis::facts::FontState) -> u16 {
        let states = &mut self.out.font_states;
        match states.iter().position(|kept| *kept == state) {
            Some(row) => row as u16,
            None if states.len() < usize::from(u16::MAX) => {
                states.push(state);
                (states.len() - 1) as u16
            }
            // Too many states to fit: left at "not known" rather than
            // pointed at the wrong row.
            None => 0,
        }
    }

    /// The fonts the run loaded, by their number, with TFM name and load size
    /// (tex.web § 1257).
    pub(crate) fn collect_fonts(&mut self) {
        let fonts = std::iter::once(0).chain(self.fonts_loaded());
        self.out.fonts = fonts
            .collect::<Vec<_>>()
            .into_iter()
            .filter_map(|id| {
                let native = id != 0 && self.font_native(id) != Some(false);
                let (name, size) = (self.font_name(id)?, self.font_size(id)?);
                Some((id, crate::analysis::machine::FontUse { name, size, native }))
            })
            .collect();
    }

    /// The fonts loaded, in the order they loaded (`fontat.⟨k⟩`). Where that order is not known,
    /// every font some path loaded, by number.
    fn fonts_loaded(&mut self) -> Vec<u32> {
        let ordered = self.font_count().and_then(|n| {
            (1..=n).map(|k| u32::try_from(self.fixed_engine_int(&format!("fontat.{k}"))?).ok()).collect()
        });
        ordered.unwrap_or_else(|| {
            let prefix = format!("{ENGINE}font");
            let named = self.bound_shaped(&prefix, ".name");
            let number = |s: Sym| self.name(s).strip_prefix(&prefix)?.strip_suffix(".name")?.parse().ok();
            let mut fonts: Vec<u32> = named.into_iter().filter_map(number).collect();
            fonts.sort_unstable();
            fonts
        })
    }

    /// Where `\fontid` counts it: the how-manyth font loaded (`None`: not known).
    pub(crate) fn font_order(&mut self, font: u32) -> Option<u32> {
        match font {
            0 => Some(0),
            _ => u32::try_from(self.font_field(font, "order").as_int()?).ok(),
        }
    }

    /// Whether luaotfload finds a script, a language of it, and a feature of that in the `k`th font loaded
    /// (luaotfload-auxiliary.lua, `provides_script`, `provides_language`, `provides_feature`): `None` where that is not
    /// known, as for a font that may be one of several faces that differ in it.
    pub(crate) fn font_provides(&mut self, k: i64, asked: &[String]) -> Option<bool> {
        let font = u32::try_from(self.engine_int(&format!("fontat.{k}"))?).ok()?;
        // A TFM font has no tables.
        if self.font_native(font) == Some(false) {
            return Some(false);
        }
        let name = self.font_name(font).filter(|_| self.luaotfload_font(font))?;
        // HarfBuzz (`mode=harf`) answers for the default language where it lacks the one asked. A collection's face is
        // not told apart.
        let read = !name.contains("mode=") || name.contains("mode=node") || name.contains("mode=base");
        if !read || name.to_lowercase().contains(".ttc") {
            return None;
        }
        let faces = match name.starts_with('[') {
            true => vec![self.native_file(&name)?],
            // The files alone tell it, whatever features the font asks for.
            false => (self.named_font_files(&name)?.iter())
                .map(|file| crate::engine::otf::load(file))
                .collect::<Option<Vec<_>>>()?,
        };
        let mut answers = faces.iter().map(|face| face.provides(asked));
        let first = answers.next()??;
        answers.all(|answer| answer == Some(first)).then_some(first)
    }

    /// Whether a font has number `font`.
    fn font_loaded(&mut self, font: u32) -> bool {
        let sym = self.font_key(font, Key::Static("name"));
        font == 0 || self.env.get(sym).is_some()
    }

    /// The number of the font `key` names, and whether it is loaded already. A font is numbered
    /// by `key`'s hash, not by load order, so runs loading the same fonts in another order agree.
    /// A taken number gives way to the next (linear probing); the numbers passed are read, so
    /// whatever depends on them reads them too. `None` when every number is taken.
    fn font_place(&mut self, key: &str, same: impl Fn(&mut Self, u32) -> bool) -> Option<(u32, bool)> {
        let span = u64::from(UNKNOWN_FONT) - 1;
        let hash = key.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3));
        let mut font = (hash % span) as u32 + 1;
        for _ in 0..span {
            if !self.font_loaded(font) {
                return Some((font, false));
            }
            if same(self, font) {
                return Some((font, true));
            }
            font = font % span as u32 + 1;
        }
        None
    }

    /// Counts a new font `font` loaded: the how-manyth it is, and the last.
    fn font_added(&mut self, font: u32) {
        let order = self.font_count().map(|n| i64::from(n) + 1);
        match order {
            Some(k) => self.set_engine(&format!("fontat.{k}"), Value::Int(font.into()), true),
            // It may stand at any place.
            None => self.weaken_engine("fontat.", true),
        }
        let order = order.map_or(Value::Unknown, Value::Int);
        self.set_engine("fonts", order.clone(), true);
        self.set_engine("lastfont", Value::Int(font.into()), true);
        self.set_font_field(font, "order", order);
    }

    /// tex.web § 232: every math family starts at `\nullfont`.
    pub(crate) fn family_font(&mut self, by: Sym, family: i64) -> Option<u32> {
        let name = self.name(by).to_string();
        u32::try_from(self.engine_slot_int(&format!("{name}."), &format!("{name}.{family}"))?).ok()
    }

    /// `\font⟨cs⟩=⟨file name⟩⟨at clause⟩` (tex.web §§ 1257-1260). A font
    /// already loaded at that size is shared, one that cannot load leaves
    /// `\nullfont`, else it loads anew.
    pub fn load_font(&mut self, by: Sym, span: Span) {
        let Some(name_cs) = self.read_r_token() else { return };
        let global = self.prefixes.global;
        // tex.web § 1257: the name means `\nullfont` while the file name and the size are scanned.
        self.redefines_hint = Some((name_cs, self.redefines(name_cs)));
        if matches!(self.env.meaning(name_cs), Meaning::Macro(_) | Meaning::Undefined) {
            let null = crate::engine::env::Binding::builtin(Meaning::Primitive(Primitive::FontIdent(0)));
            self.env.set(name_cs, null, global);
        }
        self.scan_optional_equals();
        let (name, quoted) = self.read_file_name_quoted();
        // Positive: `at` the size; negative: `scaled` the factor.
        let requested = if self.scan_keyword("at") {
            self.scan_dimen().map(|s| match s <= 0 || s >= MAX_AT_SIZE {
                true => {
                    // tex.web § 1259
                    let text = format!(
                        "Improper `at' size ({}pt), replaced by 10pt",
                        Value::Dimen(s).render().trim_end_matches("pt")
                    );
                    self.diagnose(crate::analysis::facts::Severity::Warning, "invalid-code", span, text);
                    DEFAULT_AT
                }
                false => s,
            })
        } else if self.scan_keyword("scaled") {
            self.scan_int().map(|n| match n <= 0 || n > MAX_SCALED {
                true => {
                    // tex.web § 1258
                    let text = format!("Illegal magnification has been changed to 1000 ({n})");
                    self.diagnose(crate::analysis::facts::Severity::Warning, "invalid-code", span, text);
                    -SCALE_UNITY
                }
                false => -n,
            })
        } else {
            Some(-SCALE_UNITY)
        };
        let font = self.find_or_load_font(&name, quoted, requested, span);
        if font > 0 {
            self.name_font(font, name_cs);
        }
        self.prefixes.global = global;
        self.define(name_cs, Meaning::Primitive(Primitive::FontIdent(font)), by, DefMode::Declare, span);
    }

    /// Where the engine finds the font (tex.web § 563; xetex.web
    /// `load_native_font`). A quoted name is tried as an installed font
    /// first. Unquoted, only after no TFM file has it.
    fn find_font(&mut self, name: &str, quoted: bool) -> FontSource {
        use crate::project::config::Engine;
        let engine = self.out.plugins.engine;
        if engine == Engine::XeTeX && quoted {
            match self.native_font_exists(name) {
                Some(true) => return FontSource::Native,
                None => return FontSource::Unknown,
                Some(false) => {}
            }
        }
        if let Some(metrics) = self.find_tfm(name) {
            return FontSource::Tfm(metrics);
        }
        match engine {
            Engine::XeTeX if !quoted => match self.native_font_exists(name) {
                Some(true) => FontSource::Native,
                Some(false) => FontSource::Missing,
                None => FontSource::Unknown,
            },
            Engine::XeTeX => FontSource::Missing,
            // luaotfload's `define_font` callback, which is Lua, may find it.
            Engine::LuaTeX if self.luaotfload_lacks(name) => FontSource::Missing,
            Engine::LuaTeX => FontSource::Unknown,
            // mktextfm may make it from METAFONT source. A bundle (the playground) holds only
            // what was fetched, so a font not in it may still be installed where TeX runs.
            _ => {
                let base = self.base().to_path_buf();
                let resolver = self.resolver_mut();
                // Nor does a search with no tree to look in say that TeX finds none.
                let installed = resolver.distribution();
                let partial = installed.bundle.is_some() || installed.roots.is_empty() || cfg!(target_arch = "wasm32");
                match metafont_sources(name).iter().find_map(|source| resolver.font(source, "mf", &base)) {
                    Some(_) => FontSource::Unknown,
                    None if partial => FontSource::Unknown,
                    None => FontSource::Missing,
                }
            }
        }
    }

    /// XeTeX's lookup of an installed font: `[file]` through kpathsea,
    /// else by name through fontconfig. `None` if fontconfig can't be asked.
    fn native_font_exists(&mut self, spec: &str) -> Option<bool> {
        let name = spec.split(':').next().unwrap_or(spec);
        if let Some(file) = name.strip_prefix('[') {
            let file = file.split(']').next().unwrap_or(file);
            let base = self.base().to_path_buf();
            if crate::project::overlay::is_file(&base.join(file)) {
                return Some(true);
            }
            let bare = std::path::Path::new(file).file_name().and_then(|f| f.to_str()).unwrap_or(file);
            let found =
                ["", "otf", "ttf", "otc", "ttc"].iter().any(|ext| self.resolver_mut().font(bare, ext, &base).is_some());
            return Some(found);
        }
        let family = name.split('/').next().unwrap_or(name).trim();
        crate::engine::tfm::installed_font(family)
    }

    /// XeTeX's design size of the font file `name` names: 10pt where the font gives none.
    fn native_design(&mut self, name: &str) -> Option<Scaled> {
        let tenths = self.native_file(name)?.design_size();
        Some(tenths.map_or(10 * UNIT, |t| (f64::from(t) / 10.0 * 72.27 / 72.0 * UNIT as f64 + 0.5) as Scaled))
    }

    /// LuaTeX with luaotfload's `define_font` callback, which LaTeX's format installs (and
    /// then defines `\ver@luaotfload.sty`).
    fn luaotfload(&mut self) -> bool {
        let sym = self.intern("ver@luaotfload.sty");
        self.out.plugins.engine.has_luatex() && !matches!(self.env.meaning(sym), Meaning::Undefined)
    }

    /// Whether luaotfload finds a font: a `[file]` or `file:` it
    /// finds, or a `name:` (or bare) name its names database holds
    /// (luaotfload-database.lua, `lookup_font_name`). A name it does not find stays open.
    pub(crate) fn luaotfload_finds(&mut self, name: &str) -> bool {
        if !self.luaotfload() {
            return false;
        }
        if name.starts_with('[') {
            return self.native_font_exists(name) == Some(true);
        }
        let spec = name.trim_matches('"');
        if let Some(file) = spec.strip_prefix("file:") {
            let file = file.split(':').next().unwrap_or(file);
            return self.native_font_exists(&format!("[{file}]")) == Some(true);
        }
        let spec = spec.strip_prefix("name:").unwrap_or(spec);
        let family = spec.split(':').next().unwrap_or(spec).split('/').next().unwrap_or(spec);
        // A name with characters satex does not know may be any other name.
        if family.chars().any(crate::engine::tex::reserved) {
            return false;
        }
        let roots = self.resolver_mut().distribution().roots.clone();
        crate::engine::tfm::named_font(&roots, family)
    }

    /// Whether luaotfload surely finds no such font: a `[file]`, `file:`, `name:` or bare name that names no TeX font,
    /// no file of the trees or the system by its stem and nothing in the names database
    /// (luaotfload-resolvers.lua, `anon`), all of them read.
    fn luaotfload_lacks(&mut self, name: &str) -> bool {
        let installed = self.resolver_mut().distribution();
        let partial = installed.bundle.is_some() || installed.roots.is_empty() || cfg!(target_arch = "wasm32");
        if partial || !self.luaotfload() || name.chars().any(crate::engine::tex::reserved) {
            return false;
        }
        let spec = name.trim_matches('"');
        let file = match spec.strip_prefix("file:").or_else(|| spec.strip_prefix("name:")) {
            Some(rest) => rest.split(':').next().unwrap_or(rest),
            // Any other lookup (`kpse:`, `my:`, `combo:`) is not followed.
            None if spec
                .split_once(':')
                .is_some_and(|(lookup, _)| ["path", "kpse", "my", "combo"].contains(&lookup)) =>
            {
                return false;
            }
            None => spec.strip_prefix('[').unwrap_or(spec).split([']', ':']).next().unwrap_or(spec),
        };
        !file.is_empty()
            && !self.luaotfload_finds(name)
            && [Some(file), file.split('/').next(), file.rsplit('/').next()].into_iter().flatten().all(|file| {
                self.native_font_exists(&format!("[{file}]")) == Some(false) && crate::engine::tfm::system_lacks(file)
            })
    }

    /// What LuaTeX's `\fontname` writes after a luaotfload font's name: ` at ⟨size⟩` always
    /// from LuaTeX 1.22 (TeX Live 2025 and 2026, both checked), in 1.15 only where the size is not
    /// the design size (TeX Live 2022). The versions between are not known. luaotfload's design sizes are whole
    /// tenths of a point, so a size between them is never one. `None` where
    /// that cannot be told.
    fn luaotfload_size_suffix(&mut self, font: u32) -> Option<String> {
        let size = self.font_size(font)?;
        let suffix = format!(" at {}pt", crate::engine::value::render_dimen(size).trim_end_matches("pt"));
        let sym = self.intern("luatexversion");
        let version = self.env.value(sym).as_int()?;
        let k = size * 10 / UNIT;
        let between = (k - 1..=k + 1).all(|k| k * UNIT / 10 != size && (k * UNIT + 9) / 10 != size);
        match version {
            122.. => Some(suffix),
            ..=115 if between => Some(suffix),
            _ => None,
        }
    }

    /// LuaTeX's `\fontname` of a font luaotfload found by name: luaotfload hands
    /// out one font for one face, size and features, so the name is that of
    /// the first such request. `Some(None)` where an earlier request may be
    /// that face; `None` for a font that is no such request.
    fn luaotfload_shared(&mut self, font: u32) -> Option<Option<String>> {
        let request = |m: &mut Self, font: u32| -> Option<(String, String, Vec<String>, Option<Scaled>)> {
            if m.font_native(font).is_some() || m.font_field(font, "exists") != Value::Int(1) {
                return None;
            }
            let name = m.font_name(font)?;
            let spec = name.trim_matches('"');
            if spec.starts_with('[') || spec.starts_with("file:") {
                return None;
            }
            let spec = spec.strip_prefix("name:").unwrap_or(spec);
            let (face, features) = spec.split_once(':').unwrap_or((spec, ""));
            let (family, style) = face.split_once('/').unwrap_or((face, ""));
            let mut features: Vec<String> = features.split(';').filter(|f| !f.is_empty()).map(str::to_string).collect();
            features.sort();
            Some((family.to_string(), style.to_string(), features, m.font_size(font)))
        };
        let (family, style, features, size) = request(self, font)?;
        let roots = self.resolver_mut().distribution().roots.clone();
        let face = crate::engine::tfm::named_face(&roots, &family, &style);
        // The fonts loaded before this one.
        let Some(order) = self.font_order(font) else { return Some(None) };
        // An order known on one path says nothing of the fonts before it where the paths disagree.
        if self.font_count().is_none() {
            return Some(None);
        }
        let loaded = self.fonts_loaded();
        let earlier: Vec<u32> = loaded.into_iter().take(order.saturating_sub(1) as usize).collect();
        for earlier in earlier {
            let Some((other, other_style, other_features, other_size)) = request(self, earlier) else { continue };
            if other_features != features || !crate::engine::tfm::may_share(&roots, &family, &other) {
                continue;
            }
            match (size, other_size) {
                (Some(a), Some(b)) if a != b => continue,
                (Some(_), Some(_)) => {}
                _ => return Some(None),
            }
            let other_face = crate::engine::tfm::named_face(&roots, &other, &other_style);
            let same_family = crate::engine::tfm::sanitized(&family) == crate::engine::tfm::sanitized(&other);
            match (face, other_face) {
                (Some(a), Some(b)) if same_family && a != b => continue,
                (Some(a), Some(b)) if same_family && a == b => return Some(self.font_name(earlier)),
                _ => return Some(None),
            }
        }
        Some(self.font_name(font))
    }

    /// A LuaTeX font luaotfload loads: one loaded before LaTeX's `\everyjob` installed it
    /// (the kernel's) is found once it has, and then known to exist.
    pub(crate) fn luaotfload_font(&mut self, font: u32) -> bool {
        if font == 0
            || self.out.plugins.engine != crate::project::config::Engine::LuaTeX
            || self.font_native(font) == Some(false)
        {
            return false;
        }
        match self.font_field(font, "exists") {
            Value::Int(1) => true,
            Value::Unknown => {
                let found = self.font_name(font).is_some_and(|name| self.luaotfload_finds(&name));
                if found {
                    self.set_font_field(font, "exists", Value::Int(1));
                }
                found
            }
            _ => false,
        }
    }

    fn find_or_load_font(&mut self, name: &str, quoted: bool, requested: Option<Scaled>, span: Span) -> u32 {
        let (metrics, native, exists) = match self.find_font(name, quoted) {
            FontSource::Tfm(metrics) => (Some(metrics), Value::Int(0), Value::Int(1)),
            FontSource::Native => (None, Value::Int(1), Value::Int(1)),
            // luaotfload loads a font it finds: an OpenType or TrueType `[file]` as such, whose
            // parameters `lua_param` reads; which kind of font another name makes is left open.
            FontSource::Unknown if self.luaotfload_finds(name) => {
                let native = (name.starts_with('[') || name.trim_matches('"').starts_with("name:"))
                    && self.native_file(name).is_some();
                (None, if native { Value::Int(1) } else { Value::Unknown }, Value::Int(1))
            }
            FontSource::Unknown => (None, Value::Unknown, Value::Unknown),
            FontSource::Missing => {
                if self.int_parameter("suppressfontnotfounderror").is_none_or(|v| v <= 0) {
                    let message = format!("font {name} not loadable: metric (TFM) file or installed font not found");
                    self.diagnose(crate::analysis::facts::Severity::Warning, "font-not-loadable", span, message);
                }
                return 0;
            }
        };
        let design = metrics.as_ref().map(|m| m.design_size);
        let size = match requested {
            Some(at) if at > 0 => Some(at),
            Some(factor) => design.map(|d| crate::engine::scan::xn_over_d(d, -factor, SCALE_UNITY).0),
            None => None,
        };
        let request = requested.map_or(Value::Unknown, Value::Dimen);
        // tex.web § 1260: a font of that name loaded at that size is shared. Of two loads at a
        // size only one may know, the size is the key where known, else what was asked.
        let key = match (size, requested) {
            (Some(size), _) => format!("{name} at {size}"),
            (None, Some(asked)) => format!("{name} as {asked}"),
            (None, None) => format!("{name} new"),
        };
        // LuaTeX loads it anew each time. luaotfload gives back the font it made for the same request, so a request it
        // did not serve is not kept.
        let luatex = self.out.plugins.engine.has_luatex();
        let request = if luatex && !self.luaotfload() { Value::Unknown } else { request };
        let same = |m: &mut Self, font: u32| {
            m.font_name(font).as_deref() == Some(name)
                && (!luatex && size.is_some() && m.font_size(font) == size
                    || request != Value::Unknown && m.font_field(font, "request") == request)
        };
        let font = match self.font_place(&key, same) {
            Some((font, true)) => return font,
            Some((font, false)) => font,
            None => {
                let message = format!("font {name} not loaded: no font number left");
                self.diagnose(crate::analysis::facts::Severity::Warning, "font-not-loadable", span, message);
                return 0;
            }
        };
        self.font_added(font);
        self.set_font_field(font, "name", Value::Toks(Rc::from(self.text_tokens(name, Span::default()))));
        self.set_font_field(font, "size", size.map_or(Value::Unknown, Value::Dimen));
        self.set_font_field(font, "dsize", design.map_or(Value::Unknown, Value::Dimen));
        self.set_font_field(font, "request", request);
        self.set_font_field(font, "native", native);
        self.set_font_field(font, "exists", exists);
        // An installed font's parameters are not read: unknown, and so is
        // how many it has.
        let params = metrics.as_ref().map_or(Value::Unknown, |m| Value::Int(m.param_count() as i64));
        self.set_font_field(font, "params", params);
        // xetex.web `load_native_font`: eight from the font's tables, 65
        // for a math font.
        if let Some(map) = self.native_charmap(font) {
            self.set_font_field(font, "params", Value::Int(map.param_count() as i64));
        }
        for (field, parameter) in [("hyphenchar", "defaulthyphenchar"), ("skewchar", "defaultskewchar")] {
            let sym = self.intern(parameter);
            let value = self.env.value(sym);
            self.set_font_field(font, field, value);
        }
        font
    }

    /// Which font-table entry `\fontdimen⟨n⟩⟨font⟩`, `\hyphenchar⟨font⟩`,
    /// `\skewchar⟨font⟩` or `\lpcode⟨font⟩⟨char⟩` names, each part as far as it is known.
    fn font_entry(&mut self, param: FontParam, by: Sym) -> (Option<u32>, Option<String>) {
        match param {
            FontParam::Dimen => {
                let n = self.scan_int();
                (self.scan_font_ident(), n.map(|n| format!("p{n}")))
            }
            FontParam::HyphenChar => (self.scan_font_ident(), Some("hyphenchar".into())),
            FontParam::SkewChar => (self.scan_font_ident(), Some("skewchar".into())),
            FontParam::CharCode(_) | FontParam::TagCode { .. } => {
                let font = self.scan_font_ident();
                let c = match self.out.plugins.engine.has_xetex() && font.is_none_or(|f| !self.keyed_by_char(f)) {
                    true => self.scan_glyph_number(font),
                    false => self.scan_named(Names::Char, self.read_at),
                };
                // A `\let` copy writes the table of the primitive it copies.
                let by = self.env.identity(by);
                (font, c.map(|c| format!("{}.{c}", self.name(by))))
            }
        }
    }

    /// xetex.web `scan_glyph_number`: a native font's glyph by its name (`/B`), its character (`u66`) or its number.
    fn scan_glyph_number(&mut self, font: Option<u32>) -> Option<i64> {
        if self.scan_keyword("/") {
            let name = self.read_file_name();
            return Some(self.native_charmap(font?)?.glyph_index(&name).into());
        }
        if self.scan_keyword("u") {
            let c = self.scan_named(Names::Char, self.read_at)?;
            return self.margin_key(font?, u32::try_from(c).ok()?).map(i64::from);
        }
        self.scan_number()
    }

    /// Whether `\lpcode` and `\rpcode` of `font` are kept per character: XeTeX keeps a native font's per glyph.
    fn keyed_by_char(&mut self, font: u32) -> bool {
        !self.out.plugins.engine.has_xetex() || self.font_native(font) == Some(false)
    }

    /// The number `\lpcode⟨font⟩` keeps character `c` under.
    fn margin_key(&mut self, font: u32, c: u32) -> Option<u32> {
        match self.keyed_by_char(font) {
            true => Some(c),
            false => Some(self.native_charmap(font)?.glyphs.get(&c).copied().unwrap_or(0)),
        }
    }

    /// The current font's `\fontdimen`s `ks`. A space reads four: what they share of the font is
    /// read once. A parameter the font file does not answer alone is [`Machine::font_dimen`]'s.
    pub(crate) fn current_font_dimens<const N: usize>(&mut self, ks: [usize; N]) -> [Option<Scaled>; N] {
        let Some(font) = self.current_font() else { return [None; N] };
        let file = self.font_file_params(font);
        ks.map(|k| {
            if let Some((metrics, size, params)) = &file
                && (1..=*params).contains(&(k as i64))
                && let Ok(p) = u32::try_from(k)
            {
                let own = self.font_key(font, Key::Param(p));
                if self.env.get(own).is_none()
                    && let Some(d) = metrics.param(k, *size)
                {
                    return Some(d);
                }
            }
            self.font_dimen(font, k)?.as_dimen()
        })
    }

    /// The metrics, size and number of parameters of `font` where its TFM file gives the parameters
    /// no assignment set by number, as [`Machine::font_dimen`] finds out for each.
    fn font_file_params(&mut self, font: u32) -> Option<(Rc<crate::engine::tfm::Metrics>, Scaled, i64)> {
        if font == 0 || self.font_native(font) != Some(false) || self.native_shaping(font).is_some() {
            return None;
        }
        if self.font_unpinned_written(font, Key::Param(0)) {
            return None;
        }
        let params = self.font_params(font)?;
        let (metrics, size, _) = self.char_font(font);
        Some((metrics?, size?, params))
    }

    /// `\fontdimen k` of the current font as the interval it may be: luaotfload's
    /// parameters are one where satex does not read which choice it makes.
    pub(crate) fn current_font_dimen_range(&mut self, k: usize) -> Option<crate::engine::value::Num> {
        let font = self.current_font()?;
        match self.font_dimen(font, k)? {
            Value::Dimen(v) => Some(crate::engine::value::Num::range(v, v)),
            Value::Num { quantity: crate::engine::value::Quantity::Dimen, num, .. } => Some(num),
            _ => None,
        }
    }

    /// `\fontdimen k` of `font` where an assignment left it a known value, read as
    /// [`Machine::font_entry_value`] reads it first.
    pub(crate) fn assigned_font_dimen(&mut self, font: u32, k: u32) -> Option<Value> {
        Some(self.font_field(font, Key::Param(k))).filter(|v| !matches!(v, Value::Unknown))
    }

    pub(crate) fn font_dimen(&mut self, font: u32, k: usize) -> Option<Value> {
        let text;
        let field = match u32::try_from(k) {
            Ok(k) => Key::Param(k),
            Err(_) => {
                text = format!("p{k}");
                Key::Text(&text)
            }
        };
        let stored = self.font_field(font, field);
        if !matches!(stored, Value::Unknown) {
            return Some(stored);
        }
        // An assignment satex could not follow put the font file's own
        // parameter out of reach (tex.web § 580).
        if self.font_field_set(font, field) {
            return Some(Value::Unknown);
        }
        // luaotfload gives a text font seven parameters (`fontloader-font-otl.lua`).
        if (1..=7).contains(&k)
            && let faces = match self.native_shaping(font) {
                Some(face) => vec![face],
                None => self.named_faces(font),
            }
            && !faces.is_empty()
            && faces.iter().all(|s| s.per_glyph())
        {
            let size = self.font_size(font)?;
            let params = faces.iter().map(|s| s.lua_param(k, size)).collect::<Option<Vec<_>>>()?;
            let d = params.into_iter().reduce(crate::engine::mode::Dim::join)?;
            return Some(match d.known() {
                Some(v) => Value::Dimen(v),
                None => {
                    Value::interval(crate::engine::value::Quantity::Dimen, crate::engine::value::Num::range(d.lo, d.hi))
                }
            });
        }
        let params = self.font_params(font)?;
        if k == 0 || k as i64 > params {
            return Some(Value::Dimen(0));
        }
        let size = self.font_size(font)?;
        if let Some(map) = self.native_charmap(font) {
            return map.param(k, size).map(Value::Dimen);
        }
        let from_tfm = self.font_metrics(font).and_then(|m| m.param(k, size));
        match from_tfm {
            Some(value) => Some(Value::Dimen(value)),
            // An extension of the table starts at zero (tex.web § 580).
            None if k > self.tfm_params(font).unwrap_or(crate::engine::tfm::NULL_FONT_PARAMS) => Some(Value::Dimen(0)),
            None => None,
        }
    }

    fn font_param_value(&mut self, param: FontParam, by: Sym) -> Option<Value> {
        let (font, field) = self.font_entry(param, by);
        self.font_entry_value(param, font?, &field?)
    }

    /// `\lpcode⟨font⟩⟨c⟩`.
    pub(crate) fn lp_code(&mut self, font: u32, c: u32) -> Option<i64> {
        Some(self.margin_codes(font, c)?[0])
    }

    /// `\lpcode⟨font⟩⟨c⟩` and `\rpcode⟨font⟩⟨c⟩`.
    pub(crate) fn margin_codes(&mut self, font: u32, c: u32) -> Option<[i64; 2]> {
        let c = self.margin_key(font, c)?;
        let mut code = |name| self.font_entry_value(FontParam::CharCode(0), font, &format!("{name}.{c}"))?.as_int();
        Some([code("lpcode")?, code("rpcode")?])
    }

    fn font_entry_value(&mut self, param: FontParam, font: u32, field: &str) -> Option<Value> {
        let stored = self.font_field(font, Key::Text(field));
        if !matches!(stored, Value::Unknown) {
            return Some(stored);
        }
        if self.font_field_set(font, Key::Text(field)) {
            return Some(Value::Unknown);
        }
        match param {
            FontParam::Dimen => {
                let k: i64 = field[1..].parse().ok()?;
                match self.find_font_dimen(font, k, self.read_at) {
                    Some(false) => Some(Value::Dimen(0)),
                    _ => self.font_dimen(font, usize::try_from(k).unwrap_or(0)),
                }
            }
            FontParam::HyphenChar if font == 0 => Some(Value::Int('-' as i64)),
            FontParam::SkewChar if font == 0 => Some(Value::Int(-1)),
            FontParam::CharCode(default) => Some(Value::Int(default.into())),
            FontParam::TagCode { .. } => {
                let c = field.rsplit('.').next()?.parse().ok()?;
                Some(Value::Int(self.font_metrics(font)?.tag_code(c)))
            }
            _ => None,
        }
    }

    pub(crate) fn font_params(&mut self, font: u32) -> Option<i64> {
        if font == 0 {
            return Some(self.engine_int("font0.params").unwrap_or(crate::engine::tfm::NULL_FONT_PARAMS as i64));
        }
        self.font_field(font, "params").as_int()
    }

    /// tex.web §§ 578-580 `find_font_dimen`: whether `font` has a parameter `k`. Past the end the
    /// font loaded last grows by zeros, under LuaTeX any font. `None`: not known.
    fn find_font_dimen(&mut self, font: u32, k: i64, span: Span) -> Option<bool> {
        let params = self.font_params(font)?;
        if (1..=params).contains(&k) {
            return Some(true);
        }
        let last = self.engine_slot_int("lastfont", "lastfont")?;
        if k > 0 && (last == i64::from(font) || self.out.plugins.engine.has_luatex()) {
            self.set_font_field(font, "params", Value::Int(k));
            self.set_font_field(font, &format!("p{k}"), Value::Dimen(0));
            return Some(true);
        }
        let name = self.font_cs(font).map(|cs| format!(" \\{}", self.name(cs))).unwrap_or_default();
        let text = format!("Font{name} has only {params} fontdimen parameters");
        self.diagnose(crate::analysis::facts::Severity::Warning, "bad-register-code", span, text);
        Some(false)
    }

    fn tfm_params(&mut self, font: u32) -> Option<usize> {
        self.font_metrics(font).map(|m| m.param_count())
    }

    /// Assignments to the font tables are global (tex.web § 1253). A
    /// `\fontdimen` past the end extends the table, but only for the font
    /// loaded last (tex.web § 580).
    fn assign_font_param(&mut self, param: FontParam, by: Sym) {
        let entry = self.font_entry(param, by);
        self.scan_optional_equals();
        let value = match param {
            FontParam::Dimen => self.scan_dimen().map_or(Value::Unknown, Value::Dimen),
            _ => self.scan_int().map_or(Value::Unknown, Value::Int),
        };
        self.prefixes = Default::default();
        // A write whose font or entry satex could not pin down may have
        // reached any of them.
        let (Some(font), Some(field)) = entry else { return self.weaken_font_fields(param, by, entry.0, &value) };
        let mut value = value;
        if param == FontParam::Dimen {
            let Ok(k) = field[1..].parse::<i64>() else { return };
            match self.find_font_dimen(font, k, self.read_at) {
                Some(true) => {}
                Some(false) => return,
                // How many parameters the font has is not known, so
                // whether the write reached the table is not either.
                None if k > 0 => value = Value::Unknown,
                None => return,
            }
        }
        if let FontParam::TagCode { lig } = param {
            // pdftex.web `set_tag_code`: -7 to -1 name the tags to clear as
            // bits, anything else clears none.
            value = match (self.font_entry_value(param, font, &field), value) {
                (Some(Value::Int(tag)), _) if tag <= 0 || (tag == 1 && !lig) => Value::Int(tag),
                (Some(Value::Int(tag)), Value::Int(v)) => {
                    Value::Int(if (-v.clamp(-7, 0)) & tag == 0 { tag } else { 0 })
                }
                _ => Value::Unknown,
            };
        }
        self.set_font_field(font, &field, value);
    }

    /// Every font-table entry an unpinned write may have reached
    /// (tex.web § 1253), of `font` where it is known. Font tables are not grouped.
    fn weaken_font_fields(&mut self, param: FontParam, by: Sym, font: Option<u32>, value: &Value) {
        // `font⟨n⟩.p` catches `params` too, which is right: a `\fontdimen`
        // past the end grows the table (tex.web § 580).
        let field = match param {
            FontParam::Dimen => "p1".to_string(),
            FontParam::HyphenChar => "hyphenchar".into(),
            FontParam::SkewChar => "skewchar".into(),
            FontParam::CharCode(_) | FontParam::TagCode { .. } => {
                let by = self.env.identity(by);
                format!("{}.0", self.name(by))
            }
        };
        let fonts = font.map_or_else(|| std::iter::once(0).chain(self.fonts_loaded()).collect(), |f| vec![f]);
        for font in fonts {
            let family = Family(font, Key::Text(&field)).to_string();
            // An array (expl3's integer arrays are fonts of 65536 parameters) takes the write in one slot,
            // which every read joins in: its cells written one by one would be what sets paths apart.
            let cells = self.font_params(font).is_none_or(|n| n > self.env.sets.text_names as i64);
            if param == FontParam::Dimen && cells {
                let any = self.unpinned_sym(&family);
                self.reach_family(any, None, value, true);
                let last = self.engine_slot_int("lastfont", "lastfont");
                if last.is_none_or(|l| l == i64::from(font)) || self.out.plugins.engine.has_luatex() {
                    self.set_font_field(font, "params", Value::Unknown);
                }
                continue;
            }
            self.weaken_engine(&family, true);
            if param == FontParam::HyphenChar && font != 0 {
                self.keep_char_font(font);
            }
        }
    }

    pub(crate) fn font_name_text(&mut self, font: u32) -> String {
        match self.font_name_known(font) {
            Some(text) => text,
            None => self.font_name(font).unwrap_or_default(),
        }
    }

    /// What `\fontname` prints: the name, with an `at` clause if the size
    /// isn't the design size (tex.web § 1261). XeTeX quotes an installed font's name.
    pub(crate) fn font_name_known(&mut self, font: u32) -> Option<String> {
        let name = self.font_name(font)?;
        if let Some(shared) = self.luaotfload_shared(font) {
            return shared.zip(self.luaotfload_size_suffix(font)).map(|(name, suffix)| name + &suffix);
        }
        // pdfTeX names a letterspaced copy `cmr10+100ls`.
        let spaced = self.font_key(font, Key::Static("expanded"));
        let name = match self.env.get(spaced).map(|b| b.value.as_int()) {
            None => name,
            Some(e) => {
                let e = e?;
                format!("{name}{}{e}ls", if e > 0 { "+" } else { "" })
            }
        };
        match self.font_native(font) {
            Some(false) => {}
            // LuaTeX: the `[file]` name luaotfload loaded, and its size.
            Some(true) if self.out.plugins.engine == crate::project::config::Engine::LuaTeX => {
                return self.luaotfload_size_suffix(font).map(|suffix| name + &suffix);
            }
            Some(true) if self.font_field(font, "request") == Value::Dimen(-SCALE_UNITY) => {
                return Some(format!("\"{name}\""));
            }
            // XeTeX: a `[file]` keeps the name asked, and its size where that is not the font's own.
            Some(true) if name.starts_with('[') => {
                let design = self.native_design(&name)?;
                let size = match self.font_field(font, "request").as_dimen()? {
                    at if at > 0 => at,
                    factor => crate::engine::scan::xn_over_d(design, -factor, SCALE_UNITY).0,
                };
                let at = crate::engine::value::render_dimen(size);
                return Some(if size == design { format!("\"{name}\"") } else { format!("\"{name}\" at {at}") });
            }
            _ => return None,
        }
        let (size, design) = (self.font_size(font), self.font_field(font, "dsize").as_dimen());
        Some(match (size, design) {
            (Some(size), Some(design)) if size != design => {
                format!("{name} at {}pt", crate::engine::value::render_dimen(size).trim_end_matches("pt"))
            }
            _ => name,
        })
    }

    // ---- executing ----------------------------------------------------------

    /// The effect of one of this module's primitives when the stomach obeys
    /// it, or the gullet expands it for a [`Convert`].
    pub fn execute_extra(&mut self, p: Primitive, by: Sym, span: Span) {
        match p {
            Primitive::GlueParameter { mu } => {
                self.scan_optional_equals();
                let glue = self.scan_glue_spec(mu);
                let value = glue.map_or(Value::Unknown, |g| g.value(mu));
                let by = self.env.identity(by);
                self.assign_value(by, value, span);
            }
            Primitive::TokensParameter => {
                self.scan_optional_equals();
                let mut toks = self.read_toks_value();
                let by = self.env.identity(by);
                // tex.web § 1226: the output routine is stored inside its
                // own brace pair, so `\the\output` shows it braced and
                // firing it opens a group.
                if self.name(by) == "output" {
                    let at = toks.first().map_or(span, |t| t.span);
                    toks.insert(0, Token::new(Tok::Chr('{', Catcode::Begin), at));
                    toks.push(Token::new(Tok::Chr('}', Catcode::End), toks.last().map_or(span, |t| t.span)));
                }
                // Its `/Properties` name what marked content refers to.
                if self.name(by) == "pdfpageresources" {
                    crate::analysis::observe::record_pdf(self, &toks, "resources", span);
                }
                self.assign_value(by, Value::Toks(Rc::from(toks)), span);
            }
            Primitive::Special(special) => self.assign_special(special, by, span),
            Primitive::FontParam(param) => self.assign_font_param(param, by),
            // tex.web § 1217: selecting a font is a local assignment.
            Primitive::FontIdent(font) => {
                let global = self.take_global();
                let slot = match self.japanese_font(font) {
                    Some(Some(true)) => "tfont",
                    Some(Some(false)) => "jfont",
                    _ => "font",
                };
                self.set_engine(slot, Value::Int(font.into()), global);
            }
            Primitive::Command(syntax) => self.obey_command(syntax, by, span),
            Primitive::Convert(crate::engine::builtins::Convert::Primitive) => self.primitive_meaning(by, span),
            Primitive::Convert(convert) => {
                let tokens = self.convert(convert, span);
                self.unread_all(&tokens);
            }
            _ => {}
        }
    }

    /// tex.web §§ 1163, 1165: `\radical`, or an accent in math, and the operand it waits for.
    pub(crate) fn accent_or_radical(&mut self, accent: bool, span: Span) {
        if !accent && self.out.plugins.engine.has_luatex() {
            self.scan_keywords(&["width"], &["left", "middle", "right"], &[]);
        }
        let code = self.scan_named(if accent { Names::MathChar } else { Names::Delimiter }, span);
        if self.mode.within(crate::engine::mode::Modes::ANY_MATH) {
            self.math_accent(code, accent);
        }
        self.await_math_operand(span);
    }

    /// Whether the run writes a PDF: `\pdfoutput`, LuaTeX's `\outputmode`. `None` where satex does not know.
    fn writes_pdf(&mut self) -> Option<bool> {
        let name = if self.out.plugins.engine.has_luatex() { "outputmode" } else { "pdfoutput" };
        self.int_parameter(name).map(|n| n > 0)
    }

    /// Whether the engine refuses a command that writes into a PDF ([`crate::engine::builtins::pdf_only`]), as the output
    /// is DVI. pdfTeX's run ends there (pdftex.web `check_pdfoutput`). LuaTeX reads none of the operands, so they are text.
    pub(crate) fn refused_in_dvi(&mut self, p: Primitive, by: Sym, span: Span) -> bool {
        let (engine, name) = (self.out.plugins.engine, self.name(self.env.identity(by)));
        if !crate::engine::builtins::pdf_only(engine, p, name) {
            return false;
        }
        let lua = engine.has_luatex();
        let text = format!("pdfTeX error (\\{name}): not allowed in DVI mode (\\pdfoutput <= 0)");
        let pdf = self.writes_pdf();
        match pdf {
            Some(false) if !lua => self.fatal_error("illegal-in-mode", text, span),
            None if !lua => self.possible_tex_error(&text, span),
            None => self.note_gap("unknown-output-mode", by, span),
            Some(_) => {}
        }
        pdf == Some(false)
    }

    /// pdftex.web: links are errors in vertical mode at once. At the shipout an end needs its start, and a
    /// thread stands in no line. `pdf.links` and `pdf.threads` hold how many surely started, unknown past
    /// one in a box, which may not ship or ship twice. Whether the run ends here.
    fn pdf_nesting(&mut self, by: Sym, span: Span) -> bool {
        use crate::engine::mode::Modes;
        let name = self.name(self.env.identity(by)).to_string();
        let (link, start) = (name.ends_with("link"), name.contains("start"));
        if !link && !start && !name.contains("end") || self.mode.is_empty() {
            return false;
        }
        if link && self.mode.within(Modes::ANY_VERTICAL) {
            let text = format!("pdfTeX error (ext1): \\{name} cannot be used in vertical mode");
            self.fatal_error("illegal-in-mode", text, span);
            return true;
        }
        let (paged, key) = (self.on_page(), if link { "pdf.links" } else { "pdf.threads" });
        let open = self.fixed_engine_int(key);
        let fault = match (link, start, open) {
            (false, ..) if !self.mode.meets(Modes::ANY_VERTICAL) => Some(format!("\\{name} ended up in hlist")),
            (false, false, Some(0)) => {
                Some(format!("\\{name} ended up in different nesting level than \\pdfstartthread"))
            }
            (true, false, Some(0)) => Some(format!("pdf_link_stack empty, \\{name} used without \\pdfstartlink?")),
            _ => None,
        };
        match fault {
            Some(text) if paged => self.defer(Whatsit::Fatal(format!("pdfTeX error (ext4): {text}"), span)),
            _ if start => {
                let count = open.filter(|_| paged).map_or(Value::Unknown, |n| Value::Int(n + 1));
                self.set_engine(key, count, true);
            }
            _ if link
                && paged
                && let Some(n) = open =>
            {
                self.set_engine(key, Value::Int(n - 1), true)
            }
            _ => {}
        }
        false
    }

    /// Whether what is set here surely goes to a page: a paragraph, its formulas or the main vertical list.
    fn on_page(&self) -> bool {
        use crate::engine::mode::group;
        let flat = [group::SIMPLE, group::SEMI_SIMPLE, group::MATH, group::MATH_SHIFT, group::MATH_LEFT];
        self.env.nests().flatten().all(|n| n.code.is_some_and(|c| flat.contains(&c))) && self.mode.is_known()
    }

    pub(crate) fn obey_command(&mut self, syntax: Syntax, by: Sym, span: Span) {
        match syntax {
            // tex.web § 1158: `\underline` and `\overline` take an operand.
            Syntax::Nothing if matches!(self.name(self.env.identity(by)), "underline" | "overline") => {
                self.await_math_operand(span);
            }
            Syntax::Whatsit if self.text_pose.is_some() && self.name(self.env.identity(by)) == "pdfrestore" => {
                self.text_pose = None;
            }
            Syntax::Whatsit if matches!(self.name(self.env.identity(by)), "pdfendlink" | "pdfendthread") => {
                self.pdf_nesting(by, span);
            }
            Syntax::Direction(direction) => self.turn(direction, by, span),
            Syntax::CjkToken(how) => {
                self.set_catcode(crate::engine::kanji::MODE, crate::engine::kanji::mode(how), None);
            }
            Syntax::Nothing
            | Syntax::NoEffect
            | Syntax::Whatsit
            | Syntax::NonScript
            | Syntax::Show
            | Syntax::ItalicCorrection => {}
            Syntax::CombineToks(how) => self.combine_toks(how, span),
            Syntax::UMath(command) => self.umath_command(command, by, span),
            Syntax::LetCharCode => {
                let n = self.scan_int();
                match n.map(crate::engine::tex::char_of) {
                    Some(Some(c)) if c != '\0' => {
                        self.unread(Token::new(Tok::Chr(c, Catcode::Active), span));
                        let global = self.prefixes.global;
                        self.primitive_let(by, span, global, false);
                    }
                    // No character has the number, and none gets the meaning read.
                    Some(None) if n.is_some_and(|n| n > 0) => {
                        let mut token = self.next_non_space();
                        if token.is_some_and(|t| t.is_char('=') && t.is_cat(Catcode::Other)) {
                            token = self.next_token();
                            if token.is_some_and(|t| t.is_space()) {
                                self.next_token();
                            }
                        }
                    }
                    Some(_) => {
                        let text = "invalid number for \\letcharcode".into();
                        self.diagnose(crate::analysis::facts::Severity::Warning, "invalid-code", span, text);
                    }
                    // Any character may be the one: its meaning is read, and lost.
                    None => {
                        self.next_token();
                        self.note_gap("unknown-letcharcode", by, span);
                    }
                }
            }
            // The marks of the pages before are gone: of which class, no list says.
            Syntax::ClearMarks => {
                self.scan_named(Names::Marks, span);
                for key in ["marks.split", "marks.hist", "marks.page"] {
                    self.set_list_slot(key, None);
                }
            }
            Syntax::Deferred => self.prefixes.immediate = false,
            Syntax::MathOption if self.release(Engine::LuaTeX).version < MATHOPTION_ENDS => {
                // Up to 1.22 it knows one key, any other text is typeset with a warning.
                if self.scan_keyword("old") {
                    self.scan_int();
                }
            }
            Syntax::MathOption => {
                let text = "\\mathoption is obsolete: LuaTeX ends the run".into();
                self.diagnose(crate::analysis::facts::Severity::Warning, "misused-command", span, text);
                self.halt_capacity("obsolete command");
            }
            Syntax::UseResource => {
                let spec = self.scan_rule_spec();
                let n = self.scan_int();
                self.use_resource(n, spec, span);
            }
            // `\displaylimits` is what an operator has unless told
            Syntax::Limits => {
                let name = self.name(self.env.identity(by));
                let limits = (name != "displaylimits").then_some(name == "limits");
                if self.mode.meets(crate::engine::mode::Modes::ANY_MATH)
                    && let Some(limits) = limits
                {
                    crate::analysis::observe::align(self, crate::analysis::facts::Align::Limits(limits));
                }
                if self.mode.within(crate::engine::mode::Modes::ANY_MATH) {
                    self.math_limits(limits, span);
                }
            }
            Syntax::MathComp(t) => {
                if self.mode.meets(crate::engine::mode::Modes::ANY_MATH) {
                    self.math_comp(t);
                }
                self.await_math_operand(span);
            }
            Syntax::Number if self.name(self.env.identity(by)) == "pdfrefximage" => {
                // `\pdfrefximage⟨n⟩`: a box of image `n`'s size, depth zero, placing it again.
                // graphicx loads a file once and refers to it on each include (pdftex.def `\Gin@setfile`).
                let n = self.scan_int();
                self.use_resource(n, [None; 3], span);
            }
            Syntax::Number if let Some(shift) = self.math_char_command(by) => {
                let what = if shift == 0 { Names::MathChar } else { Names::Delimiter };
                let code = self.scan_named(what, span).map(|v| v >> shift);
                if let Some(c) = code {
                    self.note_math(c, span);
                }
                if self.mode.within(crate::engine::mode::Modes::ANY_MATH) {
                    self.math_code_char(code);
                }
            }
            // tex.web §§ 1163, 1165: a radical and an accent take an operand after their code.
            Syntax::Number if matches!(self.name(self.env.identity(by)), "mathaccent" | "radical") => {
                self.accent_or_radical(self.name(self.env.identity(by)) == "mathaccent", span);
            }
            Syntax::Number if self.name(self.env.identity(by)) == "showbox" => {
                self.scan_named(Names::Register, span);
            }
            Syntax::Number => {
                self.scan_int();
            }
            // tex.web § 1377: the words after it are in that language.
            Syntax::SetLanguage => {
                self.scan_int();
                if let Some(n) = self.natural.as_mut() {
                    n.para.language = None;
                }
            }
            Syntax::Dimen => {
                self.scan_dimen();
            }
            Syntax::Glue => {
                self.scan_glue(false);
            }
            Syntax::Fraction { delims, dimen } => {
                let luatex = self.out.plugins.engine.has_luatex();
                if delims {
                    self.scan_delimiter();
                    self.scan_delimiter();
                }
                if dimen {
                    if luatex {
                        self.scan_keywords(&[], &["exact", "norule"], &[]);
                    }
                    self.scan_dimen();
                }
            }
            Syntax::Interaction(mode) => {
                let sym = self.intern("interactionmode");
                self.env.set_value(sym, Value::Int(mode.into()), true);
            }
            Syntax::GeneralText if self.name(self.env.identity(by)) == "mark" => {
                let text = self.expanded_general_text();
                self.note_mark(Some(0), text, span);
            }
            Syntax::GeneralText => {
                let text = self.read_general_text();
                if self.name(self.env.identity(by)) == "pdfsetmatrix" {
                    crate::analysis::observe::set_matrix(self, &text);
                }
            }
            Syntax::Hyphenation { patterns } => {
                // § 960: an error skips the text as an absorbed one, which no file may end in.
                if patterns && self.no_format() && self.engine_value(crate::engine::hyph::TRIE) == Value::Int(1) {
                    self.mode_error(span, "Too late for \\patterns".into());
                    self.read_general_text();
                    return;
                }
                // tex.web §§ 935, 960: no `scanner_status`, so a file may end within the text.
                let text = self.read_general_text_absorbing();
                // tex.web § 1252: only INITEX loads patterns, as a run without a format is one.
                if patterns && !self.no_format() && !self.out.plugins.engine.has_luatex() {
                    self.mode_error(span, "Patterns can be loaded only by INITEX".into());
                } else {
                    self.store_hyphenation(patterns, text);
                }
            }
            // `\marks`, the only command of this syntax.
            Syntax::NumberText => {
                let class = self.scan_named(Names::Marks, span);
                let text = self.expanded_general_text();
                self.note_mark(class, text, span);
            }
            Syntax::FontText => {
                self.scan_font_ident();
                self.read_general_text();
            }
            Syntax::TwoTexts => {
                self.read_general_text();
                self.read_general_text();
            }
            // `\pdfnoligatures`, `\ignoreligaturesinfont`: what a word then measures is not followed.
            Syntax::Font { ligatures } => match self.scan_font_ident() {
                Some(0) => {}
                Some(_) if !ligatures => {}
                Some(font) => self.set_font_field(font, Key::Static("letterspace"), Value::Unknown),
                None => self.note_gap("unknown-font", by, span),
            },
            Syntax::Token => {
                let token = self.next_token();
                if let Some(par) = token.filter(|_| self.name(self.env.identity(by)) == "partokenname")
                    && par.cs().is_some()
                {
                    self.set_engine("par", Value::Toks([par].into()), true);
                    self.sync_par();
                }
            }
            Syntax::Internal => {
                self.the_tokens(span);
            }
            Syntax::BoxSpec => {
                if self.scan_keyword("to") || self.scan_keyword("spread") {
                    self.scan_dimen();
                }
            }
            Syntax::RuleSpec => {
                self.scan_rule_spec();
            }
            // tex.web § 1241: the box is scanned in `box_context`
            // `box_flag` (or `global_box_flag`), and an `\afterassignment`
            // token is read once it has begun.
            Syntax::SetBox => {
                let register = self.scan_box_number();
                // An unpinned number names a register in the interval its scan left.
                let within = match register {
                    Some(_) => None,
                    // At most two intervals are kept: the first, and the hull of the rest.
                    None => self.take_index().and_then(|mut parts| {
                        parts.sort_by_key(|p| p.lo);
                        let first = parts.first()?;
                        let rest = parts.get(1..).filter(|r| !r.is_empty()).unwrap_or(&parts[..1]);
                        let lo = rest.iter().map(|p| p.lo).min()?;
                        let hi = rest.iter().map(|p| p.hi).max()?;
                        Some([(first.lo, first.hi), (lo, hi)])
                    }),
                };
                self.scan_optional_equals();
                let either = self.prefixes.either;
                let mut global = self.take_global();
                // The box ends long after this command: a path per scope, else a register that may be written.
                let parted = !either
                    || self.split(self.unknown, span, 2, |_, arm| {
                        global = arm == 0;
                        true
                    });
                let (register, global, within) = match (parted, register) {
                    (true, _) => (register, global, within),
                    (false, Some(n)) => (None, true, Some([(n, n); 2])),
                    (false, None) => (None, true, within),
                };
                self.scan_box(crate::engine::mode::BoxContext::Set { register, global, within }, span);
            }
            Syntax::VSplit => {
                self.scan_named(Names::Register, span);
                self.scan_keyword("to");
                self.scan_dimen();
            }
            // tex.web §§ 1351, 1374: now after `\immediate`, else a whatsit run at shipout.
            Syntax::OpenOut | Syntax::CloseOut => {
                let immediate = std::mem::take(&mut self.prefixes.immediate);
                let stream = match syntax {
                    Syntax::OpenOut => self.scan_stream(by, Names::OutStream, span),
                    // tex.web § 1350 takes any number, LuaTeX one of its files
                    _ if self.out.plugins.engine.has_luatex() => self.scan_named(Names::OutStream, span),
                    _ => self.scan_int(),
                };
                let name = matches!(syntax, Syntax::OpenOut).then(|| {
                    self.scan_optional_equals();
                    self.read_file_name()
                });
                if let Some(command) = name.as_ref().and_then(|n| n.strip_prefix('|')) {
                    self.program(command, "|", span);
                }
                match (immediate, name) {
                    (true, name) => self.open_or_close(stream, name.as_deref()),
                    (false, Some(name)) => self.defer(Whatsit::Open(stream, name)),
                    (false, None) => self.defer(Whatsit::Close(stream)),
                }
            }
            Syntax::FamilyFont => {
                let family = self.scan_named(Names::Family, span);
                self.scan_optional_equals();
                let font = self.scan_font_ident();
                let global = self.take_global();
                let name = self.name(by).to_string();
                match family {
                    Some(family) => {
                        if self.family_font(by, family) != font || font.is_none() {
                            self.family_changes(global);
                        }
                        let value = font.map_or(Value::Unknown, |f| Value::Int(f.into()));
                        self.set_engine(&format!("{name}.{family}"), value, global);
                    }
                    // Any family may be the one assigned.
                    None => {
                        self.family_changes(global);
                        self.weaken_engine(&format!("{name}."), global)
                    }
                }
                if self.out.plugins.engine.has_luatex() {
                    let size = (0..3).find(|&s| self.size_font(s) == self.env.identity(by));
                    self.fixup_math_params(size.unwrap_or(0), family, font, global);
                }
            }
            Syntax::CopyFont { amount } => {
                let Some(name_cs) = self.read_r_token() else { return };
                // pdftex.web `new_letterspaced_font`: the name is the null font while its operands are scanned.
                if amount {
                    let prefixes = self.prefixes;
                    self.define(name_cs, Meaning::Primitive(Primitive::FontIdent(0)), by, DefMode::Declare, span);
                    self.prefixes = prefixes;
                }
                self.scan_optional_equals();
                let font = self.scan_font_ident();
                // pdftex.web `letter_space_font`: the amount is kept within a thousandth's thousand.
                let amount = amount.then(|| self.scan_int().map(|e| e.clamp(-1000, 1000)));
                // pdftex.web `letter_space_font`: each width grows by the TFM quad
                // times amount/1000; pdfTeX copies no letterspaced font, so that is unknown.
                let add = font.map(|f| match (self.letterspace(f), amount) {
                    (Some(_), _) => None,
                    (None, None) => Some(0),
                    (None, Some(e)) => {
                        let quad = self.file_metrics(f).zip(self.font_size(f)).and_then(|(m, z)| m.param(6, z));
                        quad.zip(e).map(|(q, e)| crate::engine::scan::round_xn_over_d(q, e, 1000))
                    }
                });
                let copy = font.and_then(|font| self.copy_font(font));
                if let (Some(copy), Some(add)) = (copy, add)
                    && add != Some(0)
                {
                    self.set_font_field(copy, Key::Static("letterspace"), add.map_or(Value::Unknown, Value::Dimen));
                }
                // A copy of a font satex could not name is no font it
                // knows, and not `\nullfont` either.
                let Some(copy) = copy else {
                    self.define(name_cs, Meaning::Unknown, by, DefMode::Declare, span);
                    return;
                };
                if let Some(e) = amount {
                    let value = e.map_or(Value::Unknown, Value::Int);
                    self.set_font_field(copy, Key::Static("expanded"), value);
                }
                self.name_font(copy, name_cs);
                self.define(name_cs, Meaning::Primitive(Primitive::FontIdent(copy)), by, DefMode::Declare, span);
            }
            Syntax::UMathCharDef { num } => {
                let Some(name) = self.read_r_token() else { return };
                self.relax_while_scanned(name);
                self.scan_optional_equals();
                let code = if num { self.scan_int() } else { self.scan_umath_char() };
                // `\Umathcharnumdef` range-checks its packed code the way
                // `\Umathcodenum` does, and recovers the same way.
                let named = self.env.identity(by);
                let code = match self.limit_of(named).filter(|_| num) {
                    Some(limit) => match self.limited(named, name, limit, code, span) {
                        Some(stored) => stored.as_int(),
                        None => code,
                    },
                    None => code,
                };
                let Some(code) = code else {
                    self.define(name, Meaning::Unknown, by, DefMode::Declare, span);
                    return;
                };
                let meaning = Meaning::Register(RegKind::UMathChar, code as u16);
                let global = self.prefixes.global;
                self.define(name, meaning, by, DefMode::Declare, span);
                self.env.set_value(name, Value::Int(code), global);
            }
            Syntax::SetFontId => {
                let font = self.scan_int();
                // LuaTeX sets the font in its group, whatever the prefix or `\globaldefs` (probed).
                self.take_global();
                // The how-manyth font loaded, as `\fontid` counts.
                let count = self.font_count().map(i64::from);
                let known = font.and_then(|k| match k {
                    0 => Some(0),
                    k => (1..=count?).contains(&k).then(|| self.engine_int(&format!("fontat.{k}")))?,
                });
                self.set_engine("font", known.map_or(Value::Unknown, Value::Int), false);
            }
            Syntax::Numbers(n) => {
                for _ in 0..n {
                    self.scan_int();
                }
            }
            Syntax::MathAccent if self.out.plugins.engine.has_luatex() => {
                // texmath.c `math_ac`
                let both = self.scan_keyword("both");
                let _ = both || ["bottom", "top", "overlay"].iter().any(|k| self.scan_keyword(k));
                for _ in 0..1 + usize::from(both) {
                    self.scan_keyword("fixed");
                    for _ in 0..3 {
                        self.scan_int();
                    }
                }
                if self.scan_keyword("fraction") {
                    self.scan_int();
                }
                self.await_math_operand(span);
            }
            Syntax::MathAccent => {
                while ["fixed", "bottom"].iter().any(|k| self.scan_keyword(k)) {}
                for _ in 0..3 {
                    self.scan_int();
                }
                self.await_math_operand(span);
            }
            Syntax::FileName => {
                self.read_file_name();
            }
            // XeTeX reference, "Encodings": of the lines to come of this file, or of the files opened from now on.
            Syntax::InputEncoding { default } => {
                let name = self.read_file_name();
                match (Foreign::encoding(&name), default) {
                    (how, true) => {
                        let how = how.map_or(0, |h| if h == Foreign::Bytes { 1 } else { 2 });
                        self.set_engine(DEFAULT_ENCODING, Value::Int(how), true);
                    }
                    (Some(how), false) => self.read_foreign(how, false, by, span),
                    (None, false) => {}
                }
            }
            // XeTeX reference, "Graphics".
            Syntax::PicFile => {
                self.read_file_name();
                self.scan_keywords(
                    &["width", "height", "rotated"],
                    &["crop", "media", "bleed", "trim", "art"],
                    &["page", "scaled", "xscaled", "yscaled"],
                );
            }
            Syntax::FontExpand => {
                self.scan_font_ident();
                let [_, shrink, _] = [(); 3].map(|()| self.scan_int());
                self.scan_keyword("autoexpand");
                // The most any font's characters shrink, in thousandths: a line's least width
                // ([`Machine::stuck_part`]).
                let most = shrink
                    .zip(self.fixed_engine_int("fontexpand"))
                    .map_or(Value::Unknown, |(s, m)| Value::Int(s.max(m)));
                self.set_engine("fontexpand", most, true);
            }
            Syntax::ReadLine => self.read_line_verbatim(by, span),
            Syntax::PdfAnnot => {
                if self.scan_keyword("reserveobjnum") {
                    return;
                }
                if self.scan_keyword("useobjnum") {
                    self.scan_int();
                }
                self.scan_rule_spec();
                let annotation = self.read_general_text();
                crate::analysis::observe::pdf_action(self, &annotation, span);
            }
            Syntax::PdfStartLink => {
                if self.pdf_nesting(by, span) {
                    return;
                }
                self.scan_rule_spec();
                self.scan_attr();
                self.scan_action(span);
            }
            Syntax::PdfDest => {
                if self.scan_keyword("struct") && self.scan_positive("struct identifier", span).is_none() {
                    return;
                }
                let Some(name) = self.scan_id(span) else { return };
                if let Some(name) = name {
                    crate::analysis::observe::record_pdf(self, &name, "dest", span);
                }
                match self.scan_which(&["xyz", "fitbh", "fitbv", "fitb", "fith", "fitv", "fitr", "fit"]) {
                    (Some(0), _) => {
                        if self.scan_keyword("zoom") {
                            self.scan_int();
                        }
                    }
                    (Some(6), _) => _ = self.scan_rule_spec(),
                    (Some(_), _) => {}
                    (None, sure) => _ = self.pdf_refuses(sure, "destination type missing", span),
                }
            }
            Syntax::PdfOutline => {
                self.scan_attr();
                if self.scan_action(span).is_none() {
                    return;
                }
                if self.scan_keyword("count") {
                    self.scan_int();
                }
                self.read_general_text();
            }
            Syntax::PdfThread => {
                self.pdf_nesting(by, span);
                self.scan_rule_spec();
                self.scan_attr();
                self.scan_id(span);
            }
            Syntax::PdfXForm => {
                self.scan_attr();
                if self.scan_keyword("resources") {
                    self.read_general_text();
                }
                let n = self.scan_box_number();
                let dims = self.box_dims(n).map(|d| d.known());
                self.fetch_box(n, true);
                // pdfTeX numbers forms in its object table, LuaTeX with the images.
                if self.out.plugins.engine.has_luatex() {
                    self.save_resource("box", dims);
                }
            }
            Syntax::PdfXImage => {
                let spec = self.scan_rule_spec();
                self.scan_attr();
                let mut page = Some(1);
                if self.scan_keyword("named") {
                    self.read_general_text();
                    page = None;
                } else if self.scan_keyword("page") {
                    page = self.scan_int();
                }
                if self.scan_keyword("colorspace") {
                    self.scan_int();
                }
                // The pdfTeX manual: the crop box unless `\pdfpagebox` or a
                // keyword names another (1 media, 2 crop).
                let boxes = ["mediabox", "cropbox", "bleedbox", "trimbox", "artbox"];
                let param = self.intern("pdfpagebox");
                let mut which = match self.env.get(param) {
                    None => Some(0),
                    Some(_) => self.env.value(param).as_int().map(|n| n.max(0) as usize),
                };
                if let Some(k) = boxes.iter().position(|b| self.scan_keyword(b)) {
                    which = Some(k + 1);
                }
                // pdfTeX reads the file name as an expanded general text.
                let file = self.read_general_text();
                let file = self.expand_tokens(file.into());
                let name = self.text_of(&file);
                let path = crate::analysis::observe::image(self, &name, span);
                let which = match which {
                    Some(1) => Some("media"),
                    Some(0 | 2) => Some("crop"),
                    _ => None,
                };
                let pdf = path.as_ref().is_some_and(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("pdf")));
                // A PDF file this run made through `\write18` is what the
                // engine reads, not what was on disk before.
                let produced = self.produced_page(&crate::engine::source::file_name(&name));
                // Logged, as every file the run reads (`crate::project::overlay::log`).
                let read = |p: std::path::PathBuf| crate::project::overlay::read_bytes(&p).ok();
                let size = match pdf {
                    _ if produced.is_some() => {
                        produced.flatten().filter(|_| page == Some(1) && spec == [None; 3] && which.is_some())
                    }
                    true => path
                        .filter(|_| spec == [None; 3])
                        .zip(which)
                        .zip(page)
                        .and_then(|((p, w), n)| crate::engine::pdfbox::page_box(&read(p)?, w, n)),
                    // A PNG or JPEG: its pixels at its resolution, else at
                    // `\pdfimageresolution`.
                    false => {
                        let param = self.intern("pdfimageresolution");
                        let dpi = self.env.value(param).as_int();
                        path.filter(|_| spec == [None; 3])
                            .zip(dpi)
                            .and_then(|(p, dpi)| crate::engine::pdfbox::raster_size(&read(p)?, dpi))
                    }
                };
                // pdfTeX numbers images from 1 and keeps their sizes for
                // `\pdfrefximage`.
                let pages = if pdf { Value::Unknown } else { Value::Int(1) };
                self.set_engine("resource.pages", pages, true);
                let n = self.save_resource("image", [size.map(|s| s.0), size.map(|s| s.1), Some(0)]);
                if let Some(n) = n {
                    self.set_engine(&format!("ximage.{n}.name"), Value::Toks(file.into()), true);
                }
            }
            Syntax::PdfColorStack => {
                let stack = self.scan_int();
                let op = if self.scan_keyword("push") {
                    let color = self.read_general_text();
                    crate::analysis::observe::color_literal(self, Some((&color, true)), span);
                    crate::analysis::facts::StackOp::Push
                } else if self.scan_keyword("pop") {
                    crate::analysis::observe::color_literal(self, None, span);
                    crate::analysis::facts::StackOp::Pop
                } else if self.scan_keyword("set") {
                    let color = self.read_general_text();
                    crate::analysis::observe::color_literal(self, Some((&color, false)), span);
                    crate::analysis::facts::StackOp::Set
                } else {
                    // `current` takes no general text (pdfTeX manual § 4.19):
                    // it re-issues the stack's own color, not a new one.
                    self.scan_keyword("current");
                    crate::analysis::facts::StackOp::Current
                };
                crate::analysis::observe::color_stack(self, stack, op, span);
            }
            Syntax::PdfCatalog => {
                let entries = self.read_general_text();
                crate::analysis::observe::pdf_action(self, &entries, span);
                if self.scan_keyword("openaction") {
                    self.scan_action(span);
                }
            }
        }
    }

    /// tex.web § 1160 (`scan_delimiter`): a character, or `\delimiter` and
    /// its 27-bit code. Its 24-bit delimiter code (small and large variant), where known.
    pub(crate) fn scan_delimiter(&mut self) -> Option<i64> {
        loop {
            let token = self.next_non_blank_x_token()?;
            let sym = token.cs().or_else(|| self.active_cs(token));
            if sym.is_some_and(|s| self.is_unknown_marker(s)) {
                return None;
            }
            let meaning = sym.map(|s| self.env.meaning(s));
            let c = match (meaning, token.tok) {
                (Some(Meaning::Primitive(Primitive::Relax)), _) => continue,
                (Some(Meaning::Primitive(Primitive::Command(Syntax::Number))), _)
                    if self.name(self.env.identity(sym?)) == "delimiter" =>
                {
                    return self.scan_named(Names::Delimiter, token.span).map(|v| v & 0xff_ffff);
                }
                (Some(Meaning::Unknown), _) => return None,
                (Some(Meaning::Char(c, Catcode::Letter | Catcode::Other)), _) => Some(c),
                (None, Tok::Chr(c, Catcode::Letter | Catcode::Other)) => Some(c),
                _ => None,
            };
            let code = match c {
                Some(c) => self.char_code_known(crate::engine::builtins::CodeTable::Delimiter, c)?,
                None => -1,
            };
            if code >= 0 {
                return Some(code);
            }
            // tex.web § 1161: "Missing delimiter (. inserted)", the token read
            // again, the delimiter null.
            self.unread(token);
            self.diagnose(
                crate::analysis::facts::Severity::Warning,
                "missing-delimiter",
                token.span,
                "missing delimiter (. inserted)".into(),
            );
            return Some(0);
        }
    }

    /// tex.web § 463 (`scan_rule_spec`), which pdfTeX's commands share.
    /// The width, height and depth a rule specification gives, the last
    /// one of each keyword winning; `None` where not given.
    pub(crate) fn scan_rule_spec(&mut self) -> [Option<Option<i64>>; 3] {
        let mut spec = [None; 3];
        while let Some(k) = ["width", "height", "depth"].iter().position(|k| self.scan_keyword(k)) {
            spec[k] = Some(self.scan_dimen());
        }
        spec
    }

    fn scan_attr(&mut self) {
        if self.scan_keyword("attr") {
            self.read_general_text();
        }
    }

    /// pdfTeX ends the run at a fault in what a PDF command reads (pdftex.web `pdf_error`), as LuaTeX does.
    /// Where unknown text may have held what is missing (`sure` is not), the run may end.
    fn pdf_refuses(&mut self, sure: bool, fault: &str, span: Span) -> Option<()> {
        let text = match self.out.plugins.engine.has_luatex() {
            true => format!("error: (pdf backend): {fault}"),
            false => format!("pdfTeX error (ext1): {fault}"),
        };
        if sure {
            self.fatal_error("misused-command", text, span);
            return None;
        }
        self.possible_tex_error(&text, span);
        Some(())
    }

    /// Which of `keywords` comes next, `None` where none does, and whether that is known.
    fn scan_which(&mut self, keywords: &[&str]) -> (Option<usize>, bool) {
        let outer = std::mem::take(&mut self.scratch.scan_doubt);
        let found = keywords.iter().position(|k| self.scan_keyword(k));
        let doubt = std::mem::replace(&mut self.scratch.scan_doubt, outer);
        self.scratch.scan_doubt |= doubt;
        (found, !doubt)
    }

    /// A number that must be above 0.
    fn scan_positive(&mut self, what: &str, span: Span) -> Option<()> {
        let read = self.scan_number().map(crate::engine::value::Num::exact).or_else(|| self.abs.take());
        match read {
            Some(n) if n.hi <= 0 => self.pdf_refuses(true, &format!("{what} must be positive"), span),
            Some(n) if n.lo <= 0 && n.is_bounded() => {
                self.pdf_refuses(false, &format!("{what} must be positive"), span)
            }
            _ => Some(()),
        }
    }

    /// The pdfTeX manual's `num ⟨integer⟩` or `name ⟨general text⟩`, the name in the latter. `None`: the run ended.
    fn scan_id(&mut self, span: Span) -> Option<Option<Vec<Token>>> {
        match self.scan_which(&["name", "num"]) {
            (Some(0), _) => return Some(Some(self.read_general_text())),
            (Some(_), _) => self.scan_positive("num identifier", span)?,
            (None, sure) => self.pdf_refuses(sure, "identifier type missing", span)?,
        }
        Some(None)
    }

    /// The pdfTeX manual's ⟨action spec⟩ (pdftex.web `scan_action`). A tagged PDF's `goto` names its structure
    /// destination first: `struct` and an identifier, or a text with `file`. `None`: the run ended.
    fn scan_action(&mut self, span: Span) -> Option<()> {
        let goto = match self.scan_which(&["user", "goto", "thread"]) {
            (Some(0), _) => {
                let action = self.read_general_text();
                crate::analysis::observe::pdf_action(self, &action, span);
                return Some(());
            }
            (Some(kind), _) => kind == 1,
            (None, sure) => return self.pdf_refuses(sure, "action type missing", span),
        };
        let file = self.scan_keyword("file");
        if file {
            self.read_general_text();
        }
        if self.scan_keyword("struct") {
            if !goto {
                self.pdf_refuses(true, "only GoTo action can be used with `struct'", span)?;
            }
            if file {
                self.read_general_text();
            } else {
                self.scan_id(span)?;
            }
        }
        match self.scan_which(&["page", "name", "num"]) {
            (Some(0), _) => {
                if !goto {
                    self.pdf_refuses(true, "only GoTo action can be used with `page'", span)?;
                }
                self.scan_positive("page number", span)?;
                self.read_general_text();
            }
            (Some(1), _) => {
                let name = self.read_general_text();
                if goto && !file {
                    crate::analysis::observe::record_pdf(self, &name, "goto", span);
                }
            }
            (Some(_), _) => {
                if goto && file {
                    self.pdf_refuses(true, "`goto' option cannot be used with both `file' and `num'", span)?;
                }
                self.scan_positive("num identifier", span)?;
            }
            (None, sure) => self.pdf_refuses(sure, "identifier type missing", span)?,
        }
        if self.scan_which(&["newwindow", "nonewwindow"]).0.is_some() && !(goto && file) {
            let fault = "`newwindow'/`nonewwindow' must be used with `goto' and `file' option";
            self.pdf_refuses(true, fault, span)?;
        }
        Some(())
    }

    /// A new font, never shared, numbered by the font it copies.
    fn copy_font(&mut self, font: u32) -> Option<u32> {
        let (copy, _) = self.font_place(&format!("{font} copied"), |_, _| false)?;
        self.font_added(copy);
        for field in ["name", "size", "dsize", "request", "native", "exists", "params", "hyphenchar", "skewchar"] {
            let value = self.font_field(font, field);
            self.set_font_field(copy, field, value);
        }
        Some(copy)
    }

    /// e-TeX's `\readline⟨n⟩to⟨cs⟩` (etex_man § 3.2): the line as characters
    /// of category 12, a space as 10, with the `\endlinechar` at its end.
    fn read_line_verbatim(&mut self, by: Sym, span: Span) {
        (self.prefixes.long, self.prefixes.outer, self.prefixes.protected) = (false, false, false);
        let stream = self.scan_int();
        self.scan_keyword("to");
        let Some(name) = self.read_r_token() else { return };
        self.pin_stream(stream, by, Some(span));
        self.load_stream(stream, by, span);
        let open = self.stream_open(stream);
        if open != Some(true) {
            // tex.web § 484: a stream that is not open is the terminal; a
            // number satex could not pin down may name an open stream
            // instead, so it never ends the job.
            if open == Some(false) && self.terminal_read_is_fatal(span) {
                return;
            }
            self.define(name, Meaning::Unknown, by, DefMode::Declare, span);
            return;
        }
        let stream = stream.expect("an open stream has a number");
        let mut line = self.take_stream_line(stream).unwrap_or_default();
        let sym = self.intern_static("endlinechar");
        let end_line = self.env.value(sym).as_int();
        if let Some(Ok(c)) = end_line.map(u8::try_from) {
            line.push(char::from(c));
        }
        let mut body = self.text_tokens(&line, span);
        // tex.web § 482: the character appended is the one `\endlinechar`
        // names, which is not known.
        if end_line.is_none() {
            let unknown = self.unknown_text(Unk::Any, span);
            body.push(unknown);
        }
        let meaning = self.make_macro(Default::default(), body);
        self.define(name, meaning, by, DefMode::Declare, span);
    }

    // ---- expandable ---------------------------------------------------------

    fn convert(&mut self, convert: Convert, span: Span) -> Vec<Token> {
        use Convert as C;
        let text: Option<String> = match convert {
            // LuaTeX counts its own ε-TeX, 2.2
            C::EtexRevision if self.out.plugins.engine.has_luatex() => Some(".2".into()),
            C::EtexRevision => Some(ETEX_REVISION.into()),
            C::EtexFullVersion => Some("2.2".into()),
            C::PdftexRevision => Some(self.release(Engine::PdfTeX).revision.clone()),
            C::XetexRevision => Some(self.release(Engine::XeTeX).revision.clone()),
            C::FormatName => match self.out.plugins.kernel {
                crate::plugins::Kernel::Latex => Some("lualatex".into()),
                crate::plugins::Kernel::Plain => Some("luatex".into()),
                _ => None,
            },
            C::Ptex(text) => self.ptex_text(text),
            C::LuatexBanner => self.release(Engine::LuaTeX).banner.clone(),
            C::LuatexRevision => Some(self.release(Engine::LuaTeX).revision.clone()),
            C::NoBackend if self.writes_pdf() == Some(false) => Some(String::new()),
            C::NoBackend => {
                let text = "this reads a DVI backend, and the run writes a PDF".into();
                self.diagnose(crate::analysis::facts::Severity::Warning, "misused-command", span, text);
                Some(String::new())
            }
            C::Assign { many } => {
                // The prefixes read so far wait for the command this expands for.
                let prefixes = std::mem::take(&mut self.prefixes);
                self.assign_in_expansion(many);
                self.prefixes = prefixes;
                return Vec::new();
            }
            C::MathStyle => {
                use crate::engine::mode::Modes;
                // ltx `convert` `math_style_code`
                match (self.mode.meets(Modes::ANY_MATH), self.mode.within(Modes::ANY_MATH), *self.natural) {
                    (false, ..) if !self.mode.is_empty() => Some("-1".into()),
                    (_, true, Some(_)) => Some(self.math_style().to_string()),
                    _ => return self.digits_in(crate::engine::value::Num::range(-1, 7), span),
                }
            }
            C::MathCodePart(part) => {
                let c = self.scan_named(Names::Char, span).and_then(crate::engine::tex::char_of);
                let code = c.and_then(|c| self.char_code_known(crate::engine::builtins::CodeTable::Math, c));
                code.map(|code| {
                    let (class, family, slot) = crate::engine::builtins::split_math_code(code, self.out.plugins.engine);
                    [class, family, slot][usize::from(part)].to_string()
                })
            }
            C::FontId => self.scan_font_ident().and_then(|f| self.font_order(f)).map(|k| k.to_string()),
            C::Xetex(crate::engine::builtins::XeQuery::GlyphName) => self.xetex_glyph_name(),
            C::Xetex(query) => match self.xetex_query(query) {
                Some(Value::Toks(_)) => Some(String::new()),
                _ => None,
            },
            C::Uchar { catcode } => return self.uchar(catcode, span),
            C::FontName => self.scan_font_ident().and_then(|f| self.font_name_known(f)),
            C::PdfFontSize => {
                self.scan_font_ident().and_then(|f| self.font_size(f)).map(crate::engine::value::render_dimen)
            }
            C::PdfFontName | C::PdfFontObjNum => {
                self.scan_font_ident();
                None
            }
            // luatex, `scan_pdffeedback`: it reads nothing
            C::Feedback if self.writes_pdf() == Some(false) => {
                let text = "unexpected use of \\pdffeedback".into();
                self.diagnose(crate::analysis::facts::Severity::Warning, "misused-command", span, text);
                Some(String::new())
            }
            C::Feedback => {
                const QUERIES: [(&str, Convert); 7] = [
                    ("fontsize", C::PdfFontSize),
                    ("fontname", C::PdfFontName),
                    ("fontobjnum", C::PdfFontObjNum),
                    ("pageref", C::PageRef),
                    ("xformname", C::XFormName),
                    ("creationdate", C::CreationDate),
                    ("colorstackinit", C::ColorStackInit),
                ];
                if let Some(&(_, query)) = QUERIES.iter().find(|(k, _)| self.scan_keyword(k)) {
                    return self.convert(query, span);
                }
                // `lastobj`, `lastlink`, `lastannot`, `retval`: indices of the object table.
                self.skip_letters();
                let table = crate::engine::value::Num::range(0, crate::engine::value::MAX_DIMEN);
                return self.digits_in(table, span);
            }
            C::StrCmp => {
                let a = self.expanded_general_text();
                let b = self.expanded_general_text();
                let ((pa, ka), (pb, kb)) = (self.known_prefix(&a), self.known_prefix(&b));
                // Two texts whose known beginnings differ compare by them,
                // whatever their unknown rest holds.
                let order = match ka && kb {
                    true => Some(pa.cmp(&pb)),
                    false => pa.chars().zip(pb.chars()).find(|(x, y)| x != y).map(|(x, y)| x.cmp(&y)).or({
                        // A known text that is a proper prefix of the other's known part comes first.
                        // A character spells at least itself, so a text with one is never the empty text.
                        let spells = |t: &[Token]| t.iter().any(|t| matches!(t.tok, Tok::Chr(..)));
                        match (ka, kb) {
                            (true, _) if pb.len() > pa.len() => Some(std::cmp::Ordering::Less),
                            (_, true) if pa.len() > pb.len() => Some(std::cmp::Ordering::Greater),
                            (true, _) if pa.is_empty() && spells(&b) => Some(std::cmp::Ordering::Less),
                            (_, true) if pb.is_empty() && spells(&a) => Some(std::cmp::Ordering::Greater),
                            _ => None,
                        }
                    }),
                };
                // Undecided: one of the three results, one split where it is tested.
                if order.is_none() {
                    let texts = ["-1", "0", "1"].map(|r| {
                        r.chars().map(|c| Token::new(Tok::Chr(c, Catcode::Other), span)).collect::<Rc<[Token]>>()
                    });
                    return vec![self.one_of(texts.into(), span)];
                }
                order.map(|order| {
                    match order {
                        std::cmp::Ordering::Less => "-1",
                        std::cmp::Ordering::Equal => "0",
                        std::cmp::Ordering::Greater => "1",
                    }
                    .into()
                })
            }
            C::EscapeHex => {
                let text = self.expanded_text();
                text.map(|text| crate::engine::source::encode(&text).iter().map(|b| format!("{b:02X}")).collect())
            }
            C::UnescapeHex => (|| {
                let text = self.expanded_text()?;
                let digits: Vec<u32> = text.chars().filter_map(|c| c.to_digit(16)).collect();
                Some(
                    digits
                        .chunks(2)
                        .map(|pair| char::from((pair[0] * 16 + pair.get(1).copied().unwrap_or(0)) as u8))
                        .collect(),
                )
            })(),
            C::EscapeString => {
                let body = self.expanded_general_text();
                let Some(chars) = self.detokenized(&body, span) else { return vec![self.unknown_text(Unk::Any, span)] };
                // each character stands where it was written, as after `\detokenize`
                let escaped = |t: &Token| -> String {
                    let Tok::Chr(c, _) = t.tok else { return String::new() };
                    let bytes = crate::engine::source::encode(c.encode_utf8(&mut [0; 4])).into_owned();
                    let escape = |b| match b {
                        b'(' | b')' | b'\\' => format!("\\{}", b as char),
                        0x21..=0x7e => (b as char).to_string(),
                        _ => format!("\\{b:03o}"),
                    };
                    bytes.into_iter().map(escape).collect()
                };
                return chars.iter().flat_map(|t| self.text_tokens(&escaped(t), t.span)).collect();
            }
            C::EscapeName => (|| {
                let text = self.expanded_text()?;
                Some(
                    crate::engine::source::encode(&text)
                        .iter()
                        .copied()
                        .filter(|b| *b != 0)
                        .map(|b| match b {
                            b'#' | b'(' | b')' | b'<' | b'>' | b'[' | b']' | b'{' | b'}' | b'/' | b'%' => {
                                format!("#{b:02X}")
                            }
                            0x21..=0x7e => (b as char).to_string(),
                            _ => format!("#{b:02X}"),
                        })
                        .collect(),
                )
            })(),
            C::FileSize | C::FileModDate => {
                // web2c drops the quotes a name may carry, and a file the
                // engine cannot find gives the empty string.
                let body = self.expanded_general_text();
                let named = |text: String| crate::engine::source::file_name(&text).replace('"', "");
                let name = self.text_known(&body).map(named);
                // Of a name not known the file may be absent, unless every text it may be finds one.
                if name.is_none() {
                    let texts = self.spelled_bodies(&body).unwrap_or_else(|| vec![Rc::from(body)]);
                    let mut absent = Vec::new();
                    for text in texts {
                        let name = self.text_known(&text).map(named);
                        absent.push(name.map(|name| self.input_bytes(&name) == Some(None)));
                    }
                    if absent.iter().all(|&a| a == Some(true)) {
                        return Vec::new();
                    }
                    if absent.iter().any(|&a| a != Some(false)) {
                        if matches!(convert, C::FileSize) {
                            return vec![Token::new(Tok::Cs(self.unknown_more), span)];
                        }
                        let date = self.unknown_pdf_date(span);
                        return vec![self.one_of(vec![Rc::from(Vec::new()), Rc::from(date)], span)];
                    }
                }
                // A file of the project is under edit: of its size the run knows only whether
                // it is empty and how many digits it has (what `\\IfFileExists` asks, l3file's
                // `\\file_full_name:n`), so an edit there leaves what the run read before the file itself standing.
                // One unknown number per file: l3file compares the sizes it finds by a name with
                // and without `.tex`, which is one file.
                let own = name.as_deref().filter(|_| matches!(convert, C::FileSize)).and_then(|n| self.own_size(n));
                if let Some((class, path)) = own {
                    // `class - 1` digits: all the run knows of the size, unless switched off
                    let (max, digits) = (crate::engine::value::MAX_INT, class as u32 - 1);
                    let known = self.assumes("file_size_digits", |a| a.file_size_digits)
                        && (1..=crate::engine::value::MAX_INT_DIGITS).contains(&digits);
                    let lo = if known { 10i64.pow(digits - 1) } else { 1 };
                    let size = crate::engine::value::Num::range(lo, if known { (lo * 10 - 1).min(max) } else { max });
                    // Named by the path, in digits and dots as every typed number is.
                    let mut hash = std::hash::DefaultHasher::new();
                    std::hash::Hash::hash(&path, &mut hash);
                    let id = format!("0.0.0.{}", std::hash::Hasher::finish(&hash));
                    return if class == 1 { self.text_tokens("0", span) } else { self.digits_of(size, &id, span) };
                }
                // A file on disk the run did not write has a time: read, as its bytes are for the size.
                if let (C::FileModDate, Some(n)) = (convert, name.as_deref())
                    && self.written_text(n).is_none()
                    && let Some(Some(path)) = self.find_input(n)
                {
                    return match self.file_date(&path) {
                        Some(date) => self.text_tokens(&date, span),
                        None => self.unknown_pdf_date(span),
                    };
                }
                let bytes = name.and_then(|name| self.input_bytes(&name));
                match (convert, bytes) {
                    // A file the run made with what it holds unknown.
                    (C::FileSize, None) => {
                        return self
                            .digits_in(crate::engine::value::Num::range(0, crate::engine::value::MAX_INT), span);
                    }
                    (_, Some(None)) => Some(String::new()),
                    (C::FileSize, Some(Some(b))) => Some(b.len().to_string()),
                    // The date of a file the run wrote: its form is known (unknown text
                    // instead lets a parse of it run past its end).
                    _ => return self.unknown_pdf_date(span),
                }
            }
            C::FileDump => {
                let offset = if self.scan_keyword("offset") { self.scan_int() } else { Some(0) };
                let length = if self.scan_keyword("length") { self.scan_int() } else { Some(0) };
                let name = self.expanded_text();
                let bytes = name.and_then(|name| self.input_bytes(&crate::engine::source::file_name(&name))).flatten();
                match (bytes, offset, length) {
                    (Some(bytes), Some(offset), Some(length)) => {
                        let start = (offset.max(0) as usize).min(bytes.len());
                        let end = (start + length.max(0) as usize).min(bytes.len());
                        Some(bytes[start..end].iter().map(|b| format!("{b:02X}")).collect())
                    }
                    _ => None,
                }
            }
            C::MdFiveSum => {
                let file = self.scan_keyword("file");
                let text = self.expanded_text();
                let bytes = match text {
                    Some(text) if file => self.input_bytes(&crate::engine::source::file_name(&text)).flatten(),
                    Some(text) => Some(crate::engine::source::encode(&text).into_owned()),
                    None => None,
                };
                bytes.map(|b| {
                    <md5::Md5 as md5::Digest>::digest(&b).iter().map(|x| format!("{x:02X}")).collect::<String>()
                })
            }
            C::Match => {
                let icase = self.scan_keyword("icase");
                let subcount = if self.scan_keyword("subcount") { self.scan_int() } else { Some(-1) };
                let pattern = self.expanded_text();
                let subject = self.expanded_text();
                return self.pdf_match(icase, subcount, pattern, subject, span);
            }
            C::LastMatch => {
                return match self.scan_int() {
                    Some(n) => self.pdf_last_match(n, span),
                    None => vec![self.unknown_text(Unk::Any, span)],
                };
            }
            // The pdfTeX manual: `\pdfuniformdeviate n` is a number in [0, n)
            // for n > 0 and in (n, 0] for n < 0. Which one is not known, so
            // it is digits typed with that interval.
            C::UniformDeviate => {
                self.side_effects += 1;
                let n = self.scan_int();
                // a package that draws while it loads makes itself an id (tagpdf's namespace): one draw
                // stands for all, or every text with the id in it is unknown
                if let Some(n) = n
                    && self.reading_library()
                    && self.assumes("assume_package_random", |a| a.assume_package_random)
                {
                    let at = self.position_span();
                    let text = "a package drew a random number while it loaded: the draw is assumed to be the middle of its range (`analysis.assume_package_random`)";
                    self.diagnose(crate::analysis::facts::Severity::Assumption, "random-assumed", at, text.into());
                    return self.text_tokens(&(n / 2).to_string(), span);
                }
                return match n {
                    Some(n) if n > 0 => self.digits_in(crate::engine::value::Num::range(0, n - 1), span),
                    Some(n) if n < 0 => self.digits_in(crate::engine::value::Num::range(n + 1, 0), span),
                    Some(_) => self.text_tokens("0", span),
                    None => self.digits_in(crate::engine::value::Num::range(-2_147_483_646, 2_147_483_646), span),
                };
            }
            // pdfTeX: the width of the left margin kern the box's list
            // starts with, past a `\leftskip`; 0pt with none. A line made
            // by the line breaker starts with the one it put there.
            C::LeftMarginKern => {
                let n = self.scan_int();
                let dims = self.box_dims(n);
                let hbox = n.is_some_and(|k| self.box_state(k) == crate::engine::mode::BoxState::HBox);
                match self.box_line(n) {
                    Some(Some((w, h, d, Some(kern), _)))
                        if hbox && dims == [crate::engine::mode::Dim::exact(w), h, d] =>
                    {
                        // No kern prints as `0pt` (pdfTeX's `print("0")`).
                        Some(if kern == 0 { "0pt".into() } else { crate::engine::value::render_dimen(kern) })
                    }
                    _ => None,
                }
            }
            C::Marks(code) => {
                let class = self.scan_named(Names::Marks, span);
                return self.mark_text(code, class, span);
            }
            C::Mark(code) => return self.mark_text(code, Some(0), span),
            C::PageRef | C::XFormName | C::InsertHt | C::MarginKern => {
                self.scan_int();
                None
            }
            C::ImageBBox => {
                self.scan_int();
                self.scan_int();
                None
            }
            C::CreationDate => return self.creation_date(span),
            C::PdftexBanner if let Some(banner) = self.pdftex_banner() => Some(banner),
            C::NormalDeviate | C::PdftexBanner => {
                self.side_effects += 1;
                None
            }
            // The pdfTeX manual: stacks are numbered from 1, 0 being the
            // default color stack.
            C::ColorStackInit => {
                self.scan_keyword("page");
                self.scan_keyword("direct");
                self.read_general_text();
                let next = self.engine_slot_int("colorstacks", "colorstacks").map(|n| n + 1);
                self.set_engine("colorstacks", next.map_or(Value::Unknown, Value::Int), true);
                next.map(|n| n.to_string())
            }
            // run by `primitive_meaning`, which knows the token it was
            C::Primitive => return Vec::new(),
        };
        // What the engine gives and satex cannot know is unknown text.
        match text {
            Some(t) => self.text_tokens(&t, span),
            None => vec![self.unknown_text(Unk::Any, span)],
        }
    }

    /// The pdfTeX manual: `\pdfmatch` is -1 for a pattern that does not
    /// compile (the last match stays), 0 for no match (it is cleared), 1
    /// for a match. `subcount` bounds the groups kept, -1 keeps them all.
    fn pdf_match(
        &mut self,
        icase: bool,
        subcount: Option<i64>,
        pattern: Option<String>,
        subject: Option<String>,
        span: Span,
    ) -> Vec<Token> {
        let (Some(pattern), Some(subject), Some(subcount)) = (pattern, subject, subcount) else {
            self.set_engine(LAST_MATCH_COUNT, Value::Unknown, true);
            return vec![self.unknown_text(Unk::Any, span)];
        };
        // A match takes the pattern's compiled size for each byte of the subject: what they may take together bounds it.
        const WORK: u64 = 1 << 34;
        self.out.steps += (pattern.len() + subject.len()) as u64;
        let most = (WORK / (subject.len() as u64 + 1)).min(10 << 20) as usize;
        let re = match regex::RegexBuilder::new(&pattern).case_insensitive(icase).size_limit(most).build() {
            Ok(re) => re,
            Err(regex::Error::CompiledTooBig(_)) => {
                self.set_engine(LAST_MATCH_COUNT, Value::Unknown, true);
                return vec![self.unknown_text(Unk::Any, span)];
            }
            Err(_) => return self.text_tokens("-1", span),
        };
        let groups: Vec<Option<(usize, String)>> = match re.captures(&subject) {
            None => Vec::new(),
            Some(c) => c.iter().map(|m| m.map(|m| (m.start(), m.as_str().to_string()))).collect(),
        };
        let kept = if subcount < 0 { groups.len() } else { groups.len().min(subcount as usize) };
        self.set_engine(LAST_MATCH_COUNT, Value::Int(kept as i64), true);
        for (i, group) in groups.iter().take(kept).enumerate() {
            let text = match group {
                Some((at, text)) => format!("{at}->{text}"),
                None => NO_MATCH.to_string(),
            };
            self.set_engine(&format!("{LAST_MATCH}{i}"), Value::Toks(Rc::from(self.text_tokens(&text, span))), true);
        }
        self.text_tokens(if groups.is_empty() { "0" } else { "1" }, span)
    }

    /// `\pdflastmatch n`: `⟨position⟩->⟨text⟩` of group `n` of the last
    /// match, `-1->` for a group there is none of.
    fn pdf_last_match(&mut self, n: i64, span: Span) -> Vec<Token> {
        match self.engine_slot_int(LAST_MATCH, LAST_MATCH_COUNT) {
            None => vec![self.unknown_text(Unk::Any, span)],
            Some(count) if n < 0 || n >= count => self.text_tokens(NO_MATCH, span),
            Some(_) => {
                let sym = self.engine_sym_fmt(format_args!("{LAST_MATCH}{n}"));
                match self.env.value(sym) {
                    Value::Toks(text) => text.iter().map(|t| Token::new(t.tok, span)).collect(),
                    _ => vec![self.unknown_text(Unk::Any, span)],
                }
            }
        }
    }

    /// `\Uchar` and XeTeX's `\Ucharcat`: a character token made from its code and category. A code out of range is an error
    /// and 0 (XeTeX's `scan_usv_num`, LuaTeX's `scan_char_num`), a category no token has is one and 12.
    fn uchar(&mut self, catcode: bool, span: Span) -> Vec<Token> {
        const NONE: [Catcode; 5] =
            [Catcode::Escape, Catcode::Eol, Catcode::Ignored, Catcode::Comment, Catcode::Invalid];
        const RANGES: &str = "should be in the ranges 1..4, 6..8, 10..13";
        let taken = |k: i64| u8::try_from(k).ok().and_then(Catcode::from_u8).filter(|cat| !NONE.contains(cat));
        let code = self.scan_named(Names::Char, span);
        let cat = match catcode.then(|| self.scan_int()) {
            None => Some(if code == Some(32) { Catcode::Space } else { Catcode::Other }),
            Some(Some(k)) => Some(taken(k).unwrap_or_else(|| {
                let text = format!("Invalid code ({k}), {RANGES}. 12 is used");
                self.diagnose(crate::analysis::facts::Severity::Warning, "invalid-code", span, text);
                Catcode::Other
            })),
            Some(None) => {
                let may_fail =
                    |n: crate::engine::value::Num| n.is_bounded() && (n.lo..=n.hi).any(|k| taken(k).is_none());
                if self.abs.is_some_and(may_fail) {
                    self.possible_tex_error(&format!("Invalid code, {RANGES}"), span);
                }
                None
            }
        };
        match code.and_then(crate::engine::tex::char_of).zip(cat) {
            Some((c, cat)) => vec![Token::new(Tok::Chr(c, cat), span)],
            None => vec![self.unknown_text(Unk::Any, span)],
        }
    }

    /// ⟨class⟩⟨family⟩⟨slot⟩, packed as the engine packs them.
    fn scan_umath_char(&mut self) -> Option<i64> {
        let (class, family, slot) = (self.scan_int(), self.scan_int(), self.scan_int());
        Some(family? << UMATH_FAMILY_SHIFT | class? << UMATH_CLASS_SHIFT | slot?)
    }

    pub(crate) fn locate_input(&mut self, name: &str) -> Option<std::path::PathBuf> {
        let base = self.base().to_path_buf();
        self.early_tool_file(name);
        let found = self.resolver_mut().resolve(name, crate::engine::builtins::LoadKind::Input, &base);
        found.filter(|path| !self.elsewhere(path))
    }

    /// The file the engine finds by `name`, noted as looked for. `Some(None)` when there is
    /// none, `None` when the run may have written one. Not for a file the run surely wrote.
    pub(crate) fn find_input(&mut self, name: &str) -> Option<Option<std::path::PathBuf>> {
        let facts = self.cfg.limits.facts;
        match self.locate_input(name) {
            Some(path) => {
                self.note_found(&path);
                self.number_sought(&path);
                Some(Some(path))
            }
            None if self.written_text(name).is_some() => None,
            None => {
                // what an installation that has it would read (`\IfFileExists`)
                if !name.trim().is_empty() && self.out.facts.absent.len() < facts {
                    self.out.facts.absent.insert(name.trim().to_string());
                }
                if !name.trim().is_empty() {
                    let at = self.base().join(name.trim());
                    self.number_sought(&at);
                }
                Some(None)
            }
        }
    }

    /// Notes a file the engine found, while the facts are below `limits.facts`.
    pub(crate) fn note_found(&mut self, path: &std::path::Path) {
        if self.out.facts.found.len() < self.cfg.limits.facts {
            self.out.facts.found.insert(path.display().to_string());
        }
    }

    /// The bytes of the file the engine finds by `name`: what this run wrote
    /// to it, else what is on disk. `Some(None)` when there is none, `None`
    /// when the run wrote it with what it holds unknown or the file is there and cannot be read.
    pub(crate) fn input_bytes(&mut self, name: &str) -> Option<Option<Vec<u8>>> {
        if let Some(Some(text)) = self.written_text(name) {
            return Some(Some(crate::engine::source::encode(&text).into_owned()));
        }
        let path = self.find_input(name)?;
        let Some(path) = path else { return Some(None) };
        match self.read_for_bytes(&path) {
            Ok(bytes) => Some(Some(bytes)),
            // Only a missing file is absent: a refused read leaves the bytes unknown.
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some(None),
            Err(_) => None,
        }
    }

    /// A file read for its bytes (`\pdfmdfivesum file`, `\pdffilesize`): a package cache stamps it.
    pub(crate) fn read_for_bytes(&mut self, path: &std::path::Path) -> std::io::Result<Vec<u8>> {
        self.out.facts.raw_read.insert(path.display().to_string());
        self.note_opened(&path.display().to_string());
        crate::project::overlay::read_bytes(path)
    }

    /// For a file of the project found by `name`, whether it is empty (1) or not (2)
    /// ([`crate::project::overlay::sized`]), and its path. `None` for any other file, and one the run wrote.
    fn own_size(&mut self, name: &str) -> Option<(u64, std::path::PathBuf)> {
        if self.written_text(name).is_some() {
            return None;
        }
        let path = self.locate_input(name)?;
        let main = self.out.file_path(self.out.main_file)?;
        let own =
            crate::project::paths::within(&crate::project::paths::dir_of(main), &path) && !self.out.build_file(&path);
        if own {
            self.note_outputs();
        }
        if !own || self.outputs.keys().any(|written| path.ends_with(written)) {
            return None;
        }
        self.note_found(&path);
        self.note_sized(&path.display().to_string());
        Some(crate::project::overlay::sized(&path)).filter(|&class| class > 0).map(|class| (class, path))
    }

    /// `\pdfprimitive⟨cs⟩`: the primitive of that name, whatever the name
    /// means now — expanded if it is expandable. pdftex.web: one that does not
    /// expand goes back behind a frozen `\pdfprimitive` (`\string` prints that
    /// name), and the frozen one puts back a token that means it.
    fn primitive_meaning(&mut self, by: Sym, span: Span) {
        // Read as `\noexpand` reads its token (tex.web § 369): the name may stand behind a file's end.
        let scanner = std::mem::replace(&mut self.scanner, crate::analysis::machine::Scanner::Normal);
        let token = self.next_token();
        self.scanner = scanner;
        let Some(token) = token else { return };
        let name = token.cs().map(|sym| self.name(sym).to_string());
        let Some((name, p)) = name.and_then(|n| primitive_named(self.out.plugins.engine, &n).map(|p| (n, p))) else {
            // LuaTeX says so and reads the token again, the others drop it.
            if self.out.plugins.engine.has_luatex() {
                self.unread(token);
                self.diagnose(
                    crate::analysis::facts::Severity::Warning,
                    "misused-command",
                    span,
                    "Missing primitive name".into(),
                );
            }
            return;
        };
        // The frozen copy puts back the primitive itself: it is never frozen again.
        let frozen = if !crate::engine::builtins::expandable(p) && !self.name(by).starts_with(FROZEN) {
            self.unread(token);
            let by = self.name(self.env.identity(by)).to_string();
            self.frozen(&by, Primitive::Convert(crate::engine::builtins::Convert::Primitive), span)
        } else {
            self.frozen(&name, p, span)
        };
        self.unread(frozen);
    }

    // ---- conditionals ---------------------------------------------------------

    /// The conditionals this module adds (see [`Cond`]).
    pub fn eval_extra_condition(&mut self, cond: Cond) -> Option<bool> {
        match cond {
            Cond::FontChar => {
                let font = self.scan_font_ident();
                let c = self.scan_named(Names::Char, self.read_at);
                let (font, c) = (font?, u32::try_from(c?).ok()?);
                // xetex.web `\iffontchar`: a native font has the character
                // when its map gives a glyph other than `.notdef`.
                if let Some(map) = self.native_charmap(font) {
                    return Some(map.glyphs.contains_key(&c));
                }
                self.font_metrics(font).map(|m| m.has_char(c))
            }
            Cond::Direction(direction) => self.direction_is(direction),
            Cond::BoxDirection(direction) => {
                let n = self.scan_int()?;
                self.box_direction_is(n, direction)
            }
            Cond::JapaneseFont { tate } => {
                let font = self.scan_font_ident()?;
                self.japanese_font(font).map(|kind| kind == Some(tate))
            }
            Cond::InCsname => Some(IN_CSNAME.with(Cell::get) > 0),
            Cond::Primitive => {
                let token = self.next_token()?;
                let sym = token.cs()?;
                let name = self.name(sym).to_string();
                let meaning = self.env.meaning(sym);
                Some(primitive_named(self.out.plugins.engine, &name).is_some_and(|p| meaning == Meaning::Primitive(p)))
            }
            _ => None,
        }
    }

    /// `\the` of a font-valued quantity: the font identifier (tex.web § 465).
    pub fn font_identifier(&mut self, p: Primitive, sym: Sym, span: Span) -> Option<Vec<Token>> {
        // tex.web § 465: `\the` of a font gives its identifier. One satex
        // cannot name is some identifier: unknown, never no token at all.
        let unknown = |m: &mut Self| Some(vec![Token::new(Tok::Cs(m.unknown), span)]);
        let font = match p {
            Primitive::FontDef if self.name(self.env.identity(sym)) != "font" => match self.font_named_by(sym) {
                Some(font) => font,
                None => return unknown(self),
            },
            Primitive::FontDef | Primitive::Command(Syntax::CopyFont { .. }) => match self.current_font() {
                Some(font) => font,
                None => return self.current_font_identifiers(span).or_else(|| unknown(self)),
            },
            Primitive::FontIdent(font) => font,
            Primitive::Command(Syntax::FamilyFont) => {
                let font = self.scan_named(Names::Family, span).and_then(|family| self.family_font(sym, family));
                match font {
                    Some(font) => font,
                    None => return unknown(self),
                }
            }
            _ => return None,
        };
        match self.font_cs(font) {
            Some(cs) => Some(vec![Token::new(Tok::Cs(cs), span)]),
            None => unknown(self),
        }
    }

    /// The current font a join left one of a few: a token for one of
    /// their identifiers, which a path parts on where it matters.
    fn current_font_identifiers(&mut self, span: Span) -> Option<Vec<Token>> {
        if self.engine_unpinned("font") {
            return None;
        }
        let slot = self.engine_sym("font");
        let fonts = self.env.get(slot)?.value.exact_ints()?;
        let texts = (fonts.into_iter())
            .map(|font| Some(Rc::from([Token::new(Tok::Cs(self.font_cs(u32::try_from(font).ok()?)?), span)])))
            .collect::<Option<Vec<Rc<[Token]>>>>()?;
        Some(vec![self.one_of(texts, span)])
    }

    /// The identifier font `font` was loaded under.
    fn font_cs(&mut self, font: u32) -> Option<Sym> {
        if font == 0 {
            return Some(self.intern("nullfont"));
        }
        match self.font_field(font, "cs") {
            Value::Toks(cs) => cs.first()?.cs(),
            _ => None,
        }
    }

    /// Keeps `cs` as the identifier of `font`: as a token, which a package cache
    /// writes by its name, not as its number, which only this run's names give.
    fn name_font(&mut self, font: u32, cs: Sym) {
        self.set_font_field(font, "cs", Value::Toks(Rc::from([Token::new(Tok::Cs(cs), Span::default())])));
    }
}

impl Machine<'_> {
    /// The shaping model of a native font loaded by file name, `None` where its sizes are not followed.
    pub(crate) fn native_shaping(&mut self, font: u32) -> Option<Rc<crate::engine::native::Shaping>> {
        let engine = self.out.plugins.engine;
        // LuaTeX: a `[file]` name luaotfload's `define_font` callback reads, which LaTeX's
        // format loads (it then sets `\ver@luaotfload.sty`).
        let native = match engine {
            crate::project::config::Engine::XeTeX => self.font_native(font) == Some(true),
            crate::project::config::Engine::LuaTeX => self.luaotfload_font(font),
            _ => false,
        };
        if font == 0 || !native {
            return None;
        }
        let name = self.font_name(font)?;
        let heights =
            engine != crate::project::config::Engine::XeTeX || self.int_parameter("XeTeXuseglyphmetrics")? > 0;
        let key = (name.clone(), heights);
        if let Some(found) = self.scratch.shapings.get(&key) {
            return found.clone();
        }
        let map = self.native_file(&name);
        let (file, features) = match name.trim_matches('"').strip_prefix("name:") {
            Some(spec) => spec.split_at(spec.find(':').unwrap_or(spec.len())),
            None => name.split_once(']').unwrap_or((&name, "")),
        };
        // XeTeX's `/OT` renderer option is the default; other options are not followed.
        let features = features.strip_prefix("/OT").unwrap_or(features);
        let features = if features.is_empty() { Some("") } else { features.strip_prefix(':') };
        let shaping = map
            .filter(|m| !m.graphite || !file.contains("/GR"))
            .zip(features)
            .and_then(|(m, f)| self.shaping(m, f, engine == crate::project::config::Engine::LuaTeX, heights));
        self.scratch.shapings.insert(key, shaping.clone());
        shaping
    }

    fn shaping(
        &mut self,
        map: Rc<crate::engine::otf::CharMap>,
        features: &str,
        lua: bool,
        heights: bool,
    ) -> Option<Rc<crate::engine::native::Shaping>> {
        let base = self.base().to_path_buf();
        let mapping = |m: &str| {
            let path = self.resolver_mut().font(m, "map", &base)?;
            crate::engine::native::mapping_inputs(&crate::project::overlay::read_to_string(&path).ok()?)
        };
        crate::engine::native::Shaping::new(map, features, lua, heights, mapping).map(Rc::new)
    }

    /// The faces one of which luaotfload opens for a `name:` font (`name:Latin Modern Roman/B:…`): which one it picks by
    /// design size is not followed. Empty where a face it may pick is not read.
    fn named_faces(&mut self, font: u32) -> Vec<Rc<crate::engine::native::Shaping>> {
        if !self.luaotfload_font(font) {
            return Vec::new();
        }
        let Some(name) = self.font_name(font) else { return Vec::new() };
        let Some(spec) = name.trim_matches('"').strip_prefix("name:") else { return Vec::new() };
        let key = spec.to_string();
        if let Some(found) = self.scratch.named_faces.get(&key) {
            return found.clone();
        }
        let features = spec.split_once(':').map_or("", |(_, features)| features);
        let files = self.named_font_files(&name);
        let faces = (files.unwrap_or_default().iter())
            .map(|file| crate::engine::otf::load(file).and_then(|map| self.shaping(map, features, true, true)))
            .collect::<Option<Vec<_>>>()
            .unwrap_or_default();
        self.scratch.named_faces.insert(key, faces.clone());
        faces
    }
}

/// Whether the options of a font name (`[file]/OT:script=hani;mapping=tex-text`) leave the glyphs as the file draws
/// them: `extend`, `slant`, `embolden` and `vertical` do not (XeTeX reference § 1.2), and an option not known may not.
fn keeps_outlines(name: &str) -> bool {
    let options = name.trim_matches('"').rsplit_once(':').map_or("", |(_, options)| options);
    options.split([';', ',']).map(str::trim).filter(|o| !o.is_empty()).all(|o| {
        let key = o.split('=').next().unwrap_or(o).trim();
        o.starts_with(['+', '-']) || matches!(key, "script" | "language" | "mapping" | "color" | "shaper")
    })
}

/// The values an engine quantity can take where satex does not know which: an unknown
/// node type is still one of etex.ch's -1..15, not any word.
fn last_item_range(item: LastItem) -> Option<Value> {
    use LastItem as L;
    // Bounds wide enough for pdfTeX, XeTeX and LuaTeX, whose codes run further than etex.ch's.
    let (lo, hi) = match item {
        // etex.ch: -1 (none) .. 15 (unset)
        L::NodeType => (-1, 63),
        // tex.web §§ 660, 664, 674: up to inf_bad, 1000000 for an overfull box
        L::Badness => (0, 1_000_000),
        // a quarterword (tex.web § 271, LuaTeX's is 16 bits)
        L::GroupLevel => (0, 65_535),
        // etex.ch: 0 (bottom level) .. 16 (math left)
        L::GroupType => (0, 63),
        // etex.ch: a conditional's code, negated in its else part
        L::IfType => (-127, 127),
        L::IfBranch => (-1, 1),
        L::GlueStretchOrder | L::GlueShrinkOrder | L::EtexGlueOrder { .. } => (0, 4),
        L::ShellEscape => (0, 2),
        L::IfLevel | L::InputLineNo | L::ElapsedTime => (0, i64::from(i32::MAX)),
        _ => return None,
    };
    Some(Value::int_range(lo, hi))
}
