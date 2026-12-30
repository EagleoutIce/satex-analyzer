//! //! Box sizes of text in a native font, beside [`crate::engine::tfm`]. A glyph is measured
//! exactly only where the followed lookups reach it (pair kerning, ligatures of certainly-on
//! features). Any other glyph is *loose*: its box is the font's hull, so a size is never one that
//! shaping cannot give.

use crate::engine::mode::Dim;
use crate::engine::otf::CharMap;
use crate::fixed::HashMap;
use std::cell::{OnceCell, RefCell};
use std::rc::Rc;
use ttf_parser::gpos::{PairAdjustment, PositioningSubtable as Pos, SingleAdjustment, ValueRecord};
use ttf_parser::gsub::SubstitutionSubtable as Sub;
use ttf_parser::opentype_layout::{
    ChainedContextLookup, ChainedSequenceRule, ContextLookup, LayoutTable, SequenceLookupRecord, SequenceRule,
};
use ttf_parser::{GlyphId, LazyArray16, Tag};

pub const GLYPH: u32 = 1 << 29;
pub const LOOSE: u32 = 1 << 30;

const DEFAULTS: &[&[u8; 4]] = &[
    b"ccmp", b"locl", b"rlig", b"liga", b"clig", b"calt", b"kern", b"mark", b"mkmk", b"curs", b"dist", b"rclt",
    b"abvm", b"blwm", b"rvrn", b"ltra", b"ltrm",
];
const LUA_CERTAIN: &[&[u8; 4]] = &[b"liga", b"kern"];

pub enum Step {
    Lig(u32),
    Next { left_loose: bool, kern: i64, next: u32 },
}

pub struct GlyphBox {
    pub advance: Option<i64>,
    pub width: Dim,
    pub height: Dim,
    pub depth: Dim,
}

#[derive(Clone, Copy, PartialEq)]
enum On {
    Certain,
    Maybe,
    /// luaotfload's `+tag=n`, the alternate asked for, counted from 0.
    Nth(u16),
}

type LigKey = (u16, usize, u16);

pub struct Shaping {
    map: Rc<CharMap>,
    pairs: Vec<u16>,
    liga: Vec<u16>,
    others: Vec<(u8, u16)>,
    /// `GSUB` lookups of alternates alone, with the one asked for.
    choices: Vec<(u16, u16)>,
    /// luaotfload's `mode=base`: the features change the characters themselves, which math reads.
    base: bool,
    all_loose: bool,
    /// The texts the font's mapping reads.
    mapped: Vec<Vec<u32>>,
    glyph_heights: bool,
    lua: bool,
    harf: bool,
    /// Whether luaotfload's `itlc` is on, `None` where its amount is another.
    itlc: Option<bool>,
    legacy_kern: Option<bool>,
    touched: RefCell<HashMap<u16, bool>>,
    kerns: RefCell<HashMap<(u16, u16), Option<i64>>>,
    ligatures: RefCell<HashMap<LigKey, Option<Option<u32>>>>,
    parts: RefCell<HashMap<u32, Option<Rc<[u16]>>>>,
    meets: RefCell<HashMap<(u16, u16), Option<u16>>>,
    after: RefCell<HashMap<u16, bool>>,
    absorbed: OnceCell<Vec<u8>>,
    bounds: OnceCell<Vec<(i16, i16)>>,
    hull: OnceCell<Option<[(i64, i64); 3]>>,
}

fn tag(s: &str) -> Option<Tag> {
    let b = s.as_bytes();
    (!b.is_empty() && b.len() <= 4).then(|| {
        let mut t = [b' '; 4];
        t[..b.len()].copy_from_slice(b);
        Tag::from_bytes(&t)
    })
}

#[derive(Clone, Copy)]
enum Rule {
    Interval,
    Nearest,
    Single,
}

/// `units` at `size` in a font of `upem` units per em, as `rule` rounds it. XeTeX's single-precision steps are taken in both orders.
fn rounded(units: i64, size: i64, upem: i64, rule: Rule) -> Dim {
    match rule {
        Rule::Interval => scaled((units, units), size, upem),
        Rule::Nearest => {
            let (twice, den) = (2 * units * size + upem, 2 * upem);
            let k = twice.div_euclid(den);
            Dim::range(if twice.rem_euclid(den) == 0 { k - 1 } else { k }, k)
        }
        Rule::Single => {
            let (u, pt, em) = (units as f32, size as f32 / 65536.0, upem as f32);
            let fix = |p: f32| (f64::from(p) * 65536.0 + 0.5) as i64;
            let (a, b) = (fix(u * pt / em), fix(u * (pt / em)));
            Dim::range(a.min(b), a.max(b))
        }
    }
}

fn scaled(units: (i64, i64), size: i64, upem: i64) -> Dim {
    let lo = (units.0 * size).div_euclid(upem);
    let hi = -(-units.1 * size).div_euclid(upem);
    Dim::range(lo, hi)
}

/// Text the default shaper sets glyph by glyph: Latin, Greek without accents, mathematical letters, digits, punctuation,
/// currency signs, symbols (letterlike to arrows), kana and Han with their full-width forms
/// (no marks, ignorables, compatibility characters, signs normalized to another (Ω, K, Å, ⟨, ⟩) or special scripts, as Hangul is one).
fn plain(c: u32) -> bool {
    matches!(c, 0x21..=0x7e | 0xa1..=0xac | 0xae..=0x2af | 0x391..=0x3a9 | 0x3b1..=0x3c9 | 0x1e00..=0x1eff | 0x2010..=0x2027 | 0x2030..=0x205e
        | 0x20a0..=0x20c0 | 0x2100..=0x2125 | 0x2127..=0x2129
        | 0x212c..=0x2328 | 0x232b..=0x2bff
        | 0x3001..=0x3029 | 0x3041..=0x3096 | 0x309b..=0x30ff | 0x3400..=0x4dbf | 0x4e00..=0x9fff
        | 0xff01..=0xff9d | 0x1d400..=0x1d7ff | 0x20000..=0x2a6df | 0x2a700..=0x2ebef | 0x30000..=0x323af)
}

impl Shaping {
    pub fn new(
        map: Rc<CharMap>,
        features: &str,
        lua: bool,
        glyph_heights: bool,
        mut mapping: impl FnMut(&str) -> Option<Vec<Vec<u32>>>,
    ) -> Option<Shaping> {
        let face = map.face()?;
        let raw = face.raw_face();
        if [b"fvar", b"morx", b"kerx", b"trak"].iter().any(|t| raw.table(Tag::from_bytes(t)).is_some()) {
            return None;
        }
        let mut on: HashMap<Tag, On> = HashMap::default();
        for t in DEFAULTS {
            let certain = !lua || LUA_CERTAIN.contains(t);
            on.insert(Tag::from_bytes(t), if certain { On::Certain } else { On::Maybe });
        }
        let (mut script, mut language, mut mapped, mut harf) = (None, None, Vec::new(), false);
        let (mut itlc, mut base) = (Some(true), false);
        for item in features.split([';', ',']).map(str::trim).filter(|s| !s.is_empty()) {
            let (key, value) = item.split_once('=').map_or((item, None), |(k, v)| (k.trim(), Some(v.trim())));
            match (key, value) {
                ("mapping", Some(m)) => mapped.extend(mapping(m)?),
                ("script", Some(s)) => script = Some(tag(s)?),
                ("language", Some(l)) => language = Some(tag(l)?),
                ("mode", Some(mode @ ("node" | "base" | "harf"))) => (harf, base) = (mode == "harf", mode == "base"),
                ("color", _) | ("shaper", Some("ot")) => {}
                // It sets `\fontdimen`s, no glyph (luaotfload-features.lua).
                ("mathfontdimen", _) if lua => {}
                ("+tlig" | "tlig" | "+trep" | "trep", None | Some("yes" | "true")) if lua => {
                    mapped.extend(mapping("tex-text")?)
                }
                (k, v) => {
                    let (name, state) = match (k.as_bytes().first(), v) {
                        (Some(b'+'), None) => (&k[1..], On::Certain),
                        (Some(b'-'), None) => (&k[1..], On::Certain),
                        (_, None | Some("yes" | "true")) => (k, On::Certain),
                        (_, Some("no" | "false")) => (k, On::Certain),
                        (Some(b'+'), Some(n)) if lua => (&k[1..], n.parse().map_or(On::Maybe, On::Nth)),
                        (_, Some(_)) => (k.trim_start_matches('+'), On::Maybe),
                    };
                    let t = tag(name)?;
                    if name == "itlc" {
                        let off = k.starts_with('-') || matches!(v, Some("no" | "false"));
                        itlc = (off || matches!(state, On::Certain)).then_some(!off);
                    }
                    if k.starts_with('-') || matches!(v, Some("no" | "false")) {
                        on.remove(&t);
                    } else {
                        on.insert(t, state);
                    }
                }
            }
        }
        let mut s = Shaping {
            pairs: Vec::new(),
            liga: Vec::new(),
            others: Vec::new(),
            choices: Vec::new(),
            base: lua && base,
            all_loose: false,
            mapped,
            glyph_heights,
            lua,
            harf,
            itlc,
            legacy_kern: None,
            touched: RefCell::default(),
            kerns: RefCell::default(),
            ligatures: RefCell::default(),
            parts: RefCell::default(),
            meets: RefCell::default(),
            after: RefCell::default(),
            absorbed: OnceCell::new(),
            bounds: OnceCell::new(),
            hull: OnceCell::new(),
            map: map.clone(),
        };
        // HarfBuzz reads the legacy `kern` table only where `GPOS` has no `kern` feature.
        let gpos_kern =
            face.tables().gpos.is_some_and(|t| t.features.into_iter().any(|f| f.tag == Tag::from_bytes(b"kern")));
        for (k, table) in [face.tables().gsub, face.tables().gpos].into_iter().enumerate() {
            let Some(table) = table else { continue };
            if table.variations.is_some() {
                s.all_loose = true;
            }
            for (index, state) in lookups(&table, &on, script, language) {
                let Some(lookup) = table.lookups.get(index) else { continue };
                let plain_flags = !lookup.flags.ignore_base_glyphs() && !lookup.flags.ignore_ligatures();
                let kind = |i| {
                    if k == 0 {
                        lookup.subtables.get::<Sub>(i).map(sub_kind)
                    } else {
                        lookup.subtables.get::<Pos>(i).map(pos_kind)
                    }
                };
                let kinds: Vec<u8> = (0..lookup.subtables.len()).filter_map(kind).collect();
                let all = |want: u8| !kinds.is_empty() && kinds.iter().all(|&x| x == want);
                if state == On::Certain && plain_flags && k == 1 && all(PAIR) {
                    s.pairs.push(index);
                } else if state == On::Certain && plain_flags && k == 0 && all(LIGA) {
                    s.liga.push(index);
                } else if let On::Nth(n) = state
                    && k == 0
                    && all(ALTERNATE)
                {
                    s.choices.push((index, n));
                } else {
                    s.others.push((k as u8, index));
                }
            }
        }
        if s.chained() {
            let liga = std::mem::take(&mut s.liga);
            s.others.extend(liga.into_iter().map(|i| (0, i)));
        }
        if !gpos_kern && on.contains_key(&Tag::from_bytes(b"kern")) {
            let simple = face.tables().kern.is_some_and(|k| {
                k.subtables
                    .into_iter()
                    .all(|t| t.horizontal && !t.variable && !t.has_cross_stream && !t.has_state_machine)
            });
            s.legacy_kern = face.tables().kern.map(|_| simple && !lua);
            if !simple && face.tables().kern.is_some() {
                s.all_loose = true;
            }
        }
        Some(s)
    }

    fn chained(&self) -> bool {
        let Some(gsub) = self.map.face().and_then(|f| f.tables().gsub) else { return false };
        let n = self.map.num_glyphs as usize;
        let mut made = vec![false; n];
        for &index in &self.liga {
            let Some(lookup) = gsub.lookups.get(index) else { return true };
            for sub in lookup.subtables.into_iter::<Sub>() {
                let Sub::Ligature(l) = sub else { return true };
                let read = |g: GlyphId| made.get(usize::from(g.0)).copied().unwrap_or(true);
                for set in l.ligature_sets {
                    if set.into_iter().any(|lig| lig.components.into_iter().any(read)) {
                        return true;
                    }
                }
            }
            for sub in lookup.subtables.into_iter::<Sub>() {
                if let Sub::Ligature(l) = sub {
                    for lig in l.ligature_sets.into_iter().flatten() {
                        if let Some(m) = made.get_mut(usize::from(lig.glyph.0)) {
                            *m = true;
                        }
                    }
                }
            }
        }
        false
    }

    fn glyph(&self, t: u32) -> Option<u16> {
        if t & GLYPH != 0 {
            return Some(t as u16);
        }
        self.map.glyphs.get(&(t & !LOOSE)).and_then(|&g| u16::try_from(g).ok())
    }

    fn loose(&self, t: u32) -> bool {
        if t & LOOSE != 0 || self.all_loose {
            return true;
        }
        let c = t & !GLYPH;
        if t & GLYPH == 0 && (!plain(c) || self.mapped.iter().any(|text| *text == [c])) {
            return true;
        }
        let Some(g) = self.glyph(t) else { return true };
        if let Some(&v) = self.touched.borrow().get(&g) {
            return v;
        }
        let v = self.reads(g);
        self.touched.borrow_mut().insert(g, v);
        v
    }

    fn reads(&self, g: u16) -> bool {
        let Some(face) = self.map.face() else { return true };
        let gid = GlyphId(g);
        if face.tables().gdef.and_then(|d| d.glyph_class(gid)) == Some(ttf_parser::gdef::GlyphClass::Mark) {
            return true;
        }
        self.choices.iter().any(|&(i, _)| self.alternate(i, gid, 0).is_some()) || self.read_by_others(gid)
    }

    /// The `n`th alternate `lookup` has for `g`, `g` where it has fewer, `None` where it has none.
    fn alternate(&self, lookup: u16, g: GlyphId, n: u16) -> Option<GlyphId> {
        let lookup = self.map.face()?.tables().gsub?.lookups.get(lookup)?;
        lookup.subtables.into_iter::<Sub>().find_map(|s| {
            let Sub::Alternate(s) = s else { return None };
            Some(s.alternate_sets.get(s.coverage.get(g)?)?.alternates.get(n).unwrap_or(g))
        })
    }

    /// The glyph a math font sets for `c` (font-oto.lua, `basesubstitutions`), `None` where unknown.
    fn math_glyph(&self, c: u32) -> Option<GlyphId> {
        let g = GlyphId(self.glyph(c)?);
        let mut chosen = self.choices.iter().filter_map(|&(i, n)| self.alternate(i, g, n));
        let Some(to) = chosen.next() else { return Some(g) };
        (self.base && chosen.next().is_none()).then_some(to)
    }

    fn read_by_others(&self, gid: GlyphId) -> bool {
        let g = gid.0;
        let Some(face) = self.map.face() else { return true };
        let tables = [face.tables().gsub, face.tables().gpos];
        self.contexts_ask(gid, Ask::Free).is_some()
            || self.others.iter().any(|&(k, i)| {
                let Some(lookup) = tables[usize::from(k)].and_then(|t| t.lookups.get(i)) else { return true };
                (0..lookup.subtables.len()).any(|j| {
                    if k == 0 {
                        lookup.subtables.get::<Sub>(j).is_none_or(|s| match s {
                            Sub::Context(_) | Sub::ChainContext(_) => false,
                            s => s.coverage().contains(gid),
                        })
                    } else {
                        lookup.subtables.get::<Pos>(j).is_none_or(|s| match s {
                            Pos::MarkToBase(_) | Pos::MarkToLigature(_) | Pos::MarkToMark(_) => false,
                            Pos::Context(_) | Pos::ChainContext(_) => false,
                            Pos::Pair(p) => p.coverage().contains(gid) || pair_second(&p, gid),
                            s => s.coverage().contains(gid),
                        })
                    }
                })
            })
            || self.absorbed().get(usize::from(g)).is_none_or(|&b| b & 2 != 0)
    }

    /// The first lookup in use with a contextual rule that may change `g`, by what stands next to it.
    fn contexts_ask(&self, g: GlyphId, ask: Ask) -> Option<u16> {
        let Some(face) = self.map.face() else { return Some(0) };
        let tables = [face.tables().gsub, face.tables().gpos];
        let space = self.map.glyphs.get(&32).and_then(|&g| u16::try_from(g).ok()).map(GlyphId);
        let asked = self.others.iter().filter(|&&(k, i)| {
            let table = tables[usize::from(k)];
            let Some(lookup) = table.and_then(|t| t.lookups.get(i)) else { return false };
            // A lookup that skips letters may read one further away.
            let skips = lookup.flags.ignore_base_glyphs() || lookup.flags.ignore_ligatures();
            let query = Query { g, ask, space, skips, table, gsub: k == 0 };
            (0..lookup.subtables.len()).any(|j| match k {
                0 => match lookup.subtables.get::<Sub>(j) {
                    Some(Sub::Context(c)) => query.context(&c),
                    Some(Sub::ChainContext(c)) => query.chain(&c),
                    _ => false,
                },
                _ => match lookup.subtables.get::<Pos>(j) {
                    Some(Pos::Context(c)) => query.context(&c),
                    Some(Pos::ChainContext(c)) => query.chain(&c),
                    _ => false,
                },
            })
        });
        // `GPOS` applies after all of `GSUB`.
        asked.map(|&(k, i)| if k == 0 { i } else { u16::MAX }).min()
    }

    /// Whether `c` right after `left` makes the font's mapping act on either, or a contextual rule of a lookup before
    /// `until`: one after it finds the ligature the two became.
    fn meet(&self, left: u32, gl: u16, c: u32, gc: u16, until: Option<u16>) -> bool {
        let mapped = self.mapped.iter().any(|text| match left & GLYPH {
            0 => text.windows(2).any(|w| w == [left, c]),
            _ => text.iter().skip(1).any(|&m| m == c),
        });
        let parts = if left & GLYPH == 0 { None } else { self.parts(left) };
        let right = GlyphId(gc);
        mapped
            || [gl].iter().chain(parts.iter().filter_map(|p| p.last())).any(|&l| {
                let first = *self.meets.borrow_mut().entry((l, gc)).or_insert_with(|| {
                    let asks = [(GlyphId(l), Ask::Right(right)), (right, Ask::Left(GlyphId(l)))];
                    asks.into_iter().filter_map(|(g, ask)| self.contexts_ask(g, ask)).min()
                });
                first.is_some_and(|i| until.is_none_or(|until| i < until))
            })
    }

    /// The glyphs the ligature `t` is made of, where one entry of its lookup alone makes it.
    fn parts(&self, t: u32) -> Option<Rc<[u16]>> {
        let of = || {
            let face = self.map.face()?;
            let lookup = face.tables().gsub?.lookups.get(self.lookup_of(t)?)?;
            let mut found = None;
            for sub in lookup.subtables.into_iter::<Sub>() {
                let Sub::Ligature(l) = sub else { return None };
                for g in 0..self.map.num_glyphs as u16 {
                    let Some(set) = l.coverage.get(GlyphId(g)).and_then(|i| l.ligature_sets.get(i)) else { continue };
                    for lig in set.into_iter().filter(|lig| lig.glyph.0 == t as u16) {
                        let parts: Rc<[u16]> = [g].into_iter().chain(lig.components.into_iter().map(|c| c.0)).collect();
                        if found.replace(parts).is_some() {
                            return None;
                        }
                    }
                }
            }
            found
        };
        self.parts.borrow_mut().entry(t).or_insert_with(of).clone()
    }

    fn lookup_of(&self, ligature: u32) -> Option<u16> {
        self.liga.get(((ligature >> 16 & 0x1fff) as usize).checked_sub(1)?).copied()
    }

    /// What `c` makes of the ligature `t`, as the font lists longer ligatures first: `None` nothing, `Some(None)` unknown.
    fn grown(&self, t: u32, c: u16) -> Option<Option<u32>> {
        let parts = self.parts(t);
        let of = |parts: &[u16]| {
            let face = self.map.face()?;
            let lookup = face.tables().gsub?.lookups.get(self.lookup_of(t)?)?;
            for sub in lookup.subtables.into_iter::<Sub>() {
                let Sub::Ligature(l) = sub else { return Some(None) };
                let Some(set) = l.coverage.get(GlyphId(parts[0])).and_then(|i| l.ligature_sets.get(i)) else {
                    continue;
                };
                for lig in set {
                    if lig.glyph.0 == t as u16 {
                        return None;
                    }
                    let mut more = lig.components.into_iter().map(|g| g.0);
                    if parts[1..].iter().chain([&c]).all(|&g| more.next() == Some(g)) {
                        let whole = more.next().is_none();
                        return Some(whole.then(|| t & !0xffff | u32::from(lig.glyph.0)));
                    }
                }
            }
            None
        };
        parts.map_or(Some(None), |parts| of(&parts))
    }

    /// Whether a rule may act on `c` for what stands before it.
    fn reads_before(&self, c: u32) -> bool {
        self.mapped.iter().any(|text| text.iter().skip(1).any(|&m| m == c))
            || self.glyph(c).is_none_or(|g| {
                *self
                    .after
                    .borrow_mut()
                    .entry(g)
                    .or_insert_with(|| self.contexts_ask(GlyphId(g), Ask::AnyLeft).is_some())
            })
    }

    fn absorbed(&self) -> &Vec<u8> {
        self.absorbed.get_or_init(|| {
            let mut out = vec![0; self.map.num_glyphs as usize];
            let Some(gsub) = self.map.face().and_then(|f| f.tables().gsub) else { return out };
            let others = self.others.iter().filter(|&&(k, _)| k == 0).map(|&(_, i)| (i, 2));
            for (i, bit) in self.liga.iter().map(|&i| (i, 1)).chain(others) {
                let Some(lookup) = gsub.lookups.get(i) else { continue };
                for sub in lookup.subtables.into_iter::<Sub>() {
                    if let Sub::Ligature(l) = sub {
                        for set in l.ligature_sets {
                            for lig in set {
                                for c in lig.components {
                                    if let Some(x) = out.get_mut(usize::from(c.0)) {
                                        *x |= bit;
                                    }
                                }
                            }
                        }
                    }
                }
            }
            out
        })
    }

    pub fn step(&self, left: u32, c: u32) -> Step {
        let (ll, lc) = (self.loose(left), self.loose(c));
        let absorbed =
            |c: u32| self.glyph(c).is_none_or(|g| self.absorbed().get(usize::from(g)).is_none_or(|&b| b != 0));
        if ll || lc {
            let next = if lc || absorbed(c) || self.reads_before(c) { c | LOOSE } else { c };
            return Step::Next { left_loose: true, kern: 0, next };
        }
        let (Some(gl), Some(gc)) = (self.glyph(left), self.glyph(c)) else { unreachable!("loose checks the map") };
        let from = if left & GLYPH == 0 { 0 } else { (left >> 16 & 0x1fff) as usize };
        let grown = if left & GLYPH == 0 { None } else { self.grown(left, gc) };
        let lig = grown.or_else(|| {
            *self.ligatures.borrow_mut().entry((gl, from, gc)).or_insert_with(|| self.ligature(gl, from, gc))
        });
        let until = lig.flatten().and_then(|lig| self.lookup_of(lig));
        if self.meet(left, gl, c, gc, until) {
            return Step::Next { left_loose: true, kern: 0, next: c | LOOSE };
        }
        match lig {
            Some(Some(lig)) if !self.loose(lig) => return Step::Lig(lig),
            Some(_) => return Step::Next { left_loose: true, kern: 0, next: c | LOOSE },
            None => {}
        }
        match self.kern(gl, gc) {
            Some(k) => Step::Next { left_loose: false, kern: k, next: c },
            None => Step::Next { left_loose: true, kern: 0, next: c },
        }
    }

    fn ligature(&self, a: u16, from: usize, b: u16) -> Option<Option<u32>> {
        let face = self.map.face()?;
        let gsub = face.tables().gsub?;
        let mut earlier_takes_b = false;
        for (k, &index) in self.liga.iter().enumerate() {
            let lookup = gsub.lookups.get(index)?;
            let subs = || {
                lookup
                    .subtables
                    .into_iter::<Sub>()
                    .filter_map(|s| if let Sub::Ligature(l) = s { Some(l) } else { None })
            };
            // Each subtable covering `a` is tried in turn, and the first matching entry applies.
            for l in subs().filter(|_| k >= from) {
                let Some(i) = l.coverage.get(GlyphId(a)) else { continue };
                // A longer one listed first is what a later letter makes of the shorter ([`Shaping::grown`]).
                let mut longer = false;
                for lig in l.ligature_sets.get(i)? {
                    match lig.components.get(0) {
                        Some(x) if x.0 == b && lig.components.len() == 1 && !earlier_takes_b => {
                            return Some(Some(GLYPH | (k as u32 + 1) << 16 | u32::from(lig.glyph.0)));
                        }
                        Some(x) if x.0 == b => longer = true,
                        None => return Some(None),
                        _ => {}
                    }
                }
                if longer {
                    return Some(None);
                }
            }
            earlier_takes_b |= subs().any(|l| l.coverage.contains(GlyphId(b)));
        }
        None
    }

    fn kern_units(&self, a: u16, b: u16) -> Option<i64> {
        let face = self.map.face()?;
        let (ga, gb) = (GlyphId(a), GlyphId(b));
        let mut sum = 0;
        if let Some(gpos) = face.tables().gpos {
            for &i in &self.pairs {
                let lookup = gpos.lookups.get(i)?;
                let mut found: Option<i64> = None;
                for sub in lookup.subtables.into_iter::<Pos>() {
                    let Pos::Pair(p) = sub else { continue };
                    let Some(v) = pair_value(&p, ga, gb) else { continue };
                    match (found, v?) {
                        (None, v) => found = Some(v),
                        // A zero from a class matrix may hide a later subtable's value.
                        (Some(0), v) if v != 0 => return None,
                        _ => {}
                    }
                    if found != Some(0) {
                        break;
                    }
                }
                sum += found.unwrap_or(0);
            }
        }
        match self.legacy_kern {
            Some(true) => {
                let subs: Vec<_> = face.tables().kern?.subtables.into_iter().collect();
                match subs.as_slice() {
                    [] => {}
                    [t] => sum += i64::from(t.glyphs_kerning(ga, gb).unwrap_or(0)),
                    _ => return None,
                }
            }
            Some(false) => {
                face.tables().kern?.subtables.into_iter().all(|t| t.glyphs_kerning(ga, gb).is_none()).then_some(())?
            }
            None => {}
        }
        Some(sum)
    }

    fn kern(&self, a: u16, b: u16) -> Option<i64> {
        *self.kerns.borrow_mut().entry((a, b)).or_insert_with(|| self.kern_units(a, b))
    }

    pub fn glyph_box(&self, t: u32, size: i64) -> GlyphBox {
        let upem = i64::from(self.map.units_per_em.max(1));
        // A lookup may leave the hull unknown though none applied reads this glyph.
        let hull = self.hull();
        let any = |side: usize, open: bool| {
            let Some((lo, hi)) = hull.map(|h| h[side]) else { return Dim::ANY };
            if open || hi == i64::MAX {
                Dim::range(scaled((lo, 0), size, upem).lo, Dim::ANY.hi)
            } else {
                scaled((lo, hi), size, upem)
            }
        };
        let (Some(g), false) = (self.glyph(t), self.loose(t)) else {
            // HarfBuzz may stack a mark over what comes before.
            let marked = t & GLYPH == 0 && !plain(t & !LOOSE);
            return GlyphBox { advance: None, width: any(0, false), height: any(1, marked), depth: any(2, marked) };
        };
        let mut b = self.sized(g, size);
        if !self.glyph_heights {
            (b.height, b.depth) = (any(1, false), any(2, false));
        }
        b
    }

    fn sized(&self, g: u16, size: i64) -> GlyphBox {
        let adv = i64::from(self.map.advances.get(usize::from(g)).or(self.map.advances.last()).copied().unwrap_or(0));
        let (lo, hi) = self.bounds().get(usize::from(g)).copied().unwrap_or_default();
        let width = self.item(adv, size);
        let bottom = self.extent(lo.into(), size);
        let (height, depth) = (self.extent(hi.into(), size), Dim::range(-bottom.hi, -bottom.lo));
        GlyphBox { advance: Some(adv), width, height, depth }
    }

    /// `glyph_box` of `c` in math, `None` where the glyph is not known.
    pub fn math_box(&self, c: u32, size: i64) -> Option<GlyphBox> {
        let g = self.math_glyph(c)?;
        if self.choices.is_empty() || self.glyph(c) == Some(g.0) && !self.loose(c) {
            return Some(self.glyph_box(c, size));
        }
        let text = self.mapped.iter().any(|text| *text == [c]);
        let base = GlyphId(self.glyph(c)?);
        let known = plain(c) && !text && !self.all_loose && self.glyph_heights;
        (known && !self.read_by_others(base) && !self.read_by_others(g)).then(|| self.sized(g.0, size))
    }

    /// The italic correction of `c` in a math font, `None` without a `MATH` table: TeX's old rules set such a font.
    pub fn math_italic(&self, c: u32, size: i64) -> Option<Dim> {
        let glyph = self.math_glyph(c)?;
        let face = self.map.face()?;
        let italics = face.tables().math?.glyph_info?.italic_corrections;
        let units = italics.and_then(|v| v.get(glyph)).map_or(0, |v| v.value.into());
        Some(if units == 0 { Dim::exact(0) } else { self.item(units, size) })
    }

    /// luaotfload's `font-imp-italics`: the kern of `\/` after `t`. TeX still sees the letters a ligature is made of.
    pub fn italic(&self, t: u32, size: i64) -> Option<i64> {
        let last = if t & GLYPH == 0 { None } else { Some(*self.parts(t)?.last()?) };
        if !self.lua || self.harf || last.is_none() && self.loose(t) {
            return None;
        }
        let g = last.or_else(|| self.glyph(t))?;
        let face = self.map.face()?;
        if !self.itlc? || face.italic_angle() == 0.0 {
            return Some(0);
        }
        let right = face.glyph_bounding_box(GlyphId(g)).map_or(0, |b| i64::from(b.x_max));
        let adv = i64::from(*self.map.advances.get(usize::from(g)).or(self.map.advances.last())?);
        self.extent((right - adv + 20).max(0), size).known()
    }

    pub fn node_box(&self, g: i64, size: i64) -> Option<[Dim; 3]> {
        let g = usize::try_from(g).ok()?;
        let &(lo, hi) = self.bounds().get(g)?;
        let adv = i64::from(*self.map.advances.get(g).or(self.map.advances.last())?);
        let up = |units: i64| if self.glyph_heights { self.extent(units, size) } else { Dim::ANY };
        Some([self.extent(adv, size), up(hi.into()), up(-i64::from(lo))])
    }

    pub fn lua_param(&self, k: usize, size: i64) -> Option<Dim> {
        let em = i64::from(self.map.units_per_em.max(1));
        let space = self.map.glyphs.get(&32).and_then(|&g| self.map.advances.get(g as usize)).map(|&a| i64::from(a));
        let face = self.map.face()?;
        let of = |units: i64, d: i64| rounded(units, size, d * em, Rule::Nearest);
        let flag = face.tables().post.is_some_and(|p| p.is_monospaced);
        let class = face.raw_face().table(Tag::from_bytes(b"OS/2")).and_then(|t| t.get(35)) == Some(&9);
        let rigid = match k {
            7 => !self.harf && (flag || class),
            _ => flag || !self.harf && class,
        };
        let part = |d: i64| Some(if rigid { Dim::exact(0) } else { of(space?, d) });
        Some(match k {
            1 if self.map.italic_angle == 0.0 => Dim::exact(0),
            1 => {
                let x = -self.map.italic_angle.to_radians().tan() * 65536.0;
                Dim::range(x.floor() as i64 - 1, x.ceil() as i64 + 1)
            }
            2 => of(space?, 1),
            3 => part(2)?,
            4 | 7 => part(3)?,
            // `OS/2` from version 2 on names it. Where it is absent or 0, it is the glyph's.
            5 => match face.tables().os2.and_then(|o| o.x_height()).filter(|&h| h != 0) {
                Some(h) => of(h.into(), 1),
                None => match self.map.glyphs.get(&u32::from('x')) {
                    Some(&x) => of(face.glyph_bounding_box(GlyphId(x as u16)).map_or(0, |b| b.y_max.into()), 1),
                    None => Dim::ANY,
                },
            },
            6 => Dim::exact(size),
            _ => return None,
        })
    }

    pub fn lacks(&self, c: u32) -> bool {
        let silent = matches!(c, 0..=0x20 | 0x7f..=0xa0 | 0xad | 0x300..=0x36f | 0x2000..=0x200f | 0x2028..=0x202f
            | 0x205f..=0x206f | 0x3000 | 0xfe00..=0xfe0f | 0xfeff | 0xe0000..);
        !silent && !self.map.glyphs.contains_key(&c) && !self.mapped.iter().flatten().any(|&m| m == c)
    }

    pub fn per_glyph(&self) -> bool {
        self.lua
    }

    pub fn item(&self, units: i64, size: i64) -> Dim {
        let upem = i64::from(self.map.units_per_em.max(1));
        rounded(units, size, upem, if self.lua { Rule::Nearest } else { Rule::Interval })
    }

    fn extent(&self, units: i64, size: i64) -> Dim {
        let upem = i64::from(self.map.units_per_em.max(1));
        rounded(units, size, upem, if self.lua { Rule::Nearest } else { Rule::Single })
    }

    /// The kern `units` between two glyphs set one by one.
    pub fn kern_item(&self, units: i64, size: Option<i64>) -> Option<Dim> {
        size.filter(|_| self.per_glyph()).map(|z| if units == 0 { Dim::exact(0) } else { self.item(units, z) })
    }

    pub fn word(&self, units: i64, size: i64, loose: bool) -> Dim {
        let upem = i64::from(self.map.units_per_em.max(1));
        let w = rounded(units, size, upem, Rule::Single);
        if loose { Dim::range(w.lo - 1, w.hi + 1) } else { w }
    }

    fn bounds(&self) -> &Vec<(i16, i16)> {
        self.bounds.get_or_init(|| {
            let Some(face) = self.map.face() else { return Vec::new() };
            (0..face.number_of_glyphs())
                .map(|g| face.glyph_bounding_box(GlyphId(g)).map_or((0, 0), |r| (r.y_min, r.y_max)))
                .collect()
        })
    }

    fn hull(&self) -> Option<[(i64, i64); 3]> {
        *self.hull.get_or_init(|| self.compute_hull())
    }

    fn compute_hull(&self) -> Option<[(i64, i64); 3]> {
        let face = self.map.face()?;
        let n = face.number_of_glyphs();
        let adv = self.map.advances.iter().map(|&a| i64::from(a));
        let (amin, amax) = (adv.clone().min().unwrap_or(0), adv.max().unwrap_or(0));
        let (mut kx, mut ky, mut grow, mut marks) = ((0, 0), (0, 0), 1i64, false);
        let add = |bound: &mut (i64, i64), lo: i64, hi: i64| {
            bound.0 += lo.min(0);
            bound.1 += hi.max(0);
        };
        if let Some(gsub) = face.tables().gsub {
            for lookup in gsub.lookups {
                let mut most = 1;
                for sub in lookup.subtables.into_iter::<Sub>() {
                    if let Sub::Multiple(m) = sub {
                        most = m.sequences.into_iter().map(|s| i64::from(s.substitutes.len())).fold(most, i64::max);
                    }
                }
                grow = grow.checked_mul(most).filter(|&g| g <= 16)?;
            }
        }
        if let Some(gpos) = face.tables().gpos {
            for lookup in gpos.lookups {
                let (mut x, mut y) = ((0i64, 0i64), (0i64, 0i64));
                let mut see = |v: &ValueRecord| {
                    let a = i64::from(v.x_advance);
                    let p = i64::from(v.y_placement);
                    (x.0, x.1, y.0, y.1) = (x.0.min(a), x.1.max(a), y.0.min(p), y.1.max(p));
                };
                for sub in lookup.subtables.into_iter::<Pos>() {
                    match sub {
                        Pos::Single(SingleAdjustment::Format1 { value, .. }) => see(&value),
                        Pos::Single(SingleAdjustment::Format2 { values, .. }) => {
                            (0..values.len()).filter_map(|i| values.get(i)).for_each(|v| see(&v))
                        }
                        Pos::Pair(PairAdjustment::Format1 { coverage, sets }) => {
                            for a in (0..n).filter(|&a| coverage.contains(GlyphId(a))) {
                                let set = coverage.get(GlyphId(a)).and_then(|i| sets.get(i))?;
                                for (v1, v2) in (0..n).filter_map(|b| set.get(GlyphId(b))) {
                                    see(&v1);
                                    see(&v2);
                                }
                            }
                        }
                        Pos::Pair(PairAdjustment::Format2 { matrix, .. }) => {
                            for c1 in (0..).take_while(|&c| matrix.get((c, 0)).is_some()) {
                                for (v1, v2) in (0..).map_while(|c2| matrix.get((c1, c2))) {
                                    see(&v1);
                                    see(&v2);
                                }
                            }
                        }
                        Pos::MarkToBase(_) | Pos::MarkToLigature(_) | Pos::MarkToMark(_) => marks = true,
                        _ => return None,
                    }
                }
                add(&mut kx, x.0, x.1);
                add(&mut ky, y.0, y.1);
            }
        }
        if self.legacy_kern.is_some() && n <= 2048 {
            for t in face.tables().kern?.subtables {
                let (mut lo, mut hi) = (0i64, 0i64);
                for a in 0..n {
                    for b in 0..n {
                        let k = t.glyphs_kerning(GlyphId(a), GlyphId(b)).map_or(0, i64::from);
                        (lo, hi) = (lo.min(k), hi.max(k));
                    }
                }
                add(&mut kx, lo, hi);
            }
        } else if self.legacy_kern.is_some() {
            return None;
        }
        let b = self.bounds();
        let tops = b.iter().map(|&(_, t)| i64::from(t));
        let bottoms = b.iter().map(|&(l, _)| -i64::from(l));
        let mut top = (tops.clone().min().unwrap_or(0).min(0), tops.max().unwrap_or(0));
        let mut bottom = (bottoms.clone().min().unwrap_or(0).min(0), bottoms.max().unwrap_or(0));
        if !self.glyph_heights {
            let os2 = face.tables().os2;
            let asc = [Some(face.ascender()), os2.map(|o| o.typographic_ascender()), os2.map(|o| o.windows_ascender())];
            let desc =
                [Some(face.descender()), os2.map(|o| o.typographic_descender()), os2.map(|o| -o.windows_descender())];
            for a in asc.into_iter().flatten().map(i64::from) {
                top = (top.0.min(a), top.1.max(a));
            }
            for d in desc.into_iter().flatten().map(|d| -i64::from(d)) {
                bottom = (bottom.0.min(d), bottom.1.max(d));
            }
        }
        // Its kern with the glyph before was taken for the glyph it was when read.
        let before = kx.1 - kx.0;
        let width = ((grow * (amin + kx.0)).min(0) - before, grow * (amax + kx.1) + before);
        let height = (top.0 + ky.0, if marks { i64::MAX } else { top.1 + ky.1 });
        let depth = (bottom.0 - ky.1, if marks { i64::MAX } else { bottom.1 - ky.0 });
        Some([width, height, depth])
    }
}

/// What a lookup a contextual rule names may do to one glyph.
#[derive(Clone, Copy, PartialEq)]
enum Acts {
    /// It reads glyph by glyph, this one or not.
    Alone(bool),
    /// It reads several glyphs, of the rule's input or after it: this one or not.
    Spans(bool),
}

impl Acts {
    fn of(table: Option<LayoutTable>, gsub: bool, index: u16, g: GlyphId) -> Acts {
        let Some(table) = table else { return Acts::Spans(true) };
        let Some(lookup) = table.lookups.get(index) else { return Acts::Alone(false) };
        let (mut alone, mut read) = (true, false);
        for j in 0..lookup.subtables.len() {
            let (single, reads) = match (gsub, lookup.subtables.get::<Sub>(j), lookup.subtables.get::<Pos>(j)) {
                (true, Some(Sub::Single(s)), _) => (true, s.coverage().contains(g)),
                (true, Some(Sub::Alternate(s)), _) => (true, s.coverage.contains(g)),
                (true, Some(Sub::Ligature(l)), _) => {
                    let mut ligatures = l.ligature_sets.into_iter().flatten();
                    (false, l.coverage.contains(g) || ligatures.any(|l| l.components.into_iter().any(|c| c == g)))
                }
                (false, _, Some(Pos::Single(s))) => (true, s.coverage().contains(g)),
                (false, _, Some(Pos::Pair(p))) => (false, p.coverage().contains(g) || pair_second(&p, g)),
                _ => (false, true),
            };
            (alone, read) = (alone && single, read || reads);
        }
        if alone { Acts::Alone(read) } else { Acts::Spans(read) }
    }
}

#[derive(Clone, Copy)]
enum Ask {
    /// Whatever stands next to it, or next to a space.
    Free,
    /// With this glyph right after it.
    Right(GlyphId),
    /// With this glyph right before it, by a rule that reads nothing after it.
    Left(GlyphId),
    /// The same with any glyph before it.
    AnyLeft,
}

struct Query<'a> {
    g: GlyphId,
    ask: Ask,
    space: Option<GlyphId>,
    skips: bool,
    table: Option<LayoutTable<'a>>,
    gsub: bool,
}

/// By index, since `ttf_parser`'s iterators end at a set the font leaves out.
macro_rules! any_rule {
    ($sets:expr, $holds:expr) => {
        (0..$sets.len())
            .filter_map(|i| $sets.get(i))
            .any(|set| (0..set.len()).filter_map(|i| set.get(i)).any(|rule| $holds(rule)))
    };
}

macro_rules! covers {
    ($coverages:expr, $k:expr, $g:expr) => {
        $coverages.get($k).is_none_or(|c| c.contains($g))
    };
}

impl Query<'_> {
    /// `later` is the count of input glyphs after the first, `at(k, g)` whether the input may hold `g` at `k`, `sides` the
    /// same of the glyph before the input and the one after, `None` where the rule reads none there.
    fn rule(
        &self,
        later: u16,
        records: LazyArray16<SequenceLookupRecord>,
        at: &dyn Fn(u16, GlyphId) -> bool,
        sides: [&dyn Fn(GlyphId) -> Option<bool>; 2],
    ) -> bool {
        let acts =
            |r: SequenceLookupRecord| (r.sequence_index, Acts::of(self.table, self.gsub, r.lookup_list_index, self.g));
        let named: Vec<(u16, Acts)> = records.into_iter().map(acts).collect();
        let spans = named.iter().any(|(_, a)| matches!(a, Acts::Spans(_)));
        if matches!(self.ask, Ask::Free) && named.iter().any(|&(_, a)| a == Acts::Spans(true)) {
            return true;
        }
        let acted = |k: u16| spans || named.contains(&(k, Acts::Alone(true)));
        (0..=later).filter(|&k| !named.is_empty() && acted(k) && at(k, self.g)).any(|k| {
            let right = |g| if k < later { Some(at(k + 1, g)) } else { sides[1](g) };
            let left = |g| if k > 0 { Some(at(k - 1, g)) } else { sides[0](g) };
            let (reads_right, reads_left) = (right(self.g).is_some(), left(self.g).is_some());
            match self.ask {
                Ask::Free if self.skips || !reads_right && !reads_left => true,
                Ask::Free => self.space.is_some_and(|s| if reads_right { right(s) } else { left(s) } == Some(true)),
                Ask::Right(g) => right(g) == Some(true),
                Ask::Left(g) => !reads_right && left(g) == Some(true),
                Ask::AnyLeft => !reads_right && reads_left,
            }
        })
    }

    fn context(&self, c: &ContextLookup) -> bool {
        let first = |g| c.coverage().contains(g);
        let none: &dyn Fn(GlyphId) -> Option<bool> = &|_| None;
        match c {
            ContextLookup::Format1 { sets, .. } => any_rule!(sets, |r: SequenceRule| {
                let at = |k: u16, g: GlyphId| if k == 0 { first(g) } else { r.input.get(k - 1) == Some(g.0) };
                self.rule(r.input.len(), r.lookups, &at, [none, none])
            }),
            ContextLookup::Format2 { classes, sets, .. } => any_rule!(sets, |r: SequenceRule| {
                let at = |k: u16, g| if k == 0 { first(g) } else { r.input.get(k - 1) == Some(classes.get(g)) };
                self.rule(r.input.len(), r.lookups, &at, [none, none])
            }),
            ContextLookup::Format3 { coverages, lookups, .. } => {
                let at = |k: u16, g| if k == 0 { first(g) } else { covers!(coverages, k - 1, g) };
                self.rule(coverages.len(), *lookups, &at, [none, none])
            }
        }
    }

    fn chain(&self, c: &ChainedContextLookup) -> bool {
        use ChainedContextLookup as C;
        let first = |g| c.coverage().contains(g);
        match c {
            C::Format1 { sets, .. } => any_rule!(sets, |r: ChainedSequenceRule| {
                let at = |k: u16, g: GlyphId| if k == 0 { first(g) } else { r.input.get(k - 1) == Some(g.0) };
                let side = |s: LazyArray16<u16>, g: GlyphId| s.get(0).map(|x| x == g.0);
                self.rule(r.input.len(), r.lookups, &at, [&|g| side(r.backtrack, g), &|g| side(r.lookahead, g)])
            }),
            C::Format2 { backtrack_classes, input_classes, lookahead_classes, sets, .. } => {
                any_rule!(sets, |r: ChainedSequenceRule| {
                    let at =
                        |k: u16, g| if k == 0 { first(g) } else { r.input.get(k - 1) == Some(input_classes.get(g)) };
                    let before = |g| r.backtrack.get(0).map(|x| x == backtrack_classes.get(g));
                    let after = |g| r.lookahead.get(0).map(|x| x == lookahead_classes.get(g));
                    self.rule(r.input.len(), r.lookups, &at, [&before, &after])
                })
            }
            C::Format3 { backtrack_coverages, input_coverages, lookahead_coverages, lookups, .. } => {
                let at = |k: u16, g| if k == 0 { first(g) } else { covers!(input_coverages, k - 1, g) };
                let before = |g| (!backtrack_coverages.is_empty()).then(|| covers!(backtrack_coverages, 0, g));
                let after = |g| (!lookahead_coverages.is_empty()).then(|| covers!(lookahead_coverages, 0, g));
                self.rule(input_coverages.len(), *lookups, &at, [&before, &after])
            }
        }
    }
}

const PAIR: u8 = 2;
const LIGA: u8 = 4;
const ALTERNATE: u8 = 8;

fn sub_kind(s: Sub) -> u8 {
    match s {
        Sub::Ligature(_) => LIGA,
        Sub::Alternate(_) => ALTERNATE,
        _ => 1,
    }
}

fn pos_kind(s: Pos) -> u8 {
    match s {
        Pos::Pair(_) => PAIR,
        _ => 1,
    }
}

fn pair_value(p: &PairAdjustment, a: GlyphId, b: GlyphId) -> Option<Option<i64>> {
    let (v1, v2) = match p {
        PairAdjustment::Format1 { coverage, sets } => sets.get(coverage.get(a)?)?.get(b)?,
        PairAdjustment::Format2 { coverage, classes, matrix } => {
            coverage.get(a)?;
            matrix.get((classes.0.get(a), classes.1.get(b)))?
        }
    };
    let plain = |v: &ValueRecord| v.y_placement == 0 && v.x_advance_device.is_none() && v.y_placement_device.is_none();
    let second = v2.x_advance == 0 && v2.x_placement == 0 && v2.y_placement == 0 && plain(&v2);
    Some((plain(&v1) && second).then_some(i64::from(v1.x_advance)))
}

fn pair_second(p: &PairAdjustment, b: GlyphId) -> bool {
    match p {
        PairAdjustment::Format2 { classes, .. } => classes.1.get(b) != 0,
        // A pair set lists its second glyphs only by search, so any glyph may be one.
        PairAdjustment::Format1 { .. } => true,
    }
}

fn lookups(table: &LayoutTable, on: &HashMap<Tag, On>, script: Option<Tag>, language: Option<Tag>) -> Vec<(u16, On)> {
    let scripts = match script {
        Some(s) => vec![s],
        None => [b"latn", b"hani", b"kana", b"DFLT", b"dflt"].map(Tag::from_bytes).to_vec(),
    };
    let default_language = |l: Tag| l == Tag::from_bytes(b"dflt") || l == Tag::from_bytes(b"DFLT");
    let mut systems = Vec::new();
    for s in scripts.into_iter().filter_map(|t| table.scripts.find(t)) {
        let sys = match language.filter(|&l| !default_language(l)) {
            Some(l) => s.languages.find(l).or(s.default_language),
            None => s.default_language,
        };
        systems.extend(sys);
    }
    let mut per: Vec<HashMap<u16, On>> = Vec::new();
    for sys in &systems {
        let mut found: HashMap<u16, On> = HashMap::default();
        let required = sys.required_feature.map(|i| (i, On::Certain));
        let features = sys.feature_indices.into_iter().filter_map(|i| Some((i, *on.get(&table.features.get(i)?.tag)?)));
        for (i, state) in required.into_iter().chain(features) {
            let Some(f) = table.features.get(i) else { continue };
            for l in f.lookup_indices {
                let e = found.entry(l).or_insert(state);
                *e = match (*e, state) {
                    (On::Certain, _) | (_, On::Certain) => On::Certain,
                    (a, b) if a == b => a,
                    _ => On::Maybe,
                };
            }
        }
        per.push(found);
    }
    let mut out: HashMap<u16, On> = HashMap::default();
    for found in &per {
        for &l in found.keys() {
            let everywhere = per.iter().all(|f| f.get(&l) == found.get(&l));
            out.insert(l, found.get(&l).copied().filter(|_| everywhere).unwrap_or(On::Maybe));
        }
    }
    let mut out: Vec<_> = out.into_iter().collect();
    // `GSUB` and `GPOS` apply their lookups in list order.
    out.sort_unstable_by_key(|e| e.0);
    out
}

pub fn mapping_inputs(source: &str) -> Option<Vec<Vec<u32>>> {
    Some(mapping_pairs(source)?.into_iter().map(|(from, _)| from).collect())
}

pub fn mapping_pairs(source: &str) -> Option<Vec<(Vec<u32>, Vec<u32>)>> {
    let codes = |side: &str| -> Option<Vec<u32>> {
        let words = side.split_whitespace().filter(|w| !matches!(*w, "<" | ">"));
        words.map(|w| u32::from_str_radix(w.strip_prefix("U+")?, 16).ok()).collect()
    };
    let mut out = Vec::new();
    for line in source.lines().map(|l| l.split(';').next().unwrap_or("")) {
        let Some((lhs, rhs)) = line.split_once('>') else { continue };
        out.push((codes(lhs)?, codes(rhs)?));
    }
    Some(out)
}

pub fn font_mapping(name: &str) -> Option<&str> {
    let features = name.rsplit_once(']').map_or(name, |(_, f)| f).split_once(':')?.1;
    features.split([';', ',']).map(str::trim).find_map(|item| match item.split_once('=') {
        Some(("mapping", m)) => Some(m.trim()),
        Some(("tlig" | "trep", "yes" | "true")) => Some("tex-text"),
        None if matches!(item, "+tlig" | "tlig" | "+trep" | "trep") => Some("tex-text"),
        _ => None,
    })
}

#[cfg(test)]
mod broken_input {
    use super::*;

    #[test]
    fn no_font_mapping_is_too_broken() {
        const OWN: [&str; 16] =
            ["pass(", ")", "Unicode", "<>", ">", "<", "U+", "UniDef", "|", "*", "+", "?", ";", "'", "\"", "="];
        for text in crate::util::broken(&OWN, 14, 10_000) {
            mapping_inputs(&text);
            mapping_pairs(&text);
        }
    }
}
