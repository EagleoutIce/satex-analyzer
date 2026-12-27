//! The characters the pTeX family reads as kanji tokens, and their codes.
//!
//! upTeX keeps Unicode. pTeX, and upTeX as pTeX's formats run it, keeps the characters of JIS X 0208 in EUC-JP and
//! reads every other one as its UTF-8 bytes (ptex-guide-en.pdf §§ 6.6.2, 8.1). `\kcatcode` holds for a set of
//! characters: a Unicode block in upTeX, a row of JIS X 0208 in pTeX (01uptex_doc_utf8.txt, "kcatcode").

use std::sync::LazyLock;

use crate::engine::source::encoding;
use crate::engine::tex::Catcode;
use crate::text::Encoding;

/// Where upTeX's blocks start and the `\kcatcode` of each where it is not 18, as `euptex -ini` (2.02) answers for every
/// character: a block is what an assignment to its first character changes.
const BLOCKS: &str = "80 100:15 180:15 250 2B0 300 370 400 500 530 590 600 700 750 780 7C0 800 840 860 870 8A0 900 980 A00 A80 B00 B80 \
    C00 C80 D00 D80 E00 E80 F00 1000 10A0 1100:19 1200 1380 13A0 1400 1680 16A0 1700 1720 1740 1760 1780 1800 18B0 \
    1900 1950 1980 19E0 1A00 1A20 1AB0 1B00 1B80 1BC0 1C00 1C50 1C80 1C90 1CC0 1CD0 1D00 1D80 1DC0 1E00:15 1F00 2000 \
    2070 20A0 20D0 2100 2150 2190 2200 2300 2400 2440 2460 2500 2580 25A0 2600 2700 27C0 27F0 2800 2900 2980 2A00 \
    2B00 2C00 2C60 2C80 2D00 2D30 2D80 2DE0 2E00 2E80:16 2F00:16 2FF0 3000 3040:17 30A0:17 3100:16 3130:19 3190:16 \
    31A0:16 31C0:16 31F0:17 3200 3300 3400:16 4DC0 4E00:16 A000 A490 A4D0 A500 A640 A6A0 A700 A720 A800 A830 A840 \
    A880 A8E0 A900 A930 A960:19 A980 A9E0 AA00 AA60 AA80 AAE0 AB00 AB30 AB70 ABC0 AC00:19 D7B0:19 D800 DB80 DC00 \
    E000 F900:16 FB00 FB50 FE00:20 FE10 FE20 FE30 FE50 FE70 FF00 FFF0 10000 10080 10100 10140 10190 101D0 10280 \
    102A0 102E0 10300 10330 10350 10380 103A0 10400 10450 10480 104B0 10500 10530 10570 105C0 10600 10780 10800 \
    10840 10860 10880 108E0 10900 10920 10940 10980 109A0 10A00 10A60 10A80 10AC0 10B00 10B40 10B60 10B80 10C00 \
    10C80 10D00 10D40 10E60 10E80 10EC0 10F00 10F30 10F70 10FB0 10FE0 11000 11080 110D0 11100 11150 11180 111E0 \
    11200 11280 112B0 11300 11380 11400 11480 11580 11600 11660 11680 116D0 11700 11800 118A0 11900 119A0 11A00 \
    11A50 11AB0 11AC0 11B00 11B60 11BC0 11C00 11C70 11D00 11D60 11DB0 11EE0 11F00 11FB0 11FC0 12000 12400 12480 \
    12F90 13000 13430 13460 14400 16100 16800 16A40 16A70 16AD0 16B00 16D40 16E40 16EA0 16F00 16FE0 17000 18800 \
    18B00 18D00 18D80 1AFF0:17 1B000:17 1B100:17 1B130:17 1B170 1BC00 1BCA0 1CC00 1CEC0 1CF00 1D000 1D100 1D200 \
    1D2C0 1D2E0 1D300 1D360 1D400 1D800 1DF00 1E000 1E030 1E100 1E290 1E2C0 1E4D0 1E5D0 1E6C0 1E7E0 1E800 1E900 \
    1EC70 1ED00 1EE00 1F000 1F030 1F0A0 1F100 1F200 1F300 1F600 1F650 1F680 1F700 1F780 1F800 1F900 1FA00 1FA70 \
    1FB00 20000:16 2A700:16 2B740:16 2B820:16 2CEB0:16 2EBF0:16 2F800:16 30000:16 31350:16 323B0:16 33480:16 40000 \
    50000 60000 70000 80000 90000 A0000 B0000 C0000 D0000 E0000 E0100:20 E01F0 F0000 100000";

/// Characters upTeX keeps apart from their block, a set per line (01uptex_doc_utf8.txt, exceptions 0x1F9 to 0x1FF).
const APART: [(u8, &[(u32, u32)]); 7] = [
    (20, &[(0x3099, 0x309A)]),
    (20, &[(0x20E3, 0x20E3)]),
    (20, &[(0x1F1E6, 0x1F1FF)]),
    (20, &[(0x1F3FB, 0x1F3FF)]),
    (15, &[(0xAA, 0xAA), (0xBA, 0xBA), (0xC0, 0xD6), (0xD8, 0xF6), (0xF8, 0xFF)]),
    (17, &[(0xFF10, 0xFF19), (0xFF21, 0xFF3A), (0xFF41, 0xFF5A)]),
    (17, &[(0xFF66, 0xFF6F), (0xFF71, 0xFF9D)]),
];

static STARTS: LazyLock<Vec<(u32, u8)>> = LazyLock::new(|| {
    let entry = |s: &str| {
        let (start, cat) = s.split_once(':').unwrap_or((s, "18"));
        (u32::from_str_radix(start, 16).expect("a start"), cat.parse().expect("a kcatcode"))
    };
    BLOCKS.split_whitespace().map(entry).collect()
});

/// The first of the private characters that stand for a set of characters in the category table: no file of a pTeX
/// engine gives one of them a `\catcode`, which takes codes below 256 only.
const KEYS: u32 = 0xF_0000;
/// The first key of [`APART`], behind those of the blocks and rows.
const APART_KEYS: u32 = KEYS + 0x400;

/// Its category says how characters past ASCII are read (eptexdoc.pdf, `\currentcjktoken`): by their `\kcatcode`,
/// all as bytes, or all as kanji.
pub const MODE: char = '\u{F0500}';

/// The category of [`MODE`] for `\currentcjktoken`'s number.
pub fn mode(number: u8) -> Catcode {
    match number {
        0 => Catcode::Kanji,
        1 => Catcode::Bytes,
        _ => Catcode::Kother,
    }
}

/// The key of the characters whose `\kcatcode` is that of `c`. `None` for one that is always read as bytes.
pub fn key(c: char) -> Option<char> {
    let n = u32::from(c);
    let key = match encoding() {
        // jisx0208.h: the row is the first byte
        Encoding::Euc => KEYS + (jis(c)? >> 8),
        _ => match APART.iter().position(|(_, sets)| sets.iter().any(|&(lo, hi)| (lo..=hi).contains(&n))) {
            Some(i) => APART_KEYS + i as u32,
            None => KEYS + STARTS.partition_point(|b| b.0 <= n).checked_sub(1)? as u32,
        },
    };
    char::from_u32(key)
}

/// The `\kcatcode` INITEX gives the characters of `key`; `None` for a character that is no key.
pub fn initial(key: char) -> Option<Catcode> {
    if key == MODE {
        return Some(mode(0));
    }
    let n = u32::from(key).checked_sub(KEYS)?;
    let code = match encoding() {
        Encoding::Euc => match n {
            0x23..=0x26 => 17,
            0x21..=0x2D => 18,
            0x2E..=0x7E => 16,
            _ => return None,
        },
        Encoding::Uptex if n >= APART_KEYS - KEYS => APART.get((n + KEYS - APART_KEYS) as usize)?.0,
        Encoding::Uptex => STARTS.get(n as usize)?.1,
        _ => return None,
    };
    Catcode::from_kcatcode(code.into())
}

/// ptexenc's names for six characters where the standard's table has others (`unicode-jp.h`): both read as one.
const TWINS: [(char, char); 6] = [
    ('\u{301C}', '\u{FF5E}'),
    ('\u{2016}', '\u{2225}'),
    ('\u{2212}', '\u{FF0D}'),
    ('\u{A2}', '\u{FFE0}'),
    ('\u{A3}', '\u{FFE1}'),
    ('\u{AC}', '\u{FFE2}'),
];

/// The code of `c` in JIS X 0208.
pub fn jis(c: char) -> Option<u32> {
    let c = TWINS.iter().find(|t| t.0 == c).map_or(c, |t| t.1);
    let mut buffer = [0; 4];
    let (bytes, _, lost) = encoding_rs::EUC_JP.encode(c.encode_utf8(&mut buffer));
    let &[a @ 0xA1..=0xFE, b @ 0xA1..=0xFE] = &*bytes else { return None };
    // Rows 13 and 89 up are vendors' own, not the standard's.
    (!lost && matches!(a - 0xA0, 1..=8 | 16..=84)).then(|| (u32::from(a) << 8 | u32::from(b)) - 0x8080)
}

/// The character JIS X 0208 has at `code`.
pub fn from_jis(code: u32) -> Option<char> {
    let bytes = [(code >> 8) as u8 | 0x80, code as u8 | 0x80];
    (code & !0x7F7F == 0).then_some(())?;
    let (text, _) = encoding_rs::EUC_JP.decode_without_bom_handling(&bytes);
    let mut chars = text.chars();
    chars.next().filter(|&c| chars.next().is_none() && jis(c) == Some(code))
}

/// The number the engine keeps `c` as.
pub fn code_of(c: char) -> Option<i64> {
    match encoding() {
        Encoding::Euc if !c.is_ascii() => jis(c).map(|n| i64::from(n + 0x8080)),
        _ => Some(u32::from(c).into()),
    }
}

/// The character the engine keeps as `code`, past the 256 of an 8-bit font.
pub fn char_of(code: i64) -> Option<char> {
    match encoding() {
        Encoding::Euc => from_jis(u32::try_from(code).ok()?.checked_sub(0x8080)?),
        _ => char::from_u32(code.try_into().ok()?),
    }
}

/// Whether `\char⟨code⟩` sets a kanji: past the 256 characters of an 8-bit font.
pub fn is_code(code: i64) -> bool {
    code > 0xFF && crate::engine::source::reads_kanji()
}

/// A written code of `\euc`, `\sjis`, `\jis`, `\kuten`, `\ucs` as a character (ptex-manual.pdf § 5.2).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, serde::Serialize, serde::Deserialize)]
pub enum Code {
    Euc,
    Sjis,
    Jis,
    Kuten,
    Ucs,
}

impl Code {
    /// The code `c` has in it, for those `\tojis` and `\toucs` give.
    pub fn of(self, c: char) -> Option<i64> {
        match self {
            Code::Ucs => Some(u32::from(c).into()),
            Code::Euc => jis(c).map(|n| i64::from(n + 0x8080)),
            _ => jis(c).map(i64::from),
        }
    }

    pub fn char(self, code: i64) -> Option<char> {
        let n = u32::try_from(code).ok()?;
        match self {
            Code::Ucs => char::from_u32(n),
            Code::Jis => from_jis(n),
            Code::Euc => from_jis(n.checked_sub(0x8080)?),
            Code::Kuten => from_jis(n.checked_add(0x2020)?),
            Code::Sjis => {
                let (row, cell) = (n >> 8, n & 0xFF);
                let lead = match row {
                    0x81..=0x9F => row - 0x81,
                    0xE0..=0xEF => row - 0xC1,
                    _ => return None,
                };
                let cell = match cell {
                    0x40..=0x7E => cell - 0x40,
                    0x80..=0xFC => cell - 0x41,
                    _ => return None,
                };
                from_jis((0x21 + lead * 2 + cell / 94) << 8 | (0x21 + cell % 94))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::source::with;

    /// `eptex -ini` gives a Unicode character for 6879 of the codes, by `\toucs`.
    #[test]
    fn jis_has_the_standards_characters() {
        let all: Vec<_> = (0x2121..0x7F7F).filter_map(|n| Some((n, from_jis(n)?))).collect();
        assert_eq!(all.len(), 6879);
        assert!(all.iter().all(|&(n, c)| jis(c) == Some(n)));
        // `あ` by each of its codes (ptex-manual.pdf § 5.2), `～` by the name ptexenc has for it
        for (code, n) in [(Code::Jis, 0x2422), (Code::Euc, 0xA4A2), (Code::Sjis, 0x82A0), (Code::Kuten, 0x0402)] {
            assert_eq!(code.char(n), Some('あ'), "{code:?}");
        }
        assert_eq!((from_jis(0x2141), jis('\u{301C}')), (Some('\u{FF5E}'), Some(0x2141)));
        assert_eq!((jis('é'), from_jis(0x2D21), Code::Sjis.char(0x889F)), (None, None, Some('亜')));
    }

    /// `euptex -ini`, `eptex -ini`: `\the\kcatcode` of characters inside, before and behind blocks and exceptions.
    #[test]
    fn characters_start_with_their_blocks_code() {
        let code = |c| initial(key(c)?).map(|k| k.kcatcode());
        with(Encoding::Uptex, || {
            for (text, kcat) in [("漢一㐀𠮷", 16), ("あアＡ１ｱ", 17), ("。　「①§α я", 18), ("éāßªẠ", 15), ("한ᄀ", 19)]
            {
                assert!(text.chars().filter(|c| *c != ' ').all(|c| code(c) == Some(kcat)), "{text}");
            }
            assert_eq!((code('\u{FE00}'), code('\u{3099}')), (Some(20), Some(20)));
            assert_ne!(key('é'), key('§'));
        });
        with(Encoding::Euc, || {
            for (text, kcat) in [("漢亜", 16), ("あアＡα", 17), ("。　「§я", 18)] {
                assert!(text.chars().all(|c| code(c) == Some(kcat)), "{text}");
            }
            assert_eq!((key('é'), key('한'), key('𠮷')), (None, None, None));
        });
    }
}
