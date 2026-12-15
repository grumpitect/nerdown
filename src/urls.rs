//! Clipboard and input URL parsing.

use percent_encoding::percent_decode_str;
use url::Url;

/// Parse `text` as one or more http(s) URLs separated by any amount of whitespace.
///
/// Returns `None` unless the whole text is made of valid URLs, so ordinary
/// clipboard text is never picked up by accident. Duplicates are dropped.
pub fn parse_urls(text: &str) -> Option<Vec<Url>> {
    let mut out: Vec<Url> = Vec::new();
    for tok in text.split_whitespace() {
        let u = Url::parse(tok).ok()?;
        if !matches!(u.scheme(), "http" | "https") || u.host_str().is_none_or(str::is_empty) {
            return None;
        }
        if !out.contains(&u) {
            out.push(u);
        }
    }
    if out.is_empty() { None } else { Some(out) }
}

/// Invisible characters that make a name lie about itself: the right to left override
/// (U+202E turns "cod.exe" into "exe.doc"), the other bidi controls, zero width space,
/// word joiner and the byte order mark. The zero width non-joiner and joiner stay: Persian
/// and Arabic words need them.
pub fn is_deceptive(c: char) -> bool {
    matches!(c, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{200B}' | '\u{2060}' | '\u{FEFF}')
}

/// Make a string safe to use as a single file name.
pub fn sanitize_filename(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .filter(|c| !is_deceptive(*c))
        .map(|c| if c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') { '_' } else { c })
        .collect();
    let cleaned = cleaned.trim().trim_start_matches('.').trim().to_string();
    if cleaned.is_empty() { "download".to_string() } else { limit_length(&cleaned) }
}

/// macOS refuses names over 255 UTF-16 units. Stay well under that (the app adds
/// ".ID.part" or " (n)"), and keep the extension when cutting.
fn limit_length(name: &str) -> String {
    const MAX: usize = 180;
    let units = |s: &str| s.encode_utf16().count();
    if units(name) <= MAX {
        return name.to_string();
    }
    let (stem, ext) = match name.rfind('.') {
        Some(i) if i > 0 && units(&name[i..]) <= 17 => name.split_at(i),
        _ => (name, ""),
    };
    let mut out = String::new();
    for c in stem.chars() {
        if units(&out) + c.len_utf16() + units(ext) > MAX {
            break;
        }
        out.push(c);
    }
    out + ext
}

/// File name guess from the last non-empty path segment of the URL.
pub fn filename_from_url(url: &Url) -> String {
    let seg = url
        .path_segments()
        .and_then(|s| s.filter(|p| !p.is_empty()).next_back())
        .unwrap_or("");
    let decoded = percent_decode_str(seg).decode_utf8_lossy();
    sanitize_filename(&decoded)
}

/// File name from a `Content-Disposition` header value, if it has one.
pub fn filename_from_disposition(value: &str) -> Option<String> {
    let mut plain = None;
    for part in value.split(';').skip(1) {
        let part = part.trim();
        let lower = part.to_ascii_lowercase();
        if lower.starts_with("filename*=") {
            let v = part[10..].trim().trim_matches('"');
            let enc = v.splitn(3, '\'').nth(2).unwrap_or(v);
            let name = percent_decode_str(enc).decode_utf8_lossy().to_string();
            return Some(sanitize_filename(&name));
        } else if lower.starts_with("filename=") {
            plain = Some(sanitize_filename(part[9..].trim().trim_matches('"')));
        }
    }
    plain
}

#[cfg(test)]
mod tests {
    #[test]
    fn deceptive_characters_are_removed_but_persian_joiners_stay() {
        assert_eq!(super::sanitize_filename("report\u{202E}fdp.exe"), "reportfdp.exe");
        assert_eq!(super::sanitize_filename("a\u{200B}b\u{FEFF}.zip"), "ab.zip");
        assert_eq!(super::sanitize_filename("می\u{200C}خواهم.pdf"), "می\u{200C}خواهم.pdf");
    }

    use super::*;

    #[test]
    fn single_and_multiple() {
        assert_eq!(parse_urls("https://a.com/x.zip").unwrap().len(), 1);
        let many = parse_urls("  https://a.com/1 \n\t http://b.org/2   https://c.net/3\r\n").unwrap();
        assert_eq!(many.len(), 3);
    }

    #[test]
    fn rejects_non_urls() {
        assert!(parse_urls("").is_none());
        assert!(parse_urls("   \n ").is_none());
        assert!(parse_urls("hello world").is_none());
        assert!(parse_urls("https://a.com/x see this").is_none());
        assert!(parse_urls("https://a.com/x not-a-url").is_none());
        assert!(parse_urls("ftp://a.com/x").is_none());
        assert!(parse_urls("mailto:a@b.com").is_none());
        assert!(parse_urls("javascript:alert(1)").is_none());
        assert!(parse_urls("example.com/file").is_none());
        assert!(parse_urls("https://").is_none());
    }

    #[test]
    fn dedupes() {
        assert_eq!(parse_urls("https://a.com/x https://a.com/x").unwrap().len(), 1);
    }

    #[test]
    fn long_names_are_cut_by_what_macos_counts_and_keep_their_extension() {
        let long = format!("{}.txt", "a".repeat(300));
        let n = sanitize_filename(&long);
        assert!(n.ends_with(".txt") && n.len() <= 180, "{n}");
        let emoji = format!("{}.txt", "\u{1F600}".repeat(150));
        let n = sanitize_filename(&emoji);
        assert!(n.ends_with(".txt") && n.encode_utf16().count() <= 180, "{}", n.encode_utf16().count());
        assert_eq!(sanitize_filename("short.zip"), "short.zip");
    }

    #[test]
    fn names() {
        let u = Url::parse("https://a.com/dir/My%20File.tar.gz?x=1").unwrap();
        assert_eq!(filename_from_url(&u), "My File.tar.gz");
        assert_eq!(filename_from_url(&Url::parse("https://a.com/").unwrap()), "download");
        assert_eq!(filename_from_url(&Url::parse("https://a.com/..%2Fevil").unwrap()), "_evil");
        assert_eq!(
            filename_from_disposition("attachment; filename=\"a b.zip\"").as_deref(),
            Some("a b.zip")
        );
        assert_eq!(
            filename_from_disposition("attachment; filename=x.zip; filename*=UTF-8''%C3%A9.zip").as_deref(),
            Some("é.zip")
        );
        assert_eq!(filename_from_disposition("inline"), None);
    }
}
