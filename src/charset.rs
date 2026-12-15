use std::sync::LazyLock;

use encoding_rs::{Encoding, UTF_8};
use regex::Regex;
use regex::bytes::Regex as BytesRegex;

// A charset declaration must appear early in the document to take effect in
// browsers, so scanning the head of the body is enough.
const META_SCAN_LIMIT: usize = 4096;

static HEADER_CHARSET: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?i)charset\s*=\s*["']?([\w\-:.]+)"#)
        .expect("the pattern is a valid constant regex")
});

static META_CHARSET: LazyLock<BytesRegex> = LazyLock::new(|| {
    BytesRegex::new(r#"(?i)<meta[^>]+charset\s*=\s*["']?([\w\-:.]+)"#)
        .expect("the pattern is a valid constant regex")
});

/// Decodes a response body to UTF-8.
///
/// The encoding is taken from the `Content-Type` charset, then from a `meta`
/// declaration in the body, and defaults to UTF-8. Bytes that are invalid in
/// the chosen encoding become U+FFFD instead of failing.
pub fn decode(content_type: Option<&str>, body: &[u8]) -> String {
    let encoding = content_type
        .and_then(charset_from_header)
        .or_else(|| charset_from_meta(body))
        .unwrap_or(UTF_8);
    encoding.decode(body).0.into_owned()
}

fn charset_from_header(content_type: &str) -> Option<&'static Encoding> {
    let label = HEADER_CHARSET.captures(content_type)?.get(1)?.as_str();
    Encoding::for_label(label.as_bytes())
}

fn charset_from_meta(body: &[u8]) -> Option<&'static Encoding> {
    let head = &body[..body.len().min(META_SCAN_LIMIT)];
    let label = META_CHARSET.captures(head)?.get(1)?.as_bytes();
    Encoding::for_label(label)
}

#[cfg(test)]
mod tests {
    use encoding_rs::{EUC_JP, ISO_2022_JP, SHIFT_JIS};

    use super::*;

    const TEXT: &str = "<title>日本語のタイトル</title>";

    #[test]
    fn uses_charset_from_content_type() {
        let (body, _, _) = SHIFT_JIS.encode(TEXT);
        assert_eq!(decode(Some("text/html; charset=Shift_JIS"), &body), TEXT);
    }

    #[test]
    fn uses_meta_charset_when_header_has_none() {
        let html = format!("<meta charset=\"euc-jp\">{TEXT}");
        let (body, _, _) = EUC_JP.encode(&html);
        assert_eq!(decode(Some("text/html"), &body), html);
    }

    #[test]
    fn uses_meta_http_equiv_declaration() {
        let html = format!(
            "<meta http-equiv=\"Content-Type\" content=\"text/html; charset=iso-2022-jp\">{TEXT}"
        );
        let (body, _, _) = ISO_2022_JP.encode(&html);
        assert_eq!(decode(None, &body), html);
    }

    #[test]
    fn header_wins_over_meta() {
        let html = format!("<meta charset=\"euc-jp\">{TEXT}");
        let (body, _, _) = SHIFT_JIS.encode(&html);
        assert_eq!(decode(Some("text/html; charset=shift_jis"), &body), html);
    }

    #[test]
    fn defaults_to_utf8_and_replaces_invalid_bytes() {
        assert_eq!(decode(None, TEXT.as_bytes()), TEXT);
        assert_eq!(decode(None, b"ok\xff"), "ok\u{fffd}");
    }

    #[test]
    fn falls_back_to_utf8_for_unknown_label() {
        assert_eq!(
            decode(Some("text/html; charset=bogus"), TEXT.as_bytes()),
            TEXT
        );
    }
}
