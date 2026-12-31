//! The size `\pdfximage` gives a PDF page (pdfTeX manual, "Graphics"; PDF 1.7 § 7.7.3). Anything this reader cannot be
//! sure of gives no size.

use std::collections::HashMap;

/// pdfTeX goes through a single-precision `float`: 439.363bp is 28902072sp, not 28902071sp.
fn bp_to_sp(bp: f64) -> i64 {
    (f64::from(bp as f32) * 65781.76 + 0.5).floor() as i64
}

pub fn page_box(pdf: &[u8], which: &str, page: i64) -> Option<(i64, i64)> {
    if find(pdf, b"/UserUnit").is_some() || page < 1 {
        return None;
    }
    let mut left = MAX_INFLATED;
    match Objects::read(pdf, &mut left).and_then(|objects| objects.page(page)) {
        Some(Some(attrs)) => attrs.size(which),
        Some(None) => None,
        None if page == 1 => only_box(pdf, which, &mut left),
        None => None,
    }
}

#[derive(Clone, Copy, Default)]
struct Attrs {
    media: Option<[f64; 4]>,
    crop: Option<[f64; 4]>,
    rotate: i64,
    unread: bool,
}

impl Attrs {
    fn size(&self, which: &str) -> Option<(i64, i64)> {
        let media = self.media?;
        let b = match which {
            "media" => media,
            "crop" => {
                let c = self.crop.unwrap_or(media);
                [c[0].max(media[0]), c[1].max(media[1]), c[2].min(media[2]), c[3].min(media[3])]
            }
            _ => return None,
        };
        let (w, h) = (b[2] - b[0], b[3] - b[1]);
        if w <= 0.0 || h <= 0.0 {
            return None;
        }
        match self.rotate.rem_euclid(360) {
            0 | 180 => Some((bp_to_sp(w), bp_to_sp(h))),
            90 | 270 => Some((bp_to_sp(h), bp_to_sp(w))),
            _ => None,
        }
    }
}

struct Objects<'a> {
    bodies: Bodies<'a>,
    root: u32,
}

struct Bodies<'a> {
    of: HashMap<u32, Vec<std::borrow::Cow<'a, [u8]>>>,
    /// Bounds what references may lead to: any number of them may name one large object.
    left: std::cell::Cell<usize>,
}

impl<'a> Bodies<'a> {
    fn add(&mut self, n: u32, body: std::borrow::Cow<'a, [u8]>) {
        let list = self.of.entry(n).or_default();
        if list.len() < 2 && !list.iter().any(|b| trim(b) == trim(&body)) {
            list.push(body);
        }
    }

    fn one(&self, n: u32) -> Option<&[u8]> {
        match self.of.get(&n)?.as_slice() {
            [body] => Some(body),
            _ => None,
        }
    }

    fn resolved<'b>(&'b self, v: &'b [u8]) -> Option<&'b [u8]> {
        let Some(n) = reference(v) else { return Some(v) };
        let body = self.one(n)?;
        self.left.set(self.left.get().checked_sub(body.len())?);
        Some(trim(body))
    }
}

impl<'a> Objects<'a> {
    fn read(pdf: &'a [u8], left: &mut usize) -> Option<Self> {
        let mut bodies = Bodies { of: HashMap::new(), left: MAX_INFLATED.into() };
        let mut roots = Vec::new();
        let mut at = 0;
        let (mut object_ends, mut stream_ends) = (Next::new(pdf, b"endobj"), Next::new(pdf, b"endstream"));
        let mut streams = Vec::new();
        while let Some(i) = find(&pdf[at..], b"obj") {
            let k = at + i;
            at = k + 3;
            let Some(n) = object_number(pdf, k) else { continue };
            if pdf.get(k + 3).is_some_and(|c| !is_delimiter(*c)) {
                continue;
            }
            let rest = &pdf[k + 3..];
            let end = object_ends.from(k + 3).map_or(rest.len(), |e| e - (k + 3));
            let body = &rest[..end];
            match stream_start(body) {
                Some(s) => {
                    let dict = &body[..s.0];
                    let len = value(dict, b"/Length").and_then(|v| int(v).filter(|_| reference(v).is_none()));
                    let data_end = match len.and_then(|l| usize::try_from(l).ok()) {
                        Some(l) if l <= rest.len() - s.1 => s.1 + l,
                        _ => stream_ends.from(k + 3 + s.1)? - (k + 3),
                    };
                    at = k + 3 + data_end;
                    let kind = value(dict, b"/Type").and_then(name);
                    if kind == Some(&b"XRef"[..]) {
                        roots.extend(value(dict, b"/Root").and_then(reference));
                    }
                    if kind == Some(&b"ObjStm"[..]) {
                        streams.push((dict, &rest[s.1..data_end]));
                    }
                    bodies.add(n, std::borrow::Cow::Borrowed(dict));
                }
                None => {
                    at = k + 3 + end;
                    bodies.add(n, std::borrow::Cow::Borrowed(body));
                }
            }
        }
        roots.extend(after(pdf, b"trailer").filter_map(|t| value(skip_space(t), b"/Root").and_then(reference)));
        for (dict, data) in streams {
            let data = match unfiltered(&bodies, dict, data, left) {
                Some(data) => data,
                None if *left == 0 => return None,
                None => continue,
            };
            let (Some(count), Some(first)) = (value(dict, b"/N").and_then(int), value(dict, b"/First").and_then(int))
            else {
                continue;
            };
            let first = usize::try_from(first).ok()?;
            let head: Vec<i64> = std::str::from_utf8(data.get(..first)?)
                .ok()?
                .split_ascii_whitespace()
                .map(|w| w.parse().ok())
                .collect::<Option<_>>()?;
            if !head.len().is_multiple_of(2) || head.len() / 2 != usize::try_from(count).ok()? {
                return None;
            }
            let mut copies = data.len();
            for (j, pair) in head.chunks(2).enumerate() {
                let start = first + usize::try_from(pair[1]).ok()?;
                let end =
                    head.get(2 * j + 3).map_or(Some(data.len()), |o| usize::try_from(*o).ok().map(|o| first + o))?;
                let body = data.get(start..end)?.to_vec();
                copies = copies.checked_sub(body.len())?;
                bodies.add(u32::try_from(pair[0]).ok()?, std::borrow::Cow::Owned(body));
            }
        }
        roots.sort_unstable();
        roots.dedup();
        let [root] = roots[..] else { return None };
        Some(Self { bodies, root })
    }

    fn get(&self, n: u32) -> Option<&[u8]> {
        self.bodies.one(n)
    }

    fn resolve<'b>(&'b self, v: &'b [u8]) -> Option<&'b [u8]> {
        self.bodies.resolved(v)
    }

    fn page(&self, page: i64) -> Option<Option<Attrs>> {
        let catalog = self.get(self.root)?;
        let pages = reference(value(catalog, b"/Pages")?)?;
        let mut found = Vec::new();
        let mut seen = std::collections::HashSet::new();
        self.walk(pages, Attrs::default(), &mut found, &mut seen, 0)?;
        let count = self.resolve(value(self.get(pages)?, b"/Count")?).and_then(int)?;
        if usize::try_from(count).ok()? != found.len() {
            return None;
        }
        Some(found.get(usize::try_from(page - 1).ok()?).copied().flatten())
    }

    fn walk(
        &self,
        node: u32,
        mut attrs: Attrs,
        found: &mut Vec<Option<Attrs>>,
        seen: &mut std::collections::HashSet<u32>,
        depth: usize,
    ) -> Option<()> {
        const MAX_DEPTH: usize = 64;
        if depth > MAX_DEPTH || !seen.insert(node) {
            return None;
        }
        let dict = self.get(node)?;
        for (key, slot) in [(&b"/MediaBox"[..], &mut attrs.media), (&b"/CropBox"[..], &mut attrs.crop)] {
            if let Some(v) = value(dict, key) {
                match self.resolve(v).and_then(rectangle) {
                    Some(r) => *slot = Some(r),
                    None => attrs.unread = true,
                }
            }
        }
        if let Some(v) = value(dict, b"/Rotate") {
            match self.resolve(v).and_then(int) {
                Some(r) => attrs.rotate = r,
                None => attrs.unread = true,
            }
        }
        let kind = value(dict, b"/Type").and_then(name);
        match value(dict, b"/Kids") {
            Some(kids) if kind != Some(&b"Page"[..]) => {
                let kids = self.resolve(kids)?;
                let inner = kids.strip_prefix(b"[")?.strip_suffix(b"]")?;
                for kid in references(inner)? {
                    self.walk(kid, attrs, found, seen, depth + 1)?;
                }
            }
            _ if kind == Some(&b"Page"[..]) => found.push((!attrs.unread).then_some(attrs)),
            _ => return None,
        }
        Some(())
    }
}

/// tex.web § 7.4, tex.web § 7.4.4.4
fn unfiltered<'b>(bodies: &'b Bodies<'_>, dict: &'b [u8], data: &[u8], left: &mut usize) -> Option<Vec<u8>> {
    let listed = |key: &[u8]| -> Option<Vec<&[u8]>> {
        let Some(v) = value(dict, key) else { return Some(Vec::new()) };
        let v = bodies.resolved(v)?;
        let Some(mut rest) = v.strip_prefix(b"[") else { return Some(vec![v]) };
        let mut items = Vec::new();
        loop {
            rest = skip_space(rest);
            if rest.starts_with(b"]") {
                return Some(items);
            }
            let n = item_len(rest)?;
            items.push(bodies.resolved(&rest[..n])?);
            rest = &rest[n..];
        }
    };
    let (filters, parms) = (listed(b"/Filter")?, listed(b"/DecodeParms")?);
    let mut data = std::borrow::Cow::Borrowed(data);
    for (i, filter) in filters.iter().enumerate() {
        (name(filter)? == b"FlateDecode").then_some(())?;
        data = inflate_zlib(&data, left)?.into();
        let Some(parm) = parms.get(i).filter(|p| p.starts_with(b"<<")) else { continue };
        let entry = |key: &[u8], default: i64| match value(parm, key) {
            Some(v) => int(bodies.resolved(v)?).and_then(|n| usize::try_from(n).ok()),
            None => usize::try_from(default).ok(),
        };
        match entry(b"/Predictor", 1)? {
            1 => {}
            10.. => {
                let pixel = entry(b"/Colors", 1)?.checked_mul(entry(b"/BitsPerComponent", 8)?)?;
                let row = pixel.checked_mul(entry(b"/Columns", 1)?)?.div_ceil(8);
                data = unpredicted(&data, row, pixel.div_ceil(8))?.into();
            }
            _ => return None,
        }
    }
    Some(data.into_owned())
}

/// tex.web § 6
fn unpredicted(data: &[u8], row: usize, step: usize) -> Option<Vec<u8>> {
    let step = step.max(1);
    (row > 0 && row < data.len() && data.len().is_multiple_of(row + 1)).then_some(())?;
    let mut out: Vec<u8> = Vec::with_capacity(data.len());
    for line in data.chunks(row + 1) {
        let start = out.len();
        for (i, &byte) in line[1..].iter().enumerate() {
            let left = if i < step { 0 } else { out[start + i - step] };
            let up = if start == 0 { 0 } else { out[start - row + i] };
            let corner = if start == 0 || i < step { 0 } else { out[start - row + i - step] };
            let add = match line[0] {
                0 => 0,
                1 => left,
                2 => up,
                3 => ((u16::from(left) + u16::from(up)) / 2) as u8,
                4 => {
                    let p = i16::from(left) + i16::from(up) - i16::from(corner);
                    let near = |v: u8| (p - i16::from(v)).abs();
                    if near(left) <= near(up) && near(left) <= near(corner) {
                        left
                    } else if near(up) <= near(corner) {
                        up
                    } else {
                        corner
                    }
                }
                _ => return None,
            };
            out.push(byte.wrapping_add(add));
        }
    }
    Some(out)
}

fn only_box(pdf: &[u8], which: &str, left: &mut usize) -> Option<(i64, i64)> {
    let mut texts = vec![pdf.to_vec()];
    let mut at = 0;
    while let Some(i) = find(&pdf[at..], b"stream") {
        let start = at + i + 6;
        at = start;
        let body = match pdf.get(start..)? {
            [b'\r', b'\n', ..] => start + 2,
            [b'\n', ..] => start + 1,
            _ => continue,
        };
        match inflate_zlib(&pdf[body..], left) {
            Some(text) => texts.push(text),
            None if *left == 0 => return None,
            None => {}
        }
    }
    let (mut pages, mut media, mut crop) = (0, None, None);
    for text in &texts {
        for rest in after(text, b"/Type") {
            let rest = skip_space(rest);
            if rest.starts_with(b"/Page") && !rest[5..].first().is_some_and(|c| c.is_ascii_alphanumeric()) {
                pages += 1;
            }
        }
        if numbers_after(text, b"/Rotate").iter().any(|r| r.first() != Some(&0.0)) {
            return None;
        }
        for (key, slot) in [(&b"/MediaBox"[..], &mut media), (&b"/CropBox"[..], &mut crop)] {
            for b in numbers_after(text, key) {
                if b.len() != 4 || slot.is_some_and(|s: [f64; 4]| s[..] != b[..]) {
                    return None;
                }
                *slot = Some([b[0], b[1], b[2], b[3]]);
            }
        }
    }
    let certain = pages == 1 || (pages > 1 && crop.is_none_or(|c| Some(c) == media));
    let norm = |b: [f64; 4]| [b[0].min(b[2]), b[1].min(b[3]), b[0].max(b[2]), b[1].max(b[3])];
    certain.then_some(())?;
    Attrs { media: media.map(norm), crop: crop.map(norm), ..Attrs::default() }.size(which)
}

fn is_delimiter(c: u8) -> bool {
    c.is_ascii_whitespace() || b"()<>[]{}/%".contains(&c)
}

fn trim(s: &[u8]) -> &[u8] {
    let s = skip_space(s);
    let n = s.iter().rev().take_while(|c| c.is_ascii_whitespace()).count();
    &s[..s.len() - n]
}

fn object_number(pdf: &[u8], k: usize) -> Option<u32> {
    let before = &pdf[..k];
    let digits = |s: &[u8]| s.iter().rev().take_while(|c| c.is_ascii_digit()).count();
    let ws = |s: &[u8]| s.iter().rev().take_while(|c| c.is_ascii_whitespace()).count();
    let a = ws(before);
    if a == 0 {
        return None;
    }
    let generation = digits(&before[..k - a]);
    let b = ws(&before[..k - a - generation]);
    let num_end = k - a - generation - b;
    let num = digits(&before[..num_end]);
    if generation == 0 || b == 0 || num == 0 || (num_end > num && !is_delimiter(before[num_end - num - 1])) {
        return None;
    }
    std::str::from_utf8(&before[num_end - num..num_end]).ok()?.parse().ok()
}

fn stream_start(body: &[u8]) -> Option<(usize, usize)> {
    let close = rfind_dict_end(body)?;
    let rest = &body[close..];
    let s = skip_space(rest);
    let at = close + (rest.len() - s.len());
    let data = match s.strip_prefix(b"stream")? {
        [b'\r', b'\n', ..] => at + 8,
        [b'\n', ..] => at + 7,
        _ => return None,
    };
    Some((close, data))
}

fn rfind_dict_end(body: &[u8]) -> Option<usize> {
    let s = skip_space(body);
    let off = body.len() - s.len();
    s.starts_with(b"<<").then_some(())?;
    Some(off + skip_value(s)?)
}

fn skip_value(s: &[u8]) -> Option<usize> {
    let mut depth = 0i32;
    let mut i = 0;
    while i < s.len() {
        match s[i] {
            b'(' => {
                let mut nest = 0;
                while i < s.len() {
                    match s[i] {
                        b'\\' => i += 1,
                        b'(' => nest += 1,
                        b')' => {
                            nest -= 1;
                            if nest == 0 {
                                break;
                            }
                        }
                        _ => {}
                    }
                    i += 1;
                }
            }
            b'%' => {
                while i < s.len() && s[i] != b'\n' && s[i] != b'\r' {
                    i += 1;
                }
            }
            b'<' if s.get(i + 1) == Some(&b'<') => {
                depth += 1;
                i += 1;
            }
            b'>' if s.get(i + 1) == Some(&b'>') => {
                depth -= 1;
                i += 1;
            }
            b'<' => {
                while i < s.len() && s[i] != b'>' {
                    i += 1;
                }
            }
            b'[' => depth += 1,
            b']' => depth -= 1,
            _ => {}
        }
        i += 1;
        if depth == 0 {
            if i > s.len() {
                return None;
            }
            if matches!(s[0], b'<' | b'[' | b'(') {
                return Some(i);
            }
            let n = s[1..].iter().position(|c| is_delimiter(*c)).map_or(s.len(), |p| p + 1);
            return Some(n);
        }
    }
    None
}

fn value<'a>(dict: &'a [u8], key: &[u8]) -> Option<&'a [u8]> {
    let s = skip_space(dict);
    let mut i = s.strip_prefix(b"<<").map(|_| 2)?;
    loop {
        i += s[i..].len() - skip_space(&s[i..]).len();
        let rest = &s[i..];
        if rest.starts_with(b">>") || rest.is_empty() {
            return None;
        }
        rest.starts_with(b"/").then_some(())?;
        let klen = 1 + rest[1..].iter().position(|c| is_delimiter(*c)).unwrap_or(rest.len() - 1);
        let this = &rest[..klen];
        i += klen;
        i += s[i..].len() - skip_space(&s[i..]).len();
        let v = &s[i..];
        let vlen = item_len(v)?;
        if this == key {
            return Some(&v[..vlen]);
        }
        i += vlen;
    }
}

fn item_len(v: &[u8]) -> Option<usize> {
    if let Some(n) = reference_len(v) {
        return Some(n);
    }
    if v.starts_with(b"/") {
        return Some(1 + v[1..].iter().position(|c| is_delimiter(*c)).unwrap_or(v.len() - 1));
    }
    skip_value(v)
}

fn reference_len(v: &[u8]) -> Option<usize> {
    let digits = |at: usize| v[at..].iter().take_while(|c| c.is_ascii_digit()).count();
    let spaces = |at: usize| v[at..].iter().take_while(|c| c.is_ascii_whitespace()).count();
    let mut at = digits(0);
    for want_digits in [false, true, false] {
        let n = if want_digits { digits(at) } else { spaces(at) };
        if n == 0 {
            return None;
        }
        at += n;
    }
    (v.get(at) == Some(&b'R') && v.get(at + 1).is_none_or(|c| is_delimiter(*c)) && at > 0).then_some(at + 1)
}

fn reference(v: &[u8]) -> Option<u32> {
    let mut it = std::str::from_utf8(v).ok()?.split_ascii_whitespace();
    let (n, g, r) = (it.next()?, it.next()?, it.next()?);
    (it.next().is_none() && r == "R" && g.parse::<u32>().is_ok()).then_some(())?;
    n.parse().ok()
}

fn references(v: &[u8]) -> Option<Vec<u32>> {
    let toks: Vec<&str> = std::str::from_utf8(v).ok()?.split_ascii_whitespace().collect();
    toks.len().is_multiple_of(3).then_some(())?;
    toks.chunks(3).map(|t| (t[2] == "R" && t[1].parse::<u32>().is_ok()).then(|| t[0].parse().ok()).flatten()).collect()
}

fn name(v: &[u8]) -> Option<&[u8]> {
    let v = trim(v).strip_prefix(b"/")?;
    Some(&v[..v.iter().position(|c| is_delimiter(*c)).unwrap_or(v.len())])
}

fn int(v: &[u8]) -> Option<i64> {
    std::str::from_utf8(trim(v)).ok()?.parse().ok()
}

fn rectangle(v: &[u8]) -> Option<[f64; 4]> {
    let inner = trim(v).strip_prefix(b"[")?.strip_suffix(b"]")?;
    let n: Vec<f64> =
        std::str::from_utf8(inner).ok()?.split_ascii_whitespace().map(|w| w.parse().ok()).collect::<Option<_>>()?;
    let [a, b, c, d] = n[..] else { return None };
    Some([a.min(c), b.min(d), a.max(c), b.max(d)])
}

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

fn after<'a>(text: &'a [u8], key: &'static [u8]) -> impl Iterator<Item = &'a [u8]> {
    let mut at = find(text, key);
    std::iter::from_fn(move || {
        let start = at? + key.len();
        at = find(&text[start..], key).map(|i| start + i);
        Some(&text[start..at.unwrap_or(text.len())])
    })
}

struct Next<'a> {
    hay: &'a [u8],
    needle: &'a [u8],
    found: Option<usize>,
}

impl<'a> Next<'a> {
    fn new(hay: &'a [u8], needle: &'a [u8]) -> Self {
        Next { hay, needle, found: find(hay, needle) }
    }

    fn from(&mut self, at: usize) -> Option<usize> {
        if self.found.is_some_and(|found| found < at) {
            self.found = find(&self.hay[at..], self.needle).map(|i| at + i);
        }
        self.found
    }
}

/// tex.web § 7.2.3
fn skip_space(mut s: &[u8]) -> &[u8] {
    loop {
        let n = s.iter().take_while(|c| c.is_ascii_whitespace()).count();
        s = &s[n..];
        match s.first() {
            Some(b'%') => s = &s[s.iter().position(|c| matches!(c, b'\n' | b'\r')).unwrap_or(s.len())..],
            _ => return s,
        }
    }
}

fn numbers_after(text: &[u8], key: &'static [u8]) -> Vec<Vec<f64>> {
    let mut out = Vec::new();
    for rest in after(text, key) {
        let rest = skip_space(rest);
        let (body, bracketed) = match rest.strip_prefix(b"[") {
            Some(r) => (&r[..r.iter().position(|&c| c == b']').unwrap_or(r.len())], true),
            None => (&rest[..rest.iter().position(|&c| c == b'/' || c == b'>').unwrap_or(rest.len())], false),
        };
        let nums: Vec<f64> = std::str::from_utf8(body)
            .unwrap_or("")
            .split_ascii_whitespace()
            .map_while(|w| w.parse().ok())
            .take(if bracketed { 4 } else { 1 })
            .collect();
        if nums.is_empty() || (!bracketed && body.contains(&b'R')) {
            out.push(Vec::new());
        } else {
            out.push(nums);
        }
    }
    out
}

fn inflate_zlib(data: &[u8], left: &mut usize) -> Option<Vec<u8>> {
    let (cmf, flg) = (*data.first()?, *data.get(1)?);
    if cmf & 0x0f != 8 || (u16::from(cmf) << 8 | u16::from(flg)) % 31 != 0 || flg & 0x20 != 0 {
        return None;
    }
    inflate(&data[2..], left)
}

struct Bits<'a> {
    data: &'a [u8],
    pos: usize,
    bit: u32,
}

impl Bits<'_> {
    fn get(&mut self, n: u32) -> Option<u32> {
        let mut v = 0;
        for i in 0..n {
            let byte = *self.data.get(self.pos)?;
            v |= u32::from((byte >> self.bit) & 1) << i;
            self.bit += 1;
            if self.bit == 8 {
                self.bit = 0;
                self.pos += 1;
            }
        }
        Some(v)
    }

    fn decode(&mut self, h: &(Vec<u16>, Vec<u16>)) -> Option<u16> {
        let (mut code, mut first, mut index) = (0i32, 0i32, 0i32);
        for len in 1..h.0.len() {
            code |= self.get(1)? as i32;
            let count = i32::from(h.0[len]);
            if code - count < first {
                return h.1.get((index + code - first) as usize).copied();
            }
            index += count;
            first = (first + count) << 1;
            code <<= 1;
        }
        None
    }
}

/// tex.web § 3.2.7
const MAX_CODE_BITS: usize = 15;

fn huffman(lengths: &[u8]) -> (Vec<u16>, Vec<u16>) {
    let mut counts = vec![0u16; MAX_CODE_BITS + 1];
    for &l in lengths {
        counts[l as usize] += 1;
    }
    counts[0] = 0;
    let mut offs = [0u16; MAX_CODE_BITS + 1];
    for len in 1..MAX_CODE_BITS {
        offs[len + 1] = offs[len] + counts[len];
    }
    let mut symbols = vec![0u16; lengths.len()];
    for (s, &l) in lengths.iter().enumerate() {
        if l != 0 {
            symbols[offs[l as usize] as usize] = s as u16;
            offs[l as usize] += 1;
        }
    }
    (counts, symbols)
}

const LBASE: [u16; 29] =
    [3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131, 163, 195, 227, 258];
const LEXT: [u8; 29] = [0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0];
const DBASE: [u16; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537, 2049, 3073, 4097, 6145,
    8193, 12289, 16385, 24577,
];
const DEXT: [u8; 30] =
    [0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13, 13];

const MAX_INFLATED: usize = 64 << 20;

fn inflate(data: &[u8], left: &mut usize) -> Option<Vec<u8>> {
    let mut b = Bits { data, pos: 0, bit: 0 };
    let mut out: Vec<u8> = Vec::new();
    let done = inflate_into(&mut b, &mut out, *left);
    *left = left.saturating_sub(b.pos + out.len());
    done.filter(|()| *left > 0).map(|()| out)
}

fn inflate_into(b: &mut Bits, out: &mut Vec<u8>, most: usize) -> Option<()> {
    let data = b.data;
    loop {
        let last = b.get(1)?;
        match b.get(2)? {
            0 => {
                if b.bit != 0 {
                    (b.bit, b.pos) = (0, b.pos + 1);
                }
                let len = usize::from(u16::from_le_bytes([*data.get(b.pos)?, *data.get(b.pos + 1)?]));
                out.extend_from_slice(data.get(b.pos + 4..b.pos + 4 + len)?);
                b.pos += 4 + len;
            }
            kind @ (1 | 2) => {
                let (lit, dist) = match kind {
                    1 => {
                        let mut l = [8u8; 288];
                        l[144..256].fill(9);
                        l[256..280].fill(7);
                        (huffman(&l), huffman(&[5u8; 30]))
                    }
                    _ => {
                        let (nlen, ndist, ncode) =
                            (b.get(5)? as usize + 257, b.get(5)? as usize + 1, b.get(4)? as usize + 4);
                        const ORDER: [usize; 19] = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];
                        let mut cl = [0u8; 19];
                        for &o in &ORDER[..ncode] {
                            cl[o] = b.get(3)? as u8;
                        }
                        let ch = huffman(&cl);
                        let mut lengths = Vec::with_capacity(nlen + ndist);
                        while lengths.len() < nlen + ndist {
                            match b.decode(&ch)? {
                                s @ 0..=15 => lengths.push(s as u8),
                                16 => {
                                    let prev = *lengths.last()?;
                                    lengths.extend(std::iter::repeat_n(prev, 3 + b.get(2)? as usize));
                                }
                                17 => lengths.extend(std::iter::repeat_n(0, 3 + b.get(3)? as usize)),
                                _ => lengths.extend(std::iter::repeat_n(0, 11 + b.get(7)? as usize)),
                            }
                        }
                        (huffman(lengths.get(..nlen)?), huffman(lengths.get(nlen..nlen + ndist)?))
                    }
                };
                loop {
                    if b.pos + out.len() > most {
                        return None;
                    }
                    match b.decode(&lit)? {
                        s @ 0..=255 => out.push(s as u8),
                        256 => break,
                        s => {
                            let i = usize::from(s - 257);
                            let len = usize::from(*LBASE.get(i)?) + b.get(u32::from(LEXT[i]))? as usize;
                            let d = usize::from(b.decode(&dist)?);
                            let back = usize::from(*DBASE.get(d)?) + b.get(u32::from(DEXT[d]))? as usize;
                            let from = out.len().checked_sub(back)?;
                            for k in 0..len {
                                out.push(out[from + k]);
                            }
                        }
                    }
                }
            }
            _ => return None,
        }
        if b.pos + out.len() > most {
            return None;
        }
        if last == 1 {
            return Some(());
        }
    }
}

/// Pixels at the file's resolution, each rounded as C's `(int)(x+0.5)`, in scaled points.
pub fn raster_size(data: &[u8], default_dpi: i64) -> Option<(i64, i64)> {
    let (w, h, xr, yr) = png_info(data).or_else(|| jpeg_info(data))?;
    let tiny = |r: i64| (1..5).contains(&r);
    let (xr, yr) = match (xr, yr) {
        (x, y) if x > 65535 || y > 65535 => return None,
        (x, y) if tiny(x) != tiny(y) => return None,
        (x, y) if tiny(x) && tiny(y) => (0, 0),
        (x, 0) if x > 0 => (x, x),
        (0, y) if y > 0 => (y, y),
        xy => xy,
    };
    let (xr, yr) = if xr == 0 { (default_dpi, default_dpi) } else { (xr, yr) };
    if xr <= 0 || yr <= 0 {
        return None;
    }
    let scale = |px: i64, r: i64| (7227 * 65536 * px * 2 + 100 * r) / (2 * 100 * r);
    Some((scale(w, xr), scale(h, yr)))
}

pub fn eps_page_size(eps: &[u8]) -> Option<(i64, i64)> {
    if eps.len() > 30 && eps.starts_with(b"\xC5\xD0\xD3\xC6") {
        let word = |at: usize| u32::from_le_bytes([eps[at], eps[at + 1], eps[at + 2], eps[at + 3]]) as usize;
        let (offset, length) = (word(4), word(8));
        return bounding_box(eps.get(offset..offset.checked_add(length)?)?);
    }
    bounding_box(eps)
}

fn bounding_box(eps: &[u8]) -> Option<(i64, i64)> {
    if !eps.starts_with(b"%!") {
        return None;
    }
    for line in eps.split(|&b| b == b'\n').skip(1) {
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        if line.contains(&b'\r') {
            return None;
        }
        if line.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        if !line.starts_with(b"%") || line.starts_with(b"%%EndComments") {
            return None;
        }
        let Some(rest) = line.strip_prefix(b"%%BoundingBox:") else { continue };
        let rest = String::from_utf8_lossy(rest);
        let n: Vec<i64> = rest.split_whitespace().take(4).map_while(|v| v.parse().ok()).collect();
        let [llx, lly, urx, ury] = n[..] else { return None };
        let (w, h) = (urx.checked_sub(llx)?, ury.checked_sub(lly)?);
        return (w > 0 && h > 0).then(|| (bp_to_sp(w as f64), bp_to_sp(h as f64)));
    }
    None
}

fn png_info(b: &[u8]) -> Option<(i64, i64, i64, i64)> {
    if !b.starts_with(b"\x89PNG\r\n\x1a\n") {
        return None;
    }
    let be = |at: usize| -> Option<i64> { Some(i64::from(u32::from_be_bytes(b.get(at..at + 4)?.try_into().ok()?))) };
    let (w, h) = (be(16)?, be(20)?);
    let (mut xr, mut yr, mut i) = (0, 0, 8);
    while i + 8 <= b.len() {
        let n = usize::try_from(be(i)?).ok()?;
        match b.get(i + 4..i + 8)? {
            b"pHYs" if *b.get(i + 16)? == 1 => {
                let r = |ppm: i64| (ppm * 254 + 5000) / 10000;
                (xr, yr) = (r(be(i + 8)?), r(be(i + 12)?));
            }
            b"IDAT" | b"IEND" => break,
            _ => {}
        }
        i += 12 + n;
    }
    Some((w, h, xr, yr))
}

pub struct RecodedPng {
    pub width: u64,
    pub height: u64,
    pub alpha: bool,
}

pub fn recoded_png(b: &[u8]) -> Option<RecodedPng> {
    let (width, height, ..) = png_info(b)?;
    let (alpha, interlaced) = (b.get(25)? & 4 != 0, *b.get(28)? != 0);
    let (width, height) = (u64::try_from(width).ok()?, u64::try_from(height).ok()?);
    (alpha || interlaced).then_some(RecodedPng { width, height, alpha })
}

/// pdfTeX (writeimg.c `check_type_by_header`) and LuaTeX take an image's type from its first bytes,
/// and from the name's extension only where these say nothing.
pub fn image_type(ext: &str, data: &[u8]) -> String {
    let heads: [(&[u8], &str); 4] =
        [(b"\x89PNG\r\n\x1a\n", "png"), (b"\xff\xd8", "jpg"), (b"%PDF-", "pdf"), (b"\x97JB2\r\n\x1a\n", "jb2")];
    match heads.iter().find(|(head, _)| data.starts_with(head)) {
        Some(&(_, kind)) => kind.to_string(),
        None => ext.to_ascii_lowercase(),
    }
}

/// Why pdfTeX dies on the image file `ext` names: only what it certainly cannot read, such as a cut
/// download or a Git LFS pointer.
pub fn damaged(ext: &str, data: &[u8]) -> Option<&'static str> {
    match image_type(ext, data).as_str() {
        "png" if !data.starts_with(b"\x89PNG\r\n\x1a\n") => Some("not a PNG file"),
        "png" => (!png_ends(data)).then_some("the PNG file is cut off"),
        "jpg" | "jpeg" if !data.starts_with(&[0xff, 0xd8]) => Some("not a JPEG file"),
        "jpg" | "jpeg" => jpeg_fault(data),
        "pdf" => find(&data[..data.len().min(1024)], b"%PDF-").is_none().then_some("not a PDF file"),
        _ => None,
    }
}

/// Whether every chunk up to `IEND` is there.
fn png_ends(b: &[u8]) -> bool {
    let mut i: usize = 8;
    while let Some(head) = b.get(i..).and_then(|rest| rest.first_chunk::<8>()) {
        let n = u32::from_be_bytes([head[0], head[1], head[2], head[3]]) as usize;
        if &head[4..] == b"IEND" {
            return true;
        }
        i = i.saturating_add(n).saturating_add(12);
    }
    false
}

/// What keeps the frame header, which says the size, from being reached.
fn jpeg_fault(b: &[u8]) -> Option<&'static str> {
    let mut i = 2;
    loop {
        let Some(&[mark, m, high, low]) = b.get(i..).and_then(|rest| rest.first_chunk::<4>()) else {
            return Some("the JPEG file is cut off");
        };
        match (mark, m) {
            (0xff, 0xc0..=0xc3 | 0xc5..=0xc7 | 0xc9..=0xcb | 0xcd..=0xcf) => return None,
            (0xff, 0xff) => i += 1,
            (0xff, _) => i += 2 + usize::from(u16::from_be_bytes([high, low])),
            _ => return Some("the JPEG file has no marker where one is due"),
        }
    }
}

fn jpeg_info(b: &[u8]) -> Option<(i64, i64, i64, i64)> {
    if !b.starts_with(&[0xff, 0xd8]) {
        return None;
    }
    let be = |at: usize| -> Option<i64> { Some(i64::from(u16::from_be_bytes(b.get(at..at + 2)?.try_into().ok()?))) };
    let (mut xr, mut yr, mut jfif, mut exif, mut i) = (0, 0, false, false, 2);
    while i + 4 <= b.len() {
        if b[i] != 0xff {
            return None;
        }
        let m = b[i + 1];
        let n = usize::try_from(be(i + 2)?).ok()?;
        if m == 0xe0 && b.get(i + 4..i + 9) == Some(b"JFIF\0") {
            jfif = true;
            let (dx, dy) = (be(i + 12)?, be(i + 14)?);
            (xr, yr) = match b.get(i + 11)? {
                1 => (dx, dy),
                2 => ((dx * 254 + 50) / 100, (dy * 254 + 50) / 100),
                _ => (0, 0),
            };
        }
        if m == 0xe1 && b.get(i + 4..i + 8) == Some(b"Exif") {
            exif = true;
        }
        if matches!(m, 0xc0..=0xc3 | 0xc5..=0xc7 | 0xc9..=0xcb | 0xcd..=0xcf) {
            if exif && (!jfif || xr == 0) {
                return None;
            }
            return Some((be(i + 7)?, be(i + 5)?, xr, yr));
        }
        i += 2 + n;
    }
    None
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_damaged_image_is_told_from_a_whole_one_in_any_layout() {
        let chunk = |kind: &[u8], data: &[u8]| [&(data.len() as u32).to_be_bytes()[..], kind, data, &[0; 4]].concat();
        let png = |chunks: &[Vec<u8>]| [b"\x89PNG\r\n\x1a\n".to_vec(), chunks.concat()].concat();
        let (head, body, end) = (chunk(b"IHDR", &[0; 13]), chunk(b"IDAT", &[1; 9]), chunk(b"IEND", b""));
        let frame = [0xff, 0xc0, 0, 4, 0, 0];
        let jpeg = |before: &[u8]| [&[0xff, 0xd8], before, &frame].concat();
        for (ext, whole) in [
            ("png", png(&[head.clone(), body.clone(), end.clone()])),
            ("PNG", png(&[head.clone(), chunk(b"tEXt", b"a"), body.clone(), body.clone(), end])),
            ("jpg", jpeg(&[])),
            ("jpeg", jpeg(&[0xff, 0xe1, 0, 4, 9, 9, 0xff])),
            ("pdf", b"%PDF-1.7\n".to_vec()),
            ("pdf", b"\r\njunk before it %PDF-1.4".to_vec()),
            ("gif", Vec::new()),
        ] {
            assert_eq!(super::damaged(ext, &whole), None, "{ext} {whole:?}");
        }
        for (ext, bad, why) in [
            ("png", Vec::new(), "not a PNG file"),
            ("png", b"<html>".to_vec(), "not a PNG file"),
            ("png", png(&[]), "the PNG file is cut off"),
            ("png", png(&[head.clone(), body.clone()]), "the PNG file is cut off"),
            ("png", png(&[head, body[..10].to_vec()]), "the PNG file is cut off"),
            ("jpg", Vec::new(), "not a JPEG file"),
            ("jpg", jpeg(&[])[..3].to_vec(), "the JPEG file is cut off"),
            ("jpg", [0xff, 0xd8, 1, 2, 3, 4].to_vec(), "the JPEG file has no marker where one is due"),
            ("pdf", Vec::new(), "not a PDF file"),
            ("pdf", b"%PD".to_vec(), "not a PDF file"),
        ] {
            assert_eq!(super::damaged(ext, &bad), Some(why), "{ext} {bad:?}");
        }
    }

    #[test]
    fn stored_block_inflates() {
        let data = [0x78, 0x01, 0x01, 0x03, 0x00, 0xfc, 0xff, b'a', b'b', b'c'];
        assert_eq!(super::inflate_zlib(&data, &mut { 100 }).as_deref(), Some(&b"abc"[..]));
    }

    #[test]
    fn a_filter_array_and_a_png_predictor_are_undone() {
        fn packed(data: &[u8]) -> Vec<u8> {
            let n = data.len() as u16;
            [&[0x78, 0x01, 0x01][..], &n.to_le_bytes(), &(!n).to_le_bytes(), data].concat()
        }
        let objects = [
            "<< /Type /Pages /Count 2 /Kids [ 3 0 R 4 0 R ] >>",
            "<< /Type /Page /MediaBox [0 0 90 30] >>",
            "<< /Type /Page /MediaBox [0 0 60 20] >>",
        ];
        let mut head = String::new();
        let mut at = 0;
        for (n, body) in [1, 3, 4].into_iter().zip(objects) {
            head += &format!("{n} {at} ");
            at += body.len();
        }
        let plain = format!("{head}{}", objects.concat());
        let predicted: Vec<u8> = plain.bytes().flat_map(|b| [1, b]).collect();
        for (filter, data) in [
            ("/Filter [/FlateDecode]", packed(plain.as_bytes())),
            ("/Filter [/FlateDecode] /DecodeParms [<< /Predictor 12 >>]", packed(&predicted)),
        ] {
            let mut pdf = b"%PDF-1.5\n2 0 obj << /Type /Catalog /Pages 1 0 R >> endobj\n".to_vec();
            let dict = format!(
                "5 0 obj << /Type /ObjStm /N 3 /First {} /Length {} {filter} >> stream\n",
                head.len(),
                data.len()
            );
            pdf.extend(dict.bytes());
            pdf.extend(&data);
            pdf.extend(b"\nendstream endobj\ntrailer << /Root 2 0 R >>\n");
            let size = super::page_box(&pdf, "media", 2);
            assert_eq!(size, Some((super::bp_to_sp(60.0), super::bp_to_sp(20.0))), "{filter}");
        }
    }

    #[test]
    fn pages_of_one_box_give_it() {
        let page = "<< /Type /Page /Parent 1 0 R /MediaBox [0 0 486 720] >>";
        let pdf = format!("%PDF-1.5 << /Type /Pages /Count 2 >> {page} {page}");
        let (w, h) = super::page_box(pdf.as_bytes(), "crop", 1).unwrap();
        assert_eq!((w, h), ((486.0f64 * 65781.76).round() as i64, (720.0f64 * 65781.76).round() as i64));
        let cropped = format!("{pdf} << /Type /Page /CropBox [0 0 100 100] >>");
        assert_eq!(super::page_box(cropped.as_bytes(), "crop", 1), None);
    }

    /// A comment is white space (PDF 1.7 § 7.2.3), and cairo writes one into every page object.
    #[test]
    fn a_comment_in_a_page_object_is_white_space() {
        let pdf = "%PDF-1.5\n2 0 obj\n<< /Type /Page % 1\n   /Parent 1 0 R\n   /MediaBox [ 0 0 90 31.5 ]\n>>\nendobj\n\
                   1 0 obj\n<< /Type /Pages % the tree\n /Kids [ 2 0 R ]\n /Count 1\n>>\nendobj\n\
                   7 0 obj\n<< /Type /Catalog\n /Pages 1 0 R\n>>\nendobj\ntrailer\n<< /Size 8 % all\n /Root 7 0 R >>\n";
        let size = super::page_box(pdf.as_bytes(), "crop", 1);
        assert_eq!(size, Some((super::bp_to_sp(90.0), super::bp_to_sp(31.5))));
    }

    #[test]
    fn a_page_tree_in_an_object_stream_gives_each_page() {
        let objs = [
            "<</Type/Pages/Count 2/Kids[3 0 R 4 0 R]/MediaBox[0 0 100.3 50]>>",
            "<</Type/Page/Parent 2 0 R/Rotate 90>>",
            "<</Type/Page/Parent 2 0 R/CropBox[10 10 20 20]>>",
        ];
        let mut head = String::new();
        let mut data = String::new();
        for (i, o) in objs.iter().enumerate() {
            head.push_str(&format!("{} {} ", i + 2, data.len()));
            data.push_str(o);
            data.push(' ');
        }
        let stream = format!("{head}{data}");
        let pdf = format!(
            "%PDF-1.5\n1 0 obj\n<</Type/Catalog/Pages 2 0 R>>\nendobj\n5 0 obj\n<</Type/ObjStm/N 3/First {}/Length {}>>stream\n{stream}\nendstream\nendobj\ntrailer\n<</Root 1 0 R/Size 6>>\n%%EOF\n",
            head.len(),
            stream.len()
        );
        let sp = |bp: f64| super::bp_to_sp(bp);
        assert_eq!(super::page_box(pdf.as_bytes(), "crop", 1), Some((sp(50.0), sp(100.3))));
        assert_eq!(super::page_box(pdf.as_bytes(), "crop", 2), Some((sp(10.0), sp(10.0))));
        assert_eq!(super::page_box(pdf.as_bytes(), "media", 2), Some((sp(100.3), sp(50.0))));
        assert_eq!(super::page_box(pdf.as_bytes(), "crop", 3), None);
        assert_eq!(sp(100.3), 6597911);
    }

    #[test]
    fn an_eps_box_moves_to_the_origin() {
        let eps = |bb: &str| {
            format!(
                "%!PS-Adobe-3.0 EPSF-3.0\n{bb}\n%%HiResBoundingBox: 10.2 -19.5 294.9 60.8\n%%EndComments\nshowpage\n"
            )
        };
        let bp = |n: f64| (n * 65781.76).round() as i64;
        assert_eq!(super::eps_page_size(eps("%%BoundingBox: 10 -20 295 61").as_bytes()), Some((bp(285.0), bp(81.0))));
        let ps = eps("%%BoundingBox: 10 -20 295 61").into_bytes();
        let mut dos = b"\xC5\xD0\xD3\xC6".to_vec();
        for word in [32u32, ps.len() as u32, 0, 0, 0, 0] {
            dos.extend(word.to_le_bytes());
        }
        dos.extend([0xff, 0xff, 0, 0]);
        dos.extend(&ps);
        dos.extend(b"II*\0 preview");
        assert_eq!(super::eps_page_size(&dos), Some((bp(285.0), bp(81.0))));
        for bb in ["%%BoundingBox: (atend)", "%%BoundingBox: 0 0 1.5 2", "%%Title: x", "x %%BoundingBox: 0 0 9 9"] {
            assert_eq!(super::eps_page_size(eps(bb).as_bytes()), None, "{bb}");
        }
    }

    fn png(w: u32, h: u32, ppm: Option<u32>) -> Vec<u8> {
        let mut b = b"\x89PNG\r\n\x1a\n".to_vec();
        let chunk = |b: &mut Vec<u8>, t: &[u8], data: &[u8]| {
            b.extend((data.len() as u32).to_be_bytes());
            b.extend(t);
            b.extend(data);
            b.extend([0; 4]);
        };
        let mut ihdr = w.to_be_bytes().to_vec();
        ihdr.extend(h.to_be_bytes());
        ihdr.extend([8, 2, 0, 0, 0]);
        chunk(&mut b, b"IHDR", &ihdr);
        if let Some(ppm) = ppm {
            let mut phys = ppm.to_be_bytes().to_vec();
            phys.extend(ppm.to_be_bytes());
            phys.push(1);
            chunk(&mut b, b"pHYs", &phys);
        }
        chunk(&mut b, b"IDAT", &[]);
        b
    }

    #[test]
    fn png_sizes_are_pdftex_s() {
        let pt = |sp: i64| sp as f64 / 65536.0;
        let (w, h) = super::raster_size(&png(1000, 500, None), 72).unwrap();
        assert_eq!((w, h), (1000 * 7227 * 65536 / 7200, 500 * 7227 * 65536 / 7200));
        let (w, _) = super::raster_size(&png(2608, 221, Some(17500)), 72).unwrap();
        assert!((pt(w) - 423.55092).abs() < 1e-4, "{}", pt(w));
    }

    #[test]
    fn tiny_jpeg_resolutions_are_ignored() {
        let jpeg = |dpi: u16| {
            let mut b = vec![0xff, 0xd8, 0xff, 0xe0, 0, 16];
            b.extend(b"JFIF\0");
            b.extend([1, 1, 1]);
            b.extend(dpi.to_be_bytes());
            b.extend(dpi.to_be_bytes());
            b.extend([0, 0]);
            b.extend([0xff, 0xc0, 0, 11, 8]);
            b.extend(1000u16.to_be_bytes());
            b.extend(1000u16.to_be_bytes());
            b.extend([1, 1, 0x11, 0]);
            b
        };
        let pt = |dpi| super::raster_size(&jpeg(dpi), 72).map(|s| s.0 as f64 / 65536.0);
        assert_eq!(pt(4), Some(1003.75));
        assert_eq!(pt(5), Some(14454.0));
    }

    #[test]
    fn parts_without_an_end_are_read_once() {
        let page = "1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj 2 0 obj<</Type/Pages/Kids[3 0 R]/Count 1>>endobj \
                    3 0 obj<</Type/Page/MediaBox[0 0 72 36]>>endobj trailer<</Root 1 0 R>>";
        let size = |more: &str| super::page_box(format!("%PDF-1.5\n{page}\n{more}").as_bytes(), "media", 1);
        assert!(size("").is_some());
        assert!(size(&"9 0 obj<</Length 0>>stream\n".repeat(150_000)).is_some());
        for part in ["trailer<</A(", "/MediaBox [", "/Type%", "trailer%"] {
            size(&part.repeat(400_000));
        }
    }
}
