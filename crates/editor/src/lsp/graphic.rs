//! graphicx applies keys in order: `angle` before `width` sizes the rotated figure.

use serde::{Deserialize, Serialize};

use super::tabular::group_end;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct Image {
    pub file: String,
    #[serde(default)]
    pub star: bool,
    /// `[l, b, r, t]` in bp, cut from the figure.
    #[serde(default)]
    pub trim: Option<[f64; 4]>,
    /// The crop as written as a `viewport` (`llx lly urx ury`) rather than a `trim`.
    #[serde(default)]
    pub viewport: bool,
    #[serde(default)]
    pub clip: bool,
    #[serde(default)]
    pub angle: Option<f64>,
    #[serde(default)]
    pub width: Option<String>,
    #[serde(default)]
    pub height: Option<String>,
    #[serde(default)]
    pub scale: Option<f64>,
    #[serde(default)]
    pub keepaspectratio: bool,
    /// `decodearray`: `[Dmin Dmax]` per colour channel of a raster (PDF reference § 8.9.5.2).
    #[serde(default)]
    pub decode: Option<Vec<f64>>,
    #[serde(default)]
    pub size_first: bool,
    #[serde(default)]
    pub keys: Vec<(String, String)>,
    #[serde(default)]
    pub natural: Option<[f64; 2]>,
    #[serde(default)]
    pub unread: Vec<String>,
    #[serde(default)]
    pub alt: Option<String>,
}

const SIZE: [&str; 4] = ["width", "height", "totalheight", "scale"];

pub fn bp(text: &str) -> Option<f64> {
    let t = text.trim();
    let at = t.find(|c: char| c.is_ascii_alphabetic()).unwrap_or(t.len());
    let n: f64 = t[..at].trim().parse().ok()?;
    let per = match t[at..].trim() {
        "" | "bp" => 1.0,
        "pt" => 72.0 / 72.27,
        "mm" => 72.0 / 25.4,
        "cm" => 72.0 / 2.54,
        "in" => 72.0,
        "pc" => 12.0 * 72.0 / 72.27,
        "dd" => 1238.0 / 1157.0 * 72.0 / 72.27,
        "cc" => 12.0 * 1238.0 / 1157.0 * 72.0 / 72.27,
        "sp" => 72.0 / 72.27 / 65536.0,
        _ => return None,
    };
    Some(n * per)
}

pub fn num(x: f64) -> String {
    decimals(x, 2)
}

/// A factor or angle as written, with the five decimals a TeX length keeps (tex.web § 103).
fn real(x: f64) -> String {
    decimals(x, 5)
}

fn decimals(x: f64, n: usize) -> String {
    let s = format!("{x:.n$}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.into() }
}

fn finite(v: &str) -> Option<f64> {
    v.trim().parse().ok().filter(|x: &f64| x.is_finite())
}

pub fn parse(s: &str, natural: Option<[f64; 2]>) -> Option<(Image, usize)> {
    let name = s.strip_prefix('\\')?;
    let len = name.find(|c: char| !(c.is_ascii_alphabetic() || c == '@')).unwrap_or(name.len());
    let rest = name.get(len..).filter(|_| len > 0)?;
    let mut i = s.len() - rest.len();
    let star = rest.starts_with('*');
    i += usize::from(star);
    let mut opts = None;
    let skip = |i: usize| i + s[i..].len() - s[i..].trim_start().len();
    if s[skip(i)..].starts_with('[') {
        let j = skip(i);
        let e = group_end(s, j)?;
        opts = Some(&s[j + 1..e - 1]);
        i = e;
        if s[skip(i)..].starts_with('[') {
            return None;
        }
    }
    let j = skip(i);
    let e = group_end(s, j).filter(|_| s[j..].starts_with('{'))?;
    let mut img = Image { file: s[j + 1..e - 1].to_string(), star, natural, ..Default::default() };
    let keys = opts.map(|o| super::snapshot::read_keys(o, 0, o.len())).unwrap_or_default();
    img.keys = keys.into_iter().filter(|k| !k.key.is_empty()).map(|k| (k.key, k.value.unwrap_or_default())).collect();
    read(&mut img);
    Some((img, e))
}

fn read(img: &mut Image) {
    let mut angle_at = None;
    let mut size_at = Vec::new();
    for (k, (key, v)) in img.keys.clone().iter().enumerate() {
        let lens = || v.split_whitespace().map(bp).collect::<Option<Vec<f64>>>().filter(|l| l.len() == 4);
        match key.as_str() {
            "trim" | "viewport" => match (lens(), key == "viewport", img.natural) {
                (Some(l), false, _) => img.trim = Some([l[0], l[1], l[2], l[3]]),
                (Some(l), true, Some([w, h])) => {
                    img.trim = Some([l[0], l[1], w - l[2], h - l[3]]);
                    img.viewport = true;
                }
                _ => img.unread.push(key.clone()),
            },
            "clip" => img.clip = v.is_empty() || v == "true",
            "angle" => match finite(v) {
                Some(a) => {
                    img.angle = Some(a);
                    angle_at = Some(k);
                }
                None => img.unread.push(key.clone()),
            },
            "width" => img.width = Some(v.clone()),
            "height" => img.height = Some(v.clone()),
            "scale" => match finite(v) {
                Some(x) => img.scale = Some(x),
                None => img.unread.push(key.clone()),
            },
            "keepaspectratio" => img.keepaspectratio = v.is_empty() || v == "true",
            "alt" => img.alt = Some(v.clone()),
            "decodearray" => match v.split_whitespace().map(finite).collect::<Option<Vec<f64>>>() {
                Some(d) if !d.is_empty() && d.len() % 2 == 0 => img.decode = Some(d),
                _ => img.unread.push(key.clone()),
            },
            _ => {}
        }
        if SIZE.contains(&key.as_str()) {
            size_at.push(k);
        }
    }
    img.size_first = match (angle_at, size_at.first()) {
        (Some(a), Some(&s)) => s < a,
        _ => false,
    };
}

fn wanted(img: &Image, key: &str) -> Option<Option<String>> {
    if img.unread.iter().any(|u| u == key) {
        return None;
    }
    let written = img.keys.iter().any(|(k, _)| k == key);
    let flag = |b: bool| b.then(String::new);
    let filled = |v: &Option<String>| v.clone().filter(|v| !v.trim().is_empty());
    let crop = img.trim.filter(|t| written || t.iter().any(|x| *x != 0.0));
    let unread_crop = img.unread.iter().any(|u| u == "trim" || u == "viewport");
    Some(match key {
        "trim" | "viewport" => match (key, img.viewport, img.natural) {
            ("viewport", true, Some([w, h])) => crop.map(|t| [t[0], t[1], w - t[2], h - t[3]]),
            ("trim", true, Some(_)) | ("viewport", ..) => None,
            _ => crop,
        }
        .map(|v| v.map(num).join(" ")),
        "clip" => flag(img.clip && (written || crop.is_some() || unread_crop)),
        "angle" => img.angle.filter(|a| written || *a != 0.0).map(real),
        "width" => filled(&img.width),
        "height" => filled(&img.height),
        "scale" => img.scale.filter(|s| written || *s != 1.0).map(real),
        "keepaspectratio" => flag(img.keepaspectratio && (written || img.width.is_some() && img.height.is_some())),
        "alt" => filled(&img.alt),
        "decodearray" => (img.decode.as_ref().filter(|d| !d.is_empty()))
            .map(|d| d.iter().map(|x| real(*x)).collect::<Vec<_>>().join(" ")),
        _ => return None,
    })
}

pub fn options(img: &Image) -> Vec<(String, String)> {
    let mut was = Image { keys: img.keys.clone(), natural: img.natural, ..Image::default() };
    read(&mut was);
    let mut out: Vec<(String, String)> = Vec::new();
    for (i, (k, v)) in img.keys.iter().enumerate() {
        let new = wanted(img, k);
        if new.is_none() || new == wanted(&was, k) || img.keys[i + 1..].iter().any(|(l, _)| l == k) && new != Some(None)
        {
            out.push((k.clone(), v.clone()));
        } else if let Some(Some(nv)) = new {
            out.push((k.clone(), if nv.is_empty() && !v.is_empty() { "true".into() } else { nv }));
        }
    }
    let at = |out: &[(String, String)], keys: &[&str]| -> Vec<usize> {
        (0..out.len()).filter(|&i| keys.contains(&out[i].0.as_str())).collect()
    };
    let sizes = |out: &[(String, String)]| at(out, &[&SIZE[..], &["keepaspectratio"]].concat());
    for key in
        ["trim", "viewport", "clip", "angle", "width", "height", "scale", "keepaspectratio", "decodearray", "alt"]
    {
        let Some(Some(v)) = wanted(img, key).filter(|_| img.keys.iter().all(|(k, _)| k != key)) else { continue };
        let to = match key {
            "trim" | "viewport" | "clip" => {
                out.iter().position(|(k, _)| !["trim", "viewport", "clip", "page"].contains(&k.as_str()))
            }
            "angle" if img.size_first => sizes(&out).last().map(|i| i + 1),
            "angle" => sizes(&out).first().copied(),
            "decodearray" | "alt" => None,
            _ if img.size_first => at(&out, &["angle"]).first().copied(),
            _ => None,
        };
        out.insert(to.unwrap_or(out.len()), (key.to_string(), v));
    }
    if was.angle.is_some()
        && img.size_first != was.size_first
        && let (Some(&a), Some((&first, &last))) =
            (at(&out, &["angle"]).first(), sizes(&out).first().zip(sizes(&out).last()))
    {
        let item = out.remove(a);
        out.insert(if img.size_first { last.max(a) } else { first.min(a) }, item);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lsp::snapshot::{Arg, Key, Node, canonical};

    fn emit(img: &Image) -> String {
        let keys = options(img).into_iter().map(|(key, v)| Key { key, value: (!v.is_empty()).then_some(v) }).collect();
        let args = vec![Arg::keys('[', keys), Arg::text('{', &img.file)];
        canonical(&Node { name: "includegraphics".into(), star: img.star, args, ..Node::default() })
    }

    fn round(s: &str, natural: Option<[f64; 2]>) -> Image {
        let (img, end) = parse(s, natural).unwrap();
        assert_eq!(end, s.len());
        let again = parse(&emit(&img), natural).unwrap().0;
        assert_eq!(options(&again), options(&img), "{s}");
        img
    }

    #[test]
    fn options_round_trip_through_the_dialog() {
        let img = round("\\includegraphics[trim=1cm 0 0 2bp, clip, angle=90, width=0.5\\linewidth]{fig.pdf}", None);
        assert_eq!(img.trim.map(|t| t.map(num)), Some(["28.35", "0", "0", "2"].map(String::from)));
        assert!(img.clip && !img.size_first);
        let img = round("\\includegraphics*[width=3cm,angle=45,page=2,draft]{a}", None);
        assert!(img.star && img.size_first);
    }

    #[test]
    fn a_viewport_reads_and_writes_as_a_viewport() {
        let img = round("\\includegraphics[viewport=10 20 300 200,clip]{x.png}", Some([320.0, 240.0]));
        assert_eq!(img.trim, Some([10.0, 20.0, 20.0, 40.0]));
        let mut img = img;
        img.trim = Some([0.0, 0.0, 20.0, 40.0]);
        assert_eq!(emit(&img), "\\includegraphics[viewport=0 0 300 200, clip]{x.png}");
    }

    #[test]
    fn the_angle_moves_to_the_side_the_size_applies_to() {
        let (mut img, _) = parse("\\includegraphics[angle=90,width=3cm]{a}", None).unwrap();
        img.size_first = true;
        assert_eq!(emit(&img), "\\includegraphics[width=3cm, angle=90]{a}");
        img.angle = None;
        img.trim = Some([1.0, 2.0, 3.0, 4.0]);
        img.clip = true;
        assert_eq!(emit(&img), "\\includegraphics[trim=1 2 3 4, clip, width=3cm]{a}");
    }

    #[test]
    fn a_decode_array_reads_writes_and_drops() {
        let mut img = round("\\includegraphics[width=3cm, decodearray={1 0 1 0 1 0}]{a.png}", None);
        assert_eq!(img.decode, Some(vec![1.0, 0.0, 1.0, 0.0, 1.0, 0.0]));
        img.decode = Some(vec![0.0, 0.5]);
        assert_eq!(emit(&img), "\\includegraphics[width=3cm, decodearray=0 0.5]{a.png}");
        img.decode = None;
        assert_eq!(emit(&img), "\\includegraphics[width=3cm]{a.png}");
        let (img, _) = parse("\\includegraphics[decodearray=\\mine]{a.png}", None).unwrap();
        assert_eq!(
            (img.unread.as_slice(), emit(&img).as_str()),
            (["decodearray".to_string()].as_slice(), "\\includegraphics[decodearray=\\mine]{a.png}")
        );
        assert!(img.decode.is_none());
        let mut fresh = parse("\\includegraphics{a.png}", None).unwrap().0;
        fresh.decode = Some(vec![0.2, 1.0, 0.0, 0.8, 0.0, 1.0]);
        assert_eq!(emit(&fresh), "\\includegraphics[decodearray=0.2 1 0 0.8 0 1]{a.png}");
    }

    #[test]
    fn a_small_scale_and_angle_keep_their_decimals() {
        let mut img = round("\\includegraphics[angle=0.004, scale=0.333]{a}", None);
        assert_eq!(emit(&img), "\\includegraphics[angle=0.004, scale=0.333]{a}");
        (img.angle, img.scale) = (Some(-0.0375), Some(0.334));
        assert_eq!(emit(&img), "\\includegraphics[angle=-0.0375, scale=0.334]{a}");
        img.scale = Some(0.1 + 0.2);
        assert_eq!(emit(&img), "\\includegraphics[angle=-0.0375, scale=0.3]{a}");
    }

    #[test]
    fn a_value_that_is_no_number_is_kept() {
        let text = "\\includegraphics[angle=nan, scale=inf, decodearray=0 NaN]{a}";
        let (img, _) = parse(text, None).unwrap();
        assert_eq!((img.angle, img.scale, &img.decode), (None, None, &None));
        assert_eq!(emit(&img), text);
    }

    #[test]
    fn an_unread_crop_is_kept() {
        let (img, _) = parse("\\includegraphics[trim=\\fboxsep{} 0 0 0,clip]{a}", None).unwrap();
        assert_eq!(img.unread, ["trim"]);
        assert_eq!(emit(&img), "\\includegraphics[trim=\\fboxsep{} 0 0 0, clip]{a}");
    }

    #[test]
    fn a_state_as_read_changes_nothing() {
        for keys in [
            "width=5cm, clip, angle=90, height=4cm",
            "angle=0, scale=1, trim=0 0 0 0",
            "clip, keepaspectratio=false, width=",
            "clip=false, keepaspectratio, width=1cm, width=2cm",
            "angle=90.000001, scale=0.50, decodearray=0.0 1",
        ] {
            let s = format!("\\includegraphics[{keys}]{{a}}");
            let (img, _) = parse(&s, Some([320.0, 240.0])).unwrap();
            assert_eq!(options(&img), img.keys, "{keys}");
        }
    }

    #[test]
    fn new_keys_stand_on_the_chosen_side_of_the_angle() {
        let edit = |s: &str, f: &dyn Fn(&mut Image)| {
            let mut img = parse(s, None).unwrap().0;
            f(&mut img);
            emit(&img)
        };
        let turn = |size_first| move |i: &mut Image| (i.angle, i.size_first) = (Some(90.0), size_first);
        assert_eq!(edit("\\includegraphics[width=6cm]{a}", &turn(false)), "\\includegraphics[angle=90, width=6cm]{a}");
        assert_eq!(edit("\\includegraphics[width=6cm]{a}", &turn(true)), "\\includegraphics[width=6cm, angle=90]{a}");
        let fit = |i: &mut Image| (i.height, i.keepaspectratio) = (Some("4cm".into()), true);
        assert_eq!(
            edit("\\includegraphics[width=6cm, angle=90]{a}", &fit),
            "\\includegraphics[width=6cm, height=4cm, keepaspectratio, angle=90]{a}"
        );
        assert_eq!(
            edit("\\includegraphics[angle=90, width=6cm]{a}", &fit),
            "\\includegraphics[angle=90, width=6cm, height=4cm, keepaspectratio]{a}"
        );
        let crop = |i: &mut Image| (i.trim, i.clip) = (Some([1.0, 0.0, 0.0, 0.0]), true);
        assert_eq!(edit("\\includegraphics[clip=false]{a}", &crop), "\\includegraphics[clip=true, trim=1 0 0 0]{a}");
    }

    #[test]
    fn alternative_text_reads_writes_and_drops() {
        let mut img = round("\\includegraphics[alt={A duck, swimming}, width=3cm]{a}", None);
        assert_eq!(img.alt.as_deref(), Some("A duck, swimming"));
        img.alt = Some("Two ducks".into());
        assert_eq!(emit(&img), "\\includegraphics[alt=Two ducks, width=3cm]{a}");
        img.alt = Some(String::new());
        assert_eq!(emit(&img), "\\includegraphics[width=3cm]{a}");
        let mut fresh = parse("\\includegraphics[width=1cm]{a}", None).unwrap().0;
        fresh.alt = Some("A plot".into());
        assert_eq!(emit(&fresh), "\\includegraphics[width=1cm, alt=A plot]{a}");
    }
}
