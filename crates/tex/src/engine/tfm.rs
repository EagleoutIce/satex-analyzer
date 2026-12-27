//! TeX font metric files (tex.web part 30): what `\font` loads, so `\fontdimen`,
//! `\fontcharwd` and `\iffontchar` answer with the engine's numbers.

use crate::fixed::{HashMap, HashSet};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use crate::engine::value::Scaled;

/// tex.web § 540: the twelve 16-bit lengths that open a TFM file.
const PREAMBLE_HALFWORDS: usize = 12;
/// tex.web § 568: a fix_word has 20 fractional bits, a scaled value 16.
const FIX_TO_SCALED_SHIFT: u32 = 4;
/// tex.web § 568: the design size is the second header word.
const DESIGN_SIZE_WORD: usize = 1;
/// tex.web § 575: parameter 1, the slant, is a pure number, not a length.
const SLANT: usize = 1;
/// tex.web § 572: `store_scaled` keeps z below 2^23 by halving it.
const Z_LIMIT: i64 = 1 << 23;

/// tex.web § 552: the parameters of `\nullfont`.
pub const NULL_FONT_PARAMS: usize = 7;

/// The parts of a TFM file TeX's font tables hold.
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Metrics {
    pub design_size: Scaled,
    first_char: usize,
    char_info: Vec<[u8; 4]>,
    widths: Vec<i64>,
    heights: Vec<i64>,
    depths: Vec<i64>,
    italics: Vec<i64>,
    lig_kern: Vec<[u8; 4]>,
    kerns: Vec<i64>,
    exten: Vec<[u8; 4]>,
    params: Vec<i64>,
    /// pdfTeX's `\letterspacefont`: added to every character's width.
    #[serde(default)]
    pub letterspace: Scaled,
    #[serde(default)]
    jfm: Option<Jfm>,
}

/// What a JFM file says beside a TFM's (ptex's jfm.pdf): characters share the box of their type.
#[derive(Clone, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
struct Jfm {
    /// For columns, else for lines.
    tate: bool,
    /// The type of each character that has one but 0, by the font's code of it, in order.
    types: Vec<(u32, u8)>,
}

/// What a font's ligature/kerning program does between two characters
/// (tex.web § 545).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LigKern {
    Kern(Scaled),
    /// A ligature by its operation (`=:` is 0) and character.
    Lig {
        op: u8,
        char: u32,
    },
}

/// tex.web § 545: `stop_flag` and `kern_flag`.
const STOP_FLAG: u8 = 128;
const KERN_FLAG: u8 = 128;
/// tex.web § 544: the tags of a character with a ligature/kerning program, a successor, an
/// extensible recipe.
const LIG_TAG: u8 = 1;
const LIST_TAG: u8 = 2;
const EXT_TAG: u8 = 3;

/// One character's box, scaled to a size.
#[derive(Clone, Copy, Default)]
pub struct CharBox {
    pub width: Scaled,
    pub height: Scaled,
    pub depth: Scaled,
    pub italic: Scaled,
}

fn fix_word(bytes: &[u8], at: usize) -> Option<i64> {
    let word: [u8; 4] = bytes.get(at..at + 4)?.try_into().ok()?;
    Some(i64::from(i32::from_be_bytes(word)))
}

impl Metrics {
    pub fn parse(bytes: &[u8]) -> Option<Metrics> {
        /// A JFM file's first halfword, the TFM's length in any other: yoko and tate.
        const JFM_IDS: [u16; 2] = [11, 9];
        let id = u16::from_be_bytes([*bytes.first()?, *bytes.get(1)?]);
        if JFM_IDS.contains(&id) {
            return Self::parse_jfm(bytes, id == JFM_IDS[1]);
        }
        let half = |i: usize| -> Option<usize> {
            let b = bytes.get(2 * i..2 * i + 2)?;
            Some(usize::from(u16::from_be_bytes([b[0], b[1]])))
        };
        let [_lf, lh, bc, ec, nw, nh, nd, ni, nl, nk, ne, np] =
            [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11].map(|i| half(i).unwrap_or(0));
        let header = 4 * PREAMBLE_HALFWORDS / 2;
        let design_size = fix_word(bytes, header + 4 * DESIGN_SIZE_WORD)? >> FIX_TO_SCALED_SHIFT;
        let chars = if ec >= bc { ec - bc + 1 } else { 0 };
        let char_base = header + 4 * lh;
        let words = |start: usize, count: usize| -> Option<Vec<i64>> {
            (0..count).map(|k| fix_word(bytes, start + 4 * k)).collect()
        };
        let char_info = (0..chars)
            .map(|k| bytes.get(char_base + 4 * k..char_base + 4 * k + 4)?.try_into().ok())
            .collect::<Option<Vec<[u8; 4]>>>()?;
        let width_base = char_base + 4 * chars;
        let height_base = width_base + 4 * nw;
        let depth_base = height_base + 4 * nh;
        let italic_base = depth_base + 4 * nd;
        let lig_kern_base = italic_base + 4 * ni;
        let kern_base = lig_kern_base + 4 * nl;
        let param_base = italic_base + 4 * (ni + nl + nk + ne);
        let quads = |start: usize, count: usize| {
            (0..count).map(|k| bytes.get(start + 4 * k..start + 4 * k + 4)?.try_into().ok()).collect::<Option<Vec<_>>>()
        };
        let lig_kern = quads(lig_kern_base, nl)?;
        let exten = quads(kern_base + 4 * nk, ne)?;
        Some(Metrics {
            design_size,
            first_char: bc,
            char_info,
            widths: words(width_base, nw)?,
            heights: words(height_base, nh)?,
            depths: words(depth_base, nd)?,
            italics: words(italic_base, ni)?,
            lig_kern,
            kerns: words(kern_base, nk)?,
            exten,
            params: words(param_base, np)?,
            letterspace: 0,
            jfm: None,
        })
    }

    /// A JFM file: two more halfwords lead, and the character types follow the header (jfm.pdf).
    fn parse_jfm(bytes: &[u8], tate: bool) -> Option<Metrics> {
        const LEAD: usize = 4;
        let types = usize::from(u16::from_be_bytes([bytes[2], *bytes.get(3)?]));
        let tfm = bytes.get(LEAD..)?;
        let header = usize::from(u16::from_be_bytes([*tfm.get(2)?, *tfm.get(3)?]));
        let at = 4 * (PREAMBLE_HALFWORDS / 2 + header);
        let table = tfm.get(at..at + 4 * types)?;
        let rest: Vec<u8> = [&tfm[..at], &tfm[at + 4 * types..]].concat();
        // A code's bits past 16 stand behind it, before the type.
        let entry = |e: &[u8; 4]| (u32::from_be_bytes([0, e[2], e[0], e[1]]), e[3]);
        let types = table.as_chunks::<4>().0.iter().map(entry).filter(|e| e.1 != 0).collect();
        Some(Metrics { jfm: Some(Jfm { tate, types }), ..Self::parse(&rest)? })
    }

    /// Whether the font is a Japanese one, for columns (`true`) or lines.
    pub fn japanese(&self) -> Option<bool> {
        self.jfm.as_ref().map(|jfm| jfm.tate)
    }

    /// The type of the character `c` in a Japanese font.
    fn char_type(&self, c: u32) -> Option<u32> {
        let jfm = self.jfm.as_ref()?;
        let c = char::from_u32(c)?;
        let code = match crate::engine::source::encoding() {
            crate::text::Encoding::Euc => crate::engine::kanji::jis(c)?,
            _ => c.into(),
        };
        let at = jfm.types.binary_search_by_key(&code, |t| t.0);
        Some(at.map_or(0, |i| jfm.types[i].1.into()))
    }

    /// tex.web § 552: `\nullfont` has no character and seven parameters, all zero.
    pub fn null() -> Rc<Metrics> {
        thread_local!(static NULL: Rc<Metrics> =
            Rc::new(Metrics { first_char: 1, params: vec![0; NULL_FONT_PARAMS], ..Default::default() }));
        NULL.with(Rc::clone)
    }

    /// Whether the font has no character at all, so also none that unknown text may hold.
    pub fn is_empty(&self) -> bool {
        self.char_info.is_empty()
    }

    /// The smallest and largest character code (tex.web § 540, `bc` and
    /// `ec`).
    pub fn char_range(&self) -> (i64, i64) {
        let bc = self.first_char as i64;
        (bc, bc + self.char_info.len() as i64 - 1)
    }

    /// A copy whose characters are `add` wider (`\letterspacefont`).
    pub fn letterspaced(&self, add: Scaled) -> Metrics {
        Metrics { letterspace: add, ..self.clone() }
    }

    pub fn param_count(&self) -> usize {
        self.params.len()
    }

    /// Parameter `k` (from 1) at size `z`; the slant is not scaled
    /// (tex.web § 575).
    pub fn param(&self, k: usize, z: Scaled) -> Option<Scaled> {
        let fix = *self.params.get(k.checked_sub(1)?)?;
        Some(if k == SLANT { fix >> FIX_TO_SCALED_SHIFT } else { store_scaled(fix, z) })
    }

    fn info(&self, c: u32) -> Option<[u8; 4]> {
        let c = if self.jfm.is_some() { self.char_type(c)? } else { c };
        let index = (c as usize).checked_sub(self.first_char)?;
        self.char_info.get(index).copied().filter(|info| info[0] != 0)
    }

    /// tex.web § 554: a character exists when its width index is not zero.
    pub fn has_char(&self, c: u32) -> bool {
        self.info(c).is_some()
    }

    /// pdfTeX's `\tagcode`: 1, 2 or 4 for a character with a ligature/kerning
    /// program, a successor or an extensible recipe (tex.web § 544), 0 for
    /// one with none, -1 for one the font does not have.
    pub fn tag_code(&self, c: u32) -> i64 {
        self.info(c).map_or(-1, |info| [0, 1, 2, 4][usize::from(info[2] & 3)])
    }

    /// tex.web § 544: the next larger character after `c` (`list_tag`).
    pub fn successor(&self, c: u32) -> Option<u32> {
        let info = self.info(c)?;
        (info[2] & 3 == LIST_TAG).then_some(u32::from(info[3]))
    }

    /// tex.web §§ 544, 546: `c`'s extensible recipe (`ext_tag`): top, middle, bottom and
    /// repeated character, 0 for a missing piece.
    pub fn extensible(&self, c: u32) -> Option<[u8; 4]> {
        let info = self.info(c)?;
        (info[2] & 3 == EXT_TAG).then(|| self.exten.get(usize::from(info[3])).copied()).flatten()
    }

    /// The instruction of `left`'s ligature/kerning program for `right`
    /// (tex.web §§ 557, 1039), its kern scaled to `z`.
    pub fn lig_kern(&self, left: u32, right: u32, z: Scaled) -> Option<LigKern> {
        let info = self.info(left)?;
        if info[2] & 3 != LIG_TAG {
            return None;
        }
        let mut k = usize::from(info[3]);
        let first = self.lig_kern.get(k)?;
        if first[0] > STOP_FLAG {
            k = 256 * usize::from(first[2]) + usize::from(first[3]);
        }
        self.run_program(k, right, z)
    }

    /// The right boundary character (tex.web § 545: the `next_char` of a first instruction
    /// whose `skip_byte` is 255): what a word's last character ligatures or kerns with.
    pub fn boundary_char(&self) -> Option<u32> {
        let first = self.lig_kern.first()?;
        (first[0] == 255).then(|| u32::from(first[1]))
    }

    /// The left boundary's instruction for `right`, the word's first character
    /// (tex.web §§ 545, 1034: `bchar_label`, from a last instruction whose `skip_byte` is 255).
    pub fn left_boundary(&self, right: u32, z: Scaled) -> Option<LigKern> {
        let last = self.lig_kern.last()?;
        if last[0] != 255 {
            return None;
        }
        self.run_program(256 * usize::from(last[2]) + usize::from(last[3]), right, z)
    }

    /// A ligature/kerning program from instruction `k` on, for `right`
    /// (tex.web § 1039, `main_lig_loop+2`).
    fn run_program(&self, mut k: usize, right: u32, z: Scaled) -> Option<LigKern> {
        loop {
            let [skip, next, op, rem] = *self.lig_kern.get(k)?;
            if u32::from(next) == right && skip <= STOP_FLAG {
                return Some(if op >= KERN_FLAG {
                    let kern = *self.kerns.get(256 * usize::from(op - KERN_FLAG) + usize::from(rem))?;
                    LigKern::Kern(store_scaled(kern, z))
                } else {
                    LigKern::Lig { op, char: u32::from(rem) }
                });
            }
            if skip >= STOP_FLAG {
                return None;
            }
            k += usize::from(skip) + 1;
        }
    }

    pub fn char_box(&self, c: u32, z: Scaled) -> Option<CharBox> {
        let info = self.info(c)?;
        let pick = |table: &Vec<i64>, index: u8| table.get(usize::from(index)).copied().unwrap_or(0);
        Some(CharBox {
            width: store_scaled(pick(&self.widths, info[0]), z) + self.letterspace,
            height: store_scaled(pick(&self.heights, info[1] >> 4), z),
            depth: store_scaled(pick(&self.depths, info[1] & 0x0f), z),
            italic: store_scaled(pick(&self.italics, info[2] >> 2), z),
        })
    }
}

/// tex.web §§ 571-572 (`store_scaled`): a fix_word times the size, in the engine's own steps so the rounding agrees.
pub fn store_scaled(fix: i64, z: Scaled) -> Scaled {
    let bytes = (fix as i32).to_be_bytes().map(i64::from);
    let (mut z, mut alpha) = (z, 16);
    while z >= Z_LIMIT {
        z /= 2;
        alpha += alpha;
    }
    let beta = 256 / alpha;
    let alpha = alpha * z;
    let sw = (((bytes[3] * z) / 256 + bytes[2] * z) / 256 + bytes[1] * z) / beta;
    match bytes[0] {
        0 => sw,
        _ => sw - alpha,
    }
}

/// A face looked for: the trees, its name and its style.
type Face = (Vec<PathBuf>, String, String);

thread_local! {
    static LOADED: RefCell<HashMap<PathBuf, Option<Rc<Metrics>>>> = RefCell::new(HashMap::default());
    static INSTALLED: RefCell<Option<Option<Installed>>> = const { RefCell::new(None) };
    static NAMED: RefCell<HashMap<Vec<PathBuf>, Rc<Named>>> = RefCell::new(HashMap::default());
    /// What [`named_files`] found, by trees, name and style.
    static FACE_FILES: RefCell<HashMap<Face, Option<Rc<[PathBuf]>>>> = RefCell::new(HashMap::default());
}

/// The font directories kpathsea searches for `\font`: TFM files, METAFONT sources
/// mktextfm builds them from, and the OpenType and TrueType fonts XeTeX and LuaTeX load.
pub const FONT_DIRECTORIES: [&str; 5] =
    ["fonts/tfm", "fonts/source", "fonts/opentype", "fonts/truetype", "fonts/misc/xetex/fontmapping"];

/// `name` with the extension `ext`, once.
pub fn with_extension(name: &str, ext: &str) -> String {
    match ext.is_empty() || name.ends_with(&format!(".{ext}")) {
        true => name.to_string(),
        false => format!("{name}.{ext}"),
    }
}

/// `name.ext` beside the document or under the installation's font directories, found
/// as kpathsea finds it. An empty `ext` looks the name up as it is. A run asks
/// [`crate::engine::loader::Resolver::font`], which keeps what it answered.
pub fn locate(base: &Path, roots: &[PathBuf], name: &str, ext: &str) -> Option<PathBuf> {
    let file = with_extension(name, ext);
    let beside = base.join(&file);
    if crate::project::overlay::is_file(&beside) {
        return Some(beside);
    }
    crate::engine::loader::font_file(roots, &file)
}

/// What fontconfig knows: per family, full or PostScript name (lowercase), each of its faces.
/// A full or PostScript name names one face, a family all of its faces.
type Installed = HashMap<String, Vec<FontFace>>;

/// A font file with fontconfig's reading of its `OS/2` and `post` tables:
/// weight (80 regular, 200 bold), slant (0 upright) and width (100 normal).
#[derive(Clone)]
struct FontFace {
    file: PathBuf,
    weight: i64,
    slant: i64,
    width: i64,
}

/// The face of a family for `\/B` (`bold`) and `\/I` (`italic`): first of the weight class and slant asked
/// for, then of normal width, then the nearest weight.
fn pick_face(faces: &[FontFace], bold: bool, italic: bool) -> Option<&FontFace> {
    let wanted = if bold { 200 } else { 80 };
    faces.iter().min_by_key(|face| {
        let mismatches = u8::from((face.weight >= 180) != bold) + u8::from((face.slant != 0) != italic);
        (mismatches, (face.width - 100).abs(), (face.weight - wanted).abs())
    })
}

fn with_installed<T>(f: impl FnOnce(&Installed) -> T) -> Option<T> {
    INSTALLED.with(|cell| {
        let mut cell = cell.borrow_mut();
        let installed = cell.get_or_insert_with(|| {
            let output = std::process::Command::new("fc-list")
                .args([
                    "--format",
                    "%{family}\t%{fullname}\t%{postscriptname}\t%{file}\t%{weight}\t%{slant}\t%{width}\n",
                ])
                .output()
                .ok()
                .filter(|o| o.status.success())?;
            let mut out = Installed::default();
            for line in String::from_utf8_lossy(&output.stdout).lines() {
                let [family, full, ps, file, weight, slant, width] = line.split('\t').collect::<Vec<_>>()[..] else {
                    continue;
                };
                // a variable font gives a range (`[40 200]`): its default face is the regular one
                let number = |value: &str, regular: i64| value.parse::<f64>().map_or(regular, |v| v.round() as i64);
                let face = FontFace {
                    file: PathBuf::from(file),
                    weight: number(weight, 80),
                    slant: number(slant, 0),
                    width: number(width, 100),
                };
                let names = [family, full, ps].into_iter().flat_map(|n| n.split(','));
                for name in names.map(|n| n.trim().to_lowercase()).filter(|n| !n.is_empty()) {
                    out.entry(name).or_default().push(face.clone());
                }
            }
            Some(out)
        });
        installed.as_ref().map(f)
    })
}

/// Whether fontconfig, which XeTeX asks for a font by name, knows a family,
/// full name or PostScript name; `None` when `fc-list` cannot be run.
pub fn installed_font(name: &str) -> Option<bool> {
    with_installed(|i| i.contains_key(&name.to_lowercase()))
}

/// Whether fontconfig answered and knows no font file by the name `file`, with its extension or without.
pub fn system_lacks(file: &str) -> bool {
    let is = |s: Option<&std::ffi::OsStr>| s.is_some_and(|s| s.eq_ignore_ascii_case(file));
    with_installed(|i| !i.values().flatten().any(|f| is(f.file.file_name()) || is(f.file.file_stem()))) == Some(true)
}

/// The face XeTeX opens for a fontconfig name (`DejaVu Serif/BI`), by the faces' weight and slant ([`pick`]).
pub fn installed_font_file(name: &str, bold: bool, italic: bool) -> Option<PathBuf> {
    with_installed(|i| Some(pick_face(i.get(&name.to_lowercase())?, bold, italic)?.file.clone())).flatten()
}

/// A font name as luaotfload compares it (`sanitize_fontname` in
/// luaotfload-database.lua): casefolded, letters and digits only.
pub fn sanitized(name: &str) -> String {
    name.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect()
}

/// The names luaotfload's database holds, and per family the styles its
/// faces are named with ([`style_bit`]).
#[derive(Default)]
struct Named {
    /// What fontconfig knows by name, beside the trees' fonts.
    names: HashSet<String>,
    styles: HashMap<String, u8>,
    /// The faces each family, full or PostScript name names.
    faces: HashMap<String, Vec<u32>>,
    /// The file of each face.
    files: Vec<PathBuf>,
}

/// luaotfload's `regular_synonym` and `style_synonym`: the bit of a face's
/// sanitized subfamily, 0 for one that is neither.
fn style_bit(subfamily: &str) -> u8 {
    match subfamily {
        "book" | "normal" | "plain" | "regular" | "roman" => 1,
        "bold" => 2,
        "oblique" | "slanted" | "italic" => 4,
        "boldoblique" | "boldslanted" | "bolditalic" => 8,
        _ => 0,
    }
}

fn named(roots: &[PathBuf]) -> Rc<Named> {
    NAMED.with(|cache| {
        cache
            .borrow_mut()
            .entry(roots.to_vec())
            .or_insert_with(|| {
                let mut named = Named::default();
                let fonts = crate::engine::loader::fonts_with(roots, "").into_iter().filter(|(file, _)| {
                    let file = file.to_lowercase();
                    [".otf", ".ttf", ".otc", ".ttc"].iter().any(|ext| file.ends_with(ext))
                });
                for (_, path) in fonts {
                    for face in font_names(&path) {
                        let style = face.subfamily.iter().map(|s| style_bit(&sanitized(s))).fold(0, |a, b| a | b);
                        for family in &face.families {
                            *named.styles.entry(sanitized(family)).or_default() |= style;
                        }
                        for name in face.families.iter().chain(&face.names) {
                            named.faces.entry(sanitized(name)).or_default().push(named.files.len() as u32);
                        }
                        named.files.push(path.clone());
                    }
                }
                let _ = installed_font("");
                INSTALLED
                    .with(|i| named.names.extend(i.borrow().iter().flatten().flatten().map(|(n, _)| sanitized(n))));
                Rc::new(named)
            })
            .clone()
    })
}

/// Whether luaotfload's name lookup finds `name`: a family, full or PostScript name of a
/// font in the trees or known to fontconfig. A family serves every style asked of it
/// (luaotfload falls back to the closest face).
pub fn named_font(roots: &[PathBuf], name: &str) -> bool {
    let wanted = sanitized(name);
    let named = named(roots);
    !wanted.is_empty() && (named.faces.contains_key(&wanted) || named.names.contains(&wanted))
}

/// The files of all faces luaotfload may pick for `name` and a style (`""`, `B`, `I`, `BI`): those the trees and
/// fontconfig know under it. `None` past [`MOST_FACES`] and for a collection, whose faces are not told apart.
pub fn named_files(roots: &[PathBuf], name: &str, style: &str) -> Option<Rc<[PathBuf]>> {
    let key = (roots.to_vec(), name.to_string(), style.to_string());
    if let Some(found) = FACE_FILES.with(|f| f.borrow().get(&key).cloned()) {
        return found;
    }
    let found = family_files(roots, name).map(|files| styled_files(files, name, style).into());
    FACE_FILES.with(|f| f.borrow_mut().insert(key, found.clone()));
    found
}

fn family_files(roots: &[PathBuf], name: &str) -> Option<Vec<PathBuf>> {
    let wanted = sanitized(name);
    let named = named(roots);
    let mut files: Vec<PathBuf> =
        named.faces.get(&wanted).into_iter().flatten().map(|&f| named.files[f as usize].clone()).collect();
    if named.names.contains(&wanted) {
        with_installed(|i| {
            let faces = i.iter().filter(|(n, _)| sanitized(n) == wanted).flat_map(|(_, faces)| faces);
            files.extend(faces.map(|face| face.file.clone()));
        });
    }
    files.sort_unstable();
    files.dedup();
    let single =
        |f: &PathBuf| f.extension().is_some_and(|e| e.eq_ignore_ascii_case("otf") || e.eq_ignore_ascii_case("ttf"));
    ((1..=MOST_FACES).contains(&files.len()) && files.iter().all(single)).then_some(files)
}

/// Those of `files`, the faces of the family `name`, that luaotfload may pick for `style` (`""`, `B`, `I`, `BI`).
/// Its scores (luaotfload-database.lua, `group_modifiers`) put every upright face named like the style before all
/// that are named otherwise. So where each place and format has one, the pick is named so. Else it is any of them.
fn styled_files(files: Vec<PathBuf>, name: &str, style: &str) -> Vec<PathBuf> {
    // Bold and italic are taken where the group has a regular face, both at once where it has each alone.
    let needed: &[u8] = match style.to_uppercase().as_str() {
        "" | "R" => &[1],
        "B" => &[2, 1],
        "I" => &[4, 1],
        "BI" | "IB" => &[8, 4, 2, 1],
        _ => return files,
    };
    let kind = |sub: &String| match sanitized(sub).as_str() {
        "medium" => 1,
        sub => style_bit(sub),
    };
    let wanted = sanitized(name);
    // Per file: the styles it may count as, and the one it does for sure in this family.
    let faces: Vec<(u8, u8)> = (files.iter())
        .map(|file| {
            let faces = font_names(file);
            let [face] = &faces[..] else { return (u8::MAX, 0) };
            let family = if face.typographic.is_empty() { &face.families } else { &face.typographic };
            let of_family = !family.is_empty() && family.iter().all(|f| sanitized(f) == wanted);
            let may = face.windows.iter().map(kind).reduce(|a, b| a | b).unwrap_or(u8::MAX);
            let slanted = may & 12 != 0;
            let upright = || crate::engine::otf::load(file).is_some_and(|f| f.italic_angle == 0.0);
            let sure = of_family && face.windows.iter().all(|w| kind(w) == may) && (slanted || upright());
            (may, if sure { may } else { 0 })
        })
        .collect();
    let group =
        |file: &PathBuf| (file.parent().map(Path::to_path_buf), file.extension().map(|e| e.to_ascii_lowercase()));
    let mut groups: HashMap<_, u8> = HashMap::default();
    for (file, (_, sure)) in files.iter().zip(&faces) {
        *groups.entry(group(file)).or_default() |= sure;
    }
    if !groups.values().all(|have| needed.iter().all(|n| have & n != 0)) {
        return files;
    }
    files.into_iter().zip(faces).filter(|(_, (may, _))| may & needed[0] != 0).map(|(file, _)| file).collect()
}

/// A family with more faces than this is not read face by face.
const MOST_FACES: usize = 40;

/// Whether two names may name one face: they share a font of the trees,
/// or one is known only to fontconfig.
pub fn may_share(roots: &[PathBuf], a: &str, b: &str) -> bool {
    let named = named(roots);
    match (named.faces.get(&sanitized(a)), named.faces.get(&sanitized(b))) {
        (Some(a), Some(b)) => a.iter().any(|f| b.contains(f)),
        _ => true,
    }
}

/// The style bit of the face luaotfload picks for `style` (`""`, `B`, `I`, `BI`) of a family.
/// Only a family with both that style's face and a regular one answers, else the pick is
/// the regular face. `None` where that cannot be told.
pub fn named_face(roots: &[PathBuf], family: &str, style: &str) -> Option<u8> {
    let bit = match style {
        "" => 1,
        "B" => 2,
        "I" => 4,
        "BI" | "IB" => 8,
        _ => return None,
    };
    let styles = *named(roots).styles.get(&sanitized(family))?;
    (styles & bit != 0 && styles & 1 != 0).then_some(bit)
}

/// One font's names: its families (1, 16), subfamilies (2, 17) and full and
/// PostScript names (4, 6).
#[derive(Default)]
struct FaceNames {
    families: Vec<String>,
    subfamily: Vec<String>,
    names: Vec<String>,
    /// The typographic families (16) and Windows' subfamily (2) in the one language luaotfload's database reads.
    typographic: Vec<String>,
    windows: Vec<String>,
}

/// The names in the `name` tables of an OpenType or TrueType file, one
/// entry per font of a collection.
fn font_names(path: &Path) -> Vec<FaceNames> {
    use std::io::{Read, Seek, SeekFrom};
    let Ok(mut file) = crate::util::open(path) else { return Vec::new() };
    let mut read = |at: u64, len: usize| -> Option<Vec<u8>> {
        let mut bytes = vec![0; len];
        file.seek(SeekFrom::Start(at)).ok()?;
        file.read_exact(&mut bytes).ok()?;
        Some(bytes)
    };
    let be16 = |b: &[u8], i: usize| b.get(i..i + 2).map(|s| u16::from_be_bytes([s[0], s[1]]) as usize);
    let be32 = |b: &[u8], i: usize| b.get(i..i + 4).map(|s| u32::from_be_bytes([s[0], s[1], s[2], s[3]]) as u64);
    let Some(head) = read(0, 12) else { return Vec::new() };
    let fonts: Vec<u64> = match &head[..4] {
        b"ttcf" => {
            let count = be32(&head, 8).unwrap_or(0).min(256) as usize;
            let offsets = read(12, count * 4).unwrap_or_default();
            (0..count).filter_map(|i| be32(&offsets, i * 4)).collect()
        }
        _ => vec![0],
    };
    let mut names = Vec::new();
    for font in fonts {
        let Some(dir) = read(font, 12) else { continue };
        let tables = be16(&dir, 4).unwrap_or(0);
        let Some(records) = read(font + 12, tables * 16) else { continue };
        let Some((at, len)) = (0..tables)
            .find(|i| records.get(i * 16..i * 16 + 4) == Some(b"name"))
            .and_then(|i| Some((be32(&records, i * 16 + 8)?, be32(&records, i * 16 + 12)? as usize)))
        else {
            continue;
        };
        let Some(table) = read(at, len.min(1 << 20)) else { continue };
        let mut face = FaceNames::default();
        let (count, strings) = (be16(&table, 2).unwrap_or(0), be16(&table, 4).unwrap_or(0));
        for r in 0..count {
            let field = |k: usize| be16(&table, 6 + r * 12 + k);
            let (Some(platform), Some(id), Some(length), Some(offset)) = (field(0), field(6), field(8), field(10))
            else {
                continue;
            };
            let into = match id {
                1 | 16 => &mut face.families,
                2 | 17 => &mut face.subfamily,
                4 | 6 => &mut face.names,
                _ => continue,
            };
            let Some(bytes) = table.get(strings + offset..strings + offset + length) else { continue };
            let text: String = match platform {
                // Macintosh: its Roman encoding (0) is read, its other scripts are not
                1 if field(2) == Some(0) => mac_roman(bytes),
                1 => continue,
                _ => String::from_utf16_lossy(
                    &bytes.as_chunks::<2>().0.iter().map(|c| u16::from_be_bytes(*c)).collect::<Vec<_>>(),
                ),
            };
            into.push(text.clone());
            /// Windows' code of US English.
            const ENGLISH: usize = 0x409;
            match (id, platform) {
                (16, _) if platform != 3 || field(4) == Some(ENGLISH) => face.typographic.push(text),
                (2, 3) if field(4) == Some(ENGLISH) => face.windows.push(text),
                _ => {}
            }
        }
        names.push(face);
    }
    names
}

/// The upper half of Mac OS Roman, from byte 0x80 (Apple's ROMAN.TXT).
const MAC_ROMAN: &str = "\
    ÄÅÇÉÑÖÜáàâäãåçéèêëíìîïñóòôöõúùûü\
    †°¢£§•¶ß®©™´¨≠ÆØ∞±≤≥¥µ∂∑∏π∫ªºΩæø\
    ¿¡¬√ƒ≈∆«»…\u{a0}ÀÃÕŒœ–—“”‘’÷◊ÿŸ⁄€‹›ﬁﬂ\
    ‡·‚„‰ÂÊÁËÈÍÎÏÌÓÔ\u{f8ff}ÒÚÛÙıˆ˜¯˘˙˚¸˝˛ˇ";

fn mac_roman(bytes: &[u8]) -> String {
    let upper = |b: u8| MAC_ROMAN.chars().nth(usize::from(b - 0x80)).unwrap_or(char::REPLACEMENT_CHARACTER);
    bytes.iter().map(|&b| if b.is_ascii() { char::from(b) } else { upper(b) }).collect()
}

pub fn load(path: &Path) -> Option<Rc<Metrics>> {
    LOADED.with(|cache| {
        cache
            .borrow_mut()
            .entry(path.to_path_buf())
            .or_insert_with(|| crate::util::read(path).ok().and_then(|b| Metrics::parse(&b)).map(Rc::new))
            .clone()
    })
}

#[cfg(test)]
mod roman {
    #[test]
    fn a_macintosh_name_is_read_as_mac_roman() {
        assert_eq!(super::mac_roman(b"G\x9atene \xdb"), "Götene €");
    }
}

#[cfg(test)]
mod broken_input {
    use super::*;

    /// A font file cut or garbled anywhere is refused or gives metrics every question can be put to.
    #[test]
    fn no_font_file_is_too_broken() {
        let mut valid = Vec::new();
        let mut half = |values: &[u16]| values.iter().for_each(|v| valid.extend(v.to_be_bytes()));
        // lf lh bc ec nw nh nd ni nl nk ne np, a two-word header, one character, its boxes, a kern program
        half(&[20, 2, 65, 65, 2, 1, 1, 1, 2, 1, 1, 2]);
        valid.extend([0, 0, 0, 0, 0, 160, 0, 0]);
        valid.extend([1, 0, 1, 0]);
        valid.extend([0; 4 * 5]);
        valid.extend([255, 65, 128, 0, 128, 65, 128, 0]);
        valid.extend([0; 4 * 4]);
        assert!(Metrics::parse(&valid).is_some());
        for bytes in crate::util::damaged(&valid) {
            let Some(font) = Metrics::parse(&bytes) else { continue };
            font.char_range();
            font.boundary_char();
            for c in [0, 65, 255, u32::MAX] {
                font.char_box(c, 655_360);
                font.tag_code(c);
                font.successor(c);
                font.extensible(c);
                font.lig_kern(c, 65, 655_360);
                font.left_boundary(c, i64::MAX as Scaled);
            }
            for k in [0, 1, 2, usize::MAX] {
                font.param(k, 655_360);
            }
        }
    }
}

#[cfg(test)]
mod faces {
    use super::*;

    /// A face is picked by its weight and slant, whatever its style is called in the font's language.
    #[test]
    fn the_weight_and_slant_pick_the_face() {
        let face = |file: &str, weight, slant, width| FontFace { file: PathBuf::from(file), weight, slant, width };
        let family = [
            face("Mager", 40, 0, 100),
            face("Buch", 80, 0, 100),
            face("Schmal", 80, 0, 75),
            face("Fett", 200, 0, 100),
            face("Kursiv", 80, 100, 100),
            face("FettKursiv", 200, 100, 100),
        ];
        let got = |bold, italic| pick_face(&family, bold, italic).map(|f| f.file.display().to_string());
        assert_eq!(
            [got(false, false), got(true, false), got(false, true), got(true, true)],
            ["Buch", "Fett", "Kursiv", "FettKursiv"].map(|f| Some(f.to_string()))
        );
    }
}
