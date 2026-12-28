//! How a host writes paths, and a path as a `file://` URL and back.

use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Syntax {
    pub list: char,
    pub backslash: bool,
    pub drives: bool,
}

pub const UNIX: Syntax = Syntax { list: ':', backslash: false, drives: false };
pub const WINDOWS: Syntax = Syntax { list: ';', backslash: true, drives: true };
pub const NATIVE: Syntax = if cfg!(windows) { WINDOWS } else { UNIX };

impl Syntax {
    pub fn is_separator(self, c: char) -> bool {
        c == '/' || (self.backslash && c == '\\')
    }

    pub fn has_drive(self, text: &str) -> bool {
        let bytes = text.as_bytes();
        self.drives && bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
    }
}

/// What a `file://` path escapes: everything but the unreserved set (RFC 3986
/// § 2.3), `/`, and `:`. Escaping `:` would break the round trip of a drive letter.
pub const URL_PATH: &percent_encoding::AsciiSet =
    &percent_encoding::NON_ALPHANUMERIC.remove(b'-').remove(b'_').remove(b'.').remove(b'~').remove(b'/').remove(b':');

pub fn encode(text: &str) -> String {
    percent_encoding::utf8_percent_encode(text, COMPONENT).to_string()
}

const COMPONENT: &percent_encoding::AsciiSet =
    &percent_encoding::NON_ALPHANUMERIC.remove(b'-').remove(b'_').remove(b'.').remove(b'~');

pub fn file_url(path: &Path) -> String {
    url_in(&path.to_string_lossy(), NATIVE)
}

pub fn from_file_url(url: &str) -> Option<PathBuf> {
    path_in(url, NATIVE).map(PathBuf::from)
}

pub fn path_of(text: &str) -> PathBuf {
    from_file_url(text).unwrap_or_else(|| text.into())
}

fn upper_drive(rooted: &str, syntax: Syntax) -> String {
    let body = rooted.strip_prefix('/').unwrap_or(rooted);
    if !syntax.has_drive(body) || !matches!(body.as_bytes().get(2), None | Some(b'/')) {
        return rooted.to_string();
    }
    format!("/{}{}", body[..1].to_ascii_uppercase(), &body[1..])
}

fn url_in(text: &str, syntax: Syntax) -> String {
    let mut path: String = text.chars().map(|c| if syntax.is_separator(c) { '/' } else { c }).collect();
    let mut authority = String::new();
    if syntax.drives {
        if let Some(rest) = path.strip_prefix("//?/UNC/") {
            path = format!("//{rest}");
        } else if let Some(rest) = path.strip_prefix("//?/") {
            path = rest.to_string();
        }
        if let Some(rest) = path.strip_prefix("//") {
            // A UNC share's host is the URL's authority, not part of its path (RFC 8089 § 3).
            let (host, tail) = rest.split_once('/').unwrap_or((rest, ""));
            authority = host.to_string();
            path = format!("/{tail}");
        }
    }
    if !path.starts_with('/') {
        path.insert(0, '/');
    }
    let path = upper_drive(&path, syntax);
    format!("file://{authority}{}", percent_encoding::utf8_percent_encode(&path, URL_PATH))
}

fn path_in(url: &str, syntax: Syntax) -> Option<String> {
    let rest = url.strip_prefix("file://")?;
    let rooted;
    let rest = if syntax.has_drive(rest) {
        rooted = format!("/{rest}");
        &rooted
    } else {
        rest
    };
    let (authority, path) = match rest.find('/') {
        Some(cut) => (&rest[..cut], &rest[cut..]),
        None => (rest, "/"),
    };
    let decoded = percent_encoding::percent_decode_str(path).decode_utf8_lossy().into_owned();
    if !syntax.drives {
        return Some(decoded);
    }
    let decoded = upper_drive(&decoded, syntax);
    if !authority.is_empty() && authority != "localhost" {
        return Some(format!(r"\\{authority}{}", decoded.replace('/', "\\")));
    }
    // `file:///C:/x` names a drive, so the URL's leading `/` is not part of the path (RFC 8089 § 2).
    let body = if syntax.has_drive(decoded.strip_prefix('/').unwrap_or(&decoded)) && decoded.starts_with('/') {
        &decoded[1..]
    } else {
        &decoded[..]
    };
    Some(body.replace('/', "\\"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_windows_url_keeps_its_drive_letter_and_round_trips() {
        assert_eq!(url_in(r"C:\foo bar.tex", WINDOWS), "file:///C:/foo%20bar.tex");
        assert_eq!(url_in("c:/foo.tex", WINDOWS), "file:///C:/foo.tex");
        assert_eq!(path_in("file:///C:/foo.tex", WINDOWS).unwrap(), r"C:\foo.tex");
        assert_eq!(path_in("file:///c%3A/foo.tex", WINDOWS).unwrap(), r"C:\foo.tex");
        assert_eq!(path_in("file://C:/a b/foo.tex", WINDOWS).unwrap(), r"C:\a b\foo.tex");
        for path in [r"C:\foo.tex", r"C:\Program Files\tex\a.sty", r"\\host\share\a.tex"] {
            assert_eq!(path_in(&url_in(path, WINDOWS), WINDOWS).unwrap(), path, "{path}");
        }
    }

    #[test]
    fn the_extended_length_prefix_is_not_part_of_the_url() {
        assert_eq!(url_in(r"\\?\C:\foo.tex", WINDOWS), "file:///C:/foo.tex");
        assert_eq!(url_in(r"\\?\UNC\host\share\a.tex", WINDOWS), "file://host/share/a.tex");
    }

    #[test]
    fn a_unix_url_round_trips_and_leaves_backslashes_alone() {
        assert_eq!(url_in("/home/a b.tex", UNIX), "file:///home/a%20b.tex");
        assert_eq!(url_in(r"/home/a\b.tex", UNIX), "file:///home/a%5Cb.tex");
        for path in ["/home/a.tex", "/home/a b.tex", r"/home/a\b.tex", "/home/ü.tex"] {
            assert_eq!(path_in(&url_in(path, UNIX), UNIX).unwrap(), path, "{path}");
        }
    }

    #[test]
    fn a_url_of_another_scheme_is_not_a_path() {
        assert_eq!(path_in("https://example.com/a.tex", NATIVE), None);
    }
}

#[cfg(test)]
mod broken_input {
    use super::*;

    #[test]
    fn no_url_is_too_broken() {
        const OWN: [&str; 12] = ["file://", "/", ":", "c:", "C%3A", "%2", "%FF", "//?/", "UNC/", "localhost", "?", "#"];
        for text in crate::util::broken(&OWN, 8, 10_000) {
            for syntax in [UNIX, WINDOWS] {
                path_in(&text, syntax);
                path_in(&format!("file://{text}"), syntax);
                url_in(&text, syntax);
            }
            path_of(&text);
            encode(&text);
        }
    }
}
