//! `.xz` files (The .xz File Format 1.2) unpacked to a bound that is checked before each chunk of at most 2 MiB is
//! made. LZMA2 alone, which `xz` writes unless told of another filter; the checksums are not compared, as for gzip.

const MAGIC: &[u8] = &[0xfd, b'7', b'z', b'X', b'Z', 0];

/// What `data` unpacks to, at most `limit` bytes. `Err(None)`: it unpacks to more.
pub fn unpack(data: &[u8], limit: usize) -> Result<Vec<u8>, Option<String>> {
    let mut out = Vec::new();
    let mut at = 0;
    // one stream after the other makes the file (§ 2), zeros between them
    while data.get(at..).is_some_and(|rest| rest.starts_with(MAGIC)) {
        at = stream(data, at, &mut out, limit)?;
        at += data.get(at..).unwrap_or_default().iter().take_while(|&&b| b == 0).count();
    }
    match at == data.len() {
        true => Ok(out),
        false => Err(damaged()),
    }
}

fn damaged() -> Option<String> {
    Some("damaged xz".into())
}

fn byte(data: &[u8], at: usize) -> Result<usize, Option<String>> {
    data.get(at).map(|&b| usize::from(b)).ok_or_else(damaged)
}

/// The number stored in `data` at `at`, seven bits a byte (§ 1.2), which `at` then stands past.
fn number(data: &[u8], at: &mut usize) -> Result<u64, Option<String>> {
    let mut value = 0;
    for shift in (0..63).step_by(7) {
        let b = byte(data, *at)? as u64;
        *at += 1;
        value |= (b & 0x7f) << shift;
        if b & 0x80 == 0 {
            return Ok(value);
        }
    }
    Err(damaged())
}

/// The stream at `at` (§ 2.1), appended to `out`: where it ends.
fn stream(data: &[u8], at: usize, out: &mut Vec<u8>, limit: usize) -> Result<usize, Option<String>> {
    // § 2.1.1.2: the size of a check by its id
    let check = [0, 4, 8, 16, 32, 64][(byte(data, at + 7)? & 15).div_ceil(3)];
    let begin = at;
    let padded = |at: usize| begin + (at - begin).next_multiple_of(4);
    let mut at = at + 12;
    // § 3: blocks up to the index, which begins with 0
    while byte(data, at)? != 0 {
        let head = 4 * (byte(data, at)? + 1);
        let flags = byte(data, at + 1)?;
        let mut filter = at + 2;
        for bit in [0x40, 0x80] {
            if flags & bit != 0 {
                number(data, &mut filter)?;
            }
        }
        if flags & 0x3f != 0 || number(data, &mut filter)? != 0x21 {
            return Err(Some("xz: a filter other than LZMA2 is not supported".into()));
        }
        at = padded(chunks(data, at + head, out, limit)?) + check;
    }
    // § 4: the index, then the footer
    at += 1;
    for _ in 0..number(data, &mut at)?.saturating_mul(2) {
        number(data, &mut at)?;
    }
    let end = padded(at) + 4 + 12;
    if data.get(end - 2..end) != Some(b"YZ") {
        return Err(damaged());
    }
    Ok(end)
}

/// The LZMA2 chunks at `at`, appended to `out`: where they end.
fn chunks(data: &[u8], mut at: usize, out: &mut Vec<u8>, limit: usize) -> Result<usize, Option<String>> {
    let mut coder = Coder::new();
    let mut dictionary = None;
    loop {
        let control = byte(data, at)?;
        let short = |at: usize| Ok::<_, Option<String>>((byte(data, at)? << 8 | byte(data, at + 1)?) + 1);
        // bits 5 and 6 of a packed chunk: 1 begins the state anew, 2 its properties too, 3 the dictionary too
        let reset = control >> 5 & 3;
        let size = match control {
            0 => return Ok(at + 1),
            1 | 2 => short(at + 1)?,
            0x80.. => short(at + 1)? + ((control & 0x1f) << 16),
            _ => return Err(damaged()),
        };
        if out.len() + size > limit {
            return Err(None);
        }
        if control == 1 || control >= 0x80 && reset == 3 {
            dictionary = Some(out.len());
        }
        let dictionary = dictionary.ok_or_else(damaged)?;
        if control < 0x80 {
            out.extend_from_slice(data.get(at + 3..at + 3 + size).ok_or_else(damaged)?);
            at += 3 + size;
            continue;
        }
        let packed = short(at + 3)?;
        at += 5;
        if reset >= 2 {
            coder.properties(byte(data, at)?).ok_or_else(damaged)?;
            at += 1;
        }
        if reset >= 1 {
            coder.reset();
        }
        let packed = data.get(at..at + packed).ok_or_else(damaged)?;
        coder.run(packed, out, dictionary, size).ok_or_else(damaged)?;
        at += packed.len();
    }
}

/// The range decoder over one chunk. A read past its end gives `None`.
struct Bits<'a> {
    data: std::slice::Iter<'a, u8>,
    range: u32,
    code: u32,
}

impl<'a> Bits<'a> {
    fn new(data: &'a [u8]) -> Option<Self> {
        let code = u32::from_be_bytes(data.get(1..5)?.try_into().ok()?);
        (data[0] == 0).then(|| Bits { data: data[5..].iter(), range: u32::MAX, code })
    }

    fn fill(&mut self) -> Option<()> {
        if self.range < 1 << 24 {
            self.range <<= 8;
            self.code = self.code << 8 | u32::from(*self.data.next()?);
        }
        Some(())
    }

    fn bit(&mut self, chance: &mut u16) -> Option<usize> {
        self.fill()?;
        let bound = (self.range >> 11) * u32::from(*chance);
        if self.code < bound {
            self.range = bound;
            *chance += (2048 - *chance) >> 5;
            return Some(0);
        }
        self.range -= bound;
        self.code -= bound;
        *chance -= *chance >> 5;
        Some(1)
    }

    /// `n` bits of even chance.
    fn even(&mut self, n: usize) -> Option<usize> {
        let mut value = 0;
        for _ in 0..n {
            self.fill()?;
            self.range >>= 1;
            let one = self.code >= self.range;
            if one {
                self.code -= self.range;
            }
            value = value << 1 | usize::from(one);
        }
        Some(value)
    }

    /// `n` bits, the highest first, each one's chance by those before it.
    fn tree(&mut self, chances: &mut [u16], n: usize) -> Option<usize> {
        let mut m = 1;
        for _ in 0..n {
            m = m << 1 | self.bit(&mut chances[m])?;
        }
        Some(m - (1 << n))
    }

    /// [`Bits::tree`], the lowest first.
    fn reversed(&mut self, chances: &mut [u16], n: usize) -> Option<usize> {
        let (mut m, mut value) = (1, 0);
        for i in 0..n {
            let bit = self.bit(&mut chances[m])?;
            m = m << 1 | bit;
            value |= bit << i;
        }
        Some(value)
    }
}

const EVEN: u16 = 1024;

/// The chances of a match's length, less 2.
struct Length {
    choice: [u16; 2],
    short: [[[u16; 8]; 16]; 2],
    long: [u16; 256],
}

impl Length {
    fn new() -> Length {
        Length { choice: [EVEN; 2], short: [[[EVEN; 8]; 16]; 2], long: [EVEN; 256] }
    }

    fn read(&mut self, bits: &mut Bits, place: usize) -> Option<usize> {
        for (i, short) in self.short.iter_mut().enumerate() {
            if bits.bit(&mut self.choice[i])? == 0 {
                return Some(8 * i + bits.tree(&mut short[place], 3)?);
            }
        }
        Some(16 + bits.tree(&mut self.long, 8)?)
    }
}

/// The state of an LZMA decoder (LZMA specification, Igor Pavlov): the names there are given behind each.
struct Coder {
    /// `lc`, `lp`, `pb`.
    properties: (usize, usize, usize),
    state: usize,
    /// `rep0` to `rep3`, the last distances, less 1.
    last: [usize; 4],
    literal: Vec<[u16; 0x300]>,
    /// `IsMatch`, `IsRep0Long`.
    matched: [[u16; 16]; 12],
    long: [[u16; 16]; 12],
    /// `IsRep`, `IsRepG0`, `IsRepG1`, `IsRepG2`.
    repeated: [[u16; 12]; 4],
    /// `PosSlotDecoder`, `PosDecoders`, `AlignDecoder`.
    slot: [[u16; 64]; 4],
    distance: [u16; 115],
    align: [u16; 16],
    /// `LenDecoder`, `RepLenDecoder`.
    length: [Length; 2],
}

impl Coder {
    fn new() -> Coder {
        Coder {
            properties: (0, 0, 0),
            state: 0,
            last: [0; 4],
            literal: vec![[EVEN; 0x300]],
            matched: [[EVEN; 16]; 12],
            long: [[EVEN; 16]; 12],
            repeated: [[EVEN; 12]; 4],
            slot: [[EVEN; 64]; 4],
            distance: [EVEN; 115],
            align: [EVEN; 16],
            length: [Length::new(), Length::new()],
        }
    }

    fn properties(&mut self, byte: usize) -> Option<()> {
        self.properties = (byte % 9, byte / 9 % 5, byte / 45);
        (byte < 225 && self.properties.0 + self.properties.1 <= 4).then_some(())
    }

    fn reset(&mut self) {
        let (lc, lp, _) = self.properties;
        *self = Coder { properties: self.properties, literal: vec![[EVEN; 0x300]; 1 << (lc + lp)], ..Coder::new() };
    }

    /// Appends the `size` bytes `packed` holds to `out`, whose dictionary begins at `from`.
    fn run(&mut self, packed: &[u8], out: &mut Vec<u8>, from: usize, size: usize) -> Option<()> {
        let bits = &mut Bits::new(packed)?;
        let (lc, lp, pb) = self.properties;
        let end = out.len() + size;
        while out.len() < end {
            let at = out.len() - from;
            let (place, state) = (at & ((1 << pb) - 1), self.state);
            if bits.bit(&mut self.matched[state][place])? == 0 {
                let before = if at == 0 { 0 } else { usize::from(*out.last()?) };
                let chances = &mut self.literal[(at & ((1 << lp) - 1)) << lc | before >> (8 - lc)];
                let literal = if state < 7 {
                    bits.tree(chances, 8)?
                } else {
                    // the byte a match would have gone on with
                    let mut like = usize::from(*out[from..].get(at.checked_sub(self.last[0] + 1)?)?);
                    let (mut m, mut same) = (1, 0x100);
                    while m < 0x100 {
                        like <<= 1;
                        let next = like & same;
                        let bit = bits.bit(&mut chances[same + next + m])?;
                        m = m << 1 | bit;
                        same &= if bit == 1 { next } else { !next };
                    }
                    m - 0x100
                };
                out.push(literal as u8);
                self.state = match state {
                    0..4 => 0,
                    4..10 => state - 3,
                    _ => state - 6,
                };
                continue;
            }
            let after = |early: usize, late: usize| if state < 7 { early } else { late };
            let mut repeats = |i: usize| bits.bit(&mut self.repeated[i][state]);
            let length = if repeats(0)? == 0 {
                let length = self.length[0].read(bits, place)?;
                let distance = self.distance(bits, length)?;
                self.last = [distance, self.last[0], self.last[1], self.last[2]];
                self.state = after(7, 10);
                length + 2
            } else {
                let which = match repeats(1)? {
                    0 => 0,
                    _ if repeats(2)? == 0 => 1,
                    _ => 2 + repeats(3)?,
                };
                if which == 0 && bits.bit(&mut self.long[state][place])? == 0 {
                    self.state = after(9, 11);
                    1
                } else {
                    self.last[..=which].rotate_right(1);
                    self.state = after(8, 11);
                    self.length[1].read(bits, place)? + 2
                }
            };
            // a match lies in the dictionary and in the chunk
            if self.last[0] >= at || length > end - out.len() {
                return None;
            }
            for _ in 0..length {
                out.push(out[out.len() - 1 - self.last[0]]);
            }
        }
        Some(())
    }

    /// A distance less 1, for a match of `length` less 2.
    fn distance(&mut self, bits: &mut Bits, length: usize) -> Option<usize> {
        let slot = bits.tree(&mut self.slot[length.min(3)], 6)?;
        if slot < 4 {
            return Some(slot);
        }
        let n = (slot >> 1) - 1;
        let high = (2 | slot & 1) << n;
        Some(match slot < 14 {
            true => high + bits.reversed(&mut self.distance[high - slot..], n)?,
            false => high + (bits.even(n - 4)? << 4) + bits.reversed(&mut self.align, 4)?,
        })
    }
}

#[cfg(test)]
mod tests {
    /// What `xz -9e` makes of the lines `line I of I * I % 97`.
    const PACKED: &[u8] = &[
        253, 55, 122, 88, 90, 0, 0, 4, 230, 214, 180, 70, 4, 192, 177, 1, 159, 4, 33, 1, 28, 0, 0, 0, 0, 0, 0, 0, 151,
        41, 168, 230, 224, 2, 30, 0, 169, 93, 0, 54, 26, 74, 31, 8, 160, 38, 3, 77, 7, 39, 129, 70, 226, 40, 66, 141,
        138, 116, 176, 59, 0, 35, 10, 85, 87, 207, 46, 153, 185, 228, 144, 213, 140, 180, 10, 169, 144, 220, 247, 122,
        53, 143, 244, 242, 18, 161, 75, 63, 221, 28, 123, 14, 13, 149, 164, 217, 18, 137, 246, 204, 228, 15, 54, 181,
        229, 31, 167, 61, 106, 196, 109, 129, 198, 3, 64, 240, 179, 238, 205, 228, 111, 186, 58, 105, 46, 58, 41, 32,
        145, 34, 86, 35, 15, 231, 147, 189, 71, 20, 28, 58, 148, 42, 160, 5, 141, 179, 184, 115, 205, 170, 49, 144, 30,
        59, 78, 199, 176, 18, 2, 203, 137, 183, 153, 46, 122, 91, 194, 224, 188, 91, 149, 1, 5, 134, 86, 106, 170, 252,
        28, 116, 178, 3, 215, 132, 120, 186, 16, 43, 255, 63, 243, 97, 98, 172, 89, 231, 164, 196, 162, 14, 102, 94,
        59, 21, 118, 72, 51, 0, 0, 0, 0, 0, 69, 8, 247, 21, 95, 15, 187, 63, 0, 1, 205, 1, 159, 4, 0, 0, 41, 169, 105,
        177, 177, 196, 103, 251, 2, 0, 0, 0, 0, 4, 89, 90,
    ];

    #[test]
    fn a_file_of_xz_unpacks_within_its_limit() {
        let text: String = (0..40).map(|i| format!("line {i} of {}\n", i * i % 97)).collect();
        assert_eq!(super::unpack(PACKED, text.len()), Ok(text.clone().into_bytes()));
        assert_eq!(super::unpack(&PACKED.repeat(2), 1 << 20), Ok(text.repeat(2).into_bytes()));
        assert_eq!(super::unpack(PACKED, text.len() - 1), Err(None));
        for cut in 1..PACKED.len() {
            assert!(super::unpack(&PACKED[..cut], 1 << 20).is_err(), "{cut}");
        }
    }
}
