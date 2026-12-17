//! TeX font metric files (tex.web part 30): what `\font` loads, so that
//! `\fontdimen`, `\fontcharwd` and `\iffontchar` answer with the numbers the
//! engine would read.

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

/// The parts of a TFM file TeX's font tables hold.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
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
        })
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
    /// repeated character, 0 for a piece it has not.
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

    /// The right boundary character (tex.web § 545: the `next_char` of a
    /// first instruction whose `skip_byte` is 255): the character a word's
    /// last one ligatures or kerns with where the word ends.
    pub fn boundary_char(&self) -> Option<u32> {
        let first = self.lig_kern.first()?;
        (first[0] == 255).then(|| u32::from(first[1]))
    }

    /// The instruction of the left boundary's program for `right`, the
    /// first character of a word (tex.web §§ 545, 1034: `bchar_label`, from
    /// a last instruction whose `skip_byte` is 255).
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

/// tex.web §§ 571-572 (`store_scaled`): a fix_word times the size, computed
/// in the engine's own steps so that the rounding agrees.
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

/// Font basenames found under a tree without an `ls-R`, by tree.
type Walked = HashMap<PathBuf, Rc<HashMap<String, PathBuf>>>;

thread_local! {
    static WALKED: RefCell<Walked> = RefCell::new(HashMap::default());
    static LOADED: RefCell<HashMap<PathBuf, Option<Rc<Metrics>>>> = RefCell::new(HashMap::default());
    static INSTALLED: RefCell<Option<Option<Installed>>> = const { RefCell::new(None) };
    static NAMED: RefCell<HashMap<Vec<PathBuf>, Rc<Named>>> = RefCell::new(HashMap::default());
}

/// The font directories of a TeX tree kpathsea searches for `\font`:
/// TFM files, METAFONT sources mktextfm builds them from, and the
/// OpenType and TrueType fonts XeTeX and LuaTeX load.
pub(crate) const FONT_DIRECTORIES: [&str; 5] =
    ["fonts/tfm", "fonts/source", "fonts/opentype", "fonts/truetype", "fonts/misc/xetex/fontmapping"];

/// `name.ext` beside the document or under the font directories of the
/// installation's trees, found the way kpathsea finds it: through each
/// tree's `ls-R`, or by walking the tree when it has none.  An empty
/// `ext` looks the name up as it is.
pub fn locate(base: &Path, roots: &[PathBuf], name: &str, ext: &str) -> Option<PathBuf> {
    let file =
        if ext.is_empty() || name.ends_with(&format!(".{ext}")) { name.to_string() } else { format!("{name}.{ext}") };
    let beside = base.join(&file);
    crate::project::overlay::probed(&beside);
    if beside.is_file() {
        return Some(beside);
    }
    let listed = crate::engine::loader::listed_fonts(roots, &file);
    roots.iter().find_map(|root| match root.join("ls-R").is_file() {
        true => listed.iter().find(|path| path.starts_with(root)).cloned(),
        false => walked(root).get(&file).cloned(),
    })
}

/// The font files of the installation's font directories ([`locate`] finds) ending in `ext`, sorted.
pub fn font_files(roots: &[PathBuf], ext: &str) -> Vec<(String, PathBuf)> {
    let mut found: std::collections::BTreeMap<String, PathBuf> =
        crate::engine::loader::fonts_with(roots, ext).into_iter().collect();
    let before = |a: &Path, b: &Path| {
        let root = |path: &Path| roots.iter().position(|root| path.starts_with(root));
        root(a) < root(b)
    };
    for root in roots.iter().filter(|root| !root.join("ls-R").is_file()) {
        for (name, path) in walked(root).iter().filter(|(name, _)| name.ends_with(ext)) {
            if found.get(name).is_none_or(|known| before(path, known)) {
                found.insert(name.clone(), path.clone());
            }
        }
    }
    found.into_iter().collect()
}

fn walked(root: &Path) -> Rc<HashMap<String, PathBuf>> {
    let walk = || {
        let files = FONT_DIRECTORIES.iter().flat_map(|d| walkdir::WalkDir::new(root.join(d)).into_iter().flatten());
        let files = files.filter(|entry| entry.file_type().is_file());
        files.filter_map(|e| Some((e.file_name().to_str()?.to_string(), e.path().to_path_buf()))).collect()
    };
    WALKED.with_borrow_mut(|all| all.entry(root.to_path_buf()).or_insert_with(|| Rc::new(walk())).clone())
}

/// What fontconfig knows: per family, full or PostScript name (lowercase), each face's file and
/// style (`Bold Italic`). A full or PostScript name names one face, a family all of its faces.
type Installed = HashMap<String, Vec<(PathBuf, String)>>;

fn with_installed<T>(f: impl FnOnce(&Installed) -> T) -> Option<T> {
    INSTALLED.with(|cell| {
        let mut cell = cell.borrow_mut();
        let installed = cell.get_or_insert_with(|| {
            let output = std::process::Command::new("fc-list")
                .args(["--format", "%{family}\t%{fullname}\t%{postscriptname}\t%{file}\t%{style}\n"])
                .output()
                .ok()
                .filter(|o| o.status.success())?;
            let mut out = Installed::default();
            for line in String::from_utf8_lossy(&output.stdout).lines() {
                let [family, full, ps, file, style] = line.split('\t').collect::<Vec<_>>()[..] else { continue };
                // fontconfig lists a style per language: the first is the face's own
                let style = style.split(',').next().unwrap_or_default().trim().to_string();
                let names = [family, full, ps].into_iter().flat_map(|n| n.split(','));
                for name in names.map(|n| n.trim().to_lowercase()).filter(|n| !n.is_empty()) {
                    out.entry(name).or_default().push((PathBuf::from(file), style.clone()));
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

/// The file of the face XeTeX opens for a font name fontconfig knows (`DejaVu Serif/BI`): the
/// face of the name whose style is bold and italic as the `/B`, `/I` asked, upright and of normal
/// weight before any other (`Book` before `Condensed`).
pub fn installed_font_file(name: &str, bold: bool, italic: bool) -> Option<PathBuf> {
    with_installed(|i| {
        let faces = i.get(&name.to_lowercase())?;
        let rank = |style: &str| {
            let s = style.to_lowercase();
            let b = s.contains("bold") || s.contains("black") || s.contains("heavy");
            let it = s.contains("italic") || s.contains("oblique");
            let plain = ["regular", "book", "roman", "normal", "medium"].iter().any(|w| s == *w);
            ((b != bold) as u8 + (it != italic) as u8, !(plain || s == "bold" || s == "italic" || s == "bold italic"))
        };
        faces.iter().min_by_key(|(_, style)| rank(style)).map(|(file, _)| file.clone())
    })
    .flatten()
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
                let mut count = 0;
                let fonts = font_files(roots, "").into_iter().filter(|(file, _)| {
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
                            named.faces.entry(sanitized(name)).or_default().push(count);
                        }
                        count += 1;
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

/// Whether luaotfload's name lookup finds `name`: a family, full or
/// PostScript name of an OpenType or TrueType font in the trees, or of a
/// font fontconfig knows. A family found serves every style asked of it
/// (luaotfload falls back to the closest face).
pub fn named_font(roots: &[PathBuf], name: &str) -> bool {
    let wanted = sanitized(name);
    let named = named(roots);
    !wanted.is_empty() && (named.faces.contains_key(&wanted) || named.names.contains(&wanted))
}

/// Whether two names may name one face: they share a font of the trees,
/// or one is known only to fontconfig.
pub fn may_share(roots: &[PathBuf], a: &str, b: &str) -> bool {
    let named = named(roots);
    match (named.faces.get(&sanitized(a)), named.faces.get(&sanitized(b))) {
        (Some(a), Some(b)) => a.iter().any(|f| b.contains(f)),
        _ => true,
    }
}

/// The face luaotfload picks for `style` (`""`, `B`, `I`, `BI`) of a family
/// in the trees, as the style's bit: only where the family has a face named
/// with that style and a regular one, so the pick is that style's own face
/// and not the regular one. `None` where that cannot be told.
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
}

/// The names in the `name` tables of an OpenType or TrueType file, one
/// entry per font of a collection.
fn font_names(path: &Path) -> Vec<FaceNames> {
    use std::io::{Read, Seek, SeekFrom};
    let Ok(mut file) = std::fs::File::open(path) else { return Vec::new() };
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
            into.push(match platform {
                // Macintosh Roman, read as Latin-1: names are ASCII in practice.
                1 => bytes.iter().map(|&b| b as char).collect(),
                _ => String::from_utf16_lossy(
                    &bytes.as_chunks::<2>().0.iter().map(|c| u16::from_be_bytes(*c)).collect::<Vec<_>>(),
                ),
            });
        }
        names.push(face);
    }
    names
}

pub fn load(path: &Path) -> Option<Rc<Metrics>> {
    LOADED.with(|cache| {
        cache
            .borrow_mut()
            .entry(path.to_path_buf())
            .or_insert_with(|| std::fs::read(path).ok().and_then(|b| Metrics::parse(&b)).map(Rc::new))
            .clone()
    })
}
