use std::sync::LazyLock;

use regex::{Captures, Regex};

static TITLE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?is)<title(?:\s[^>]*)?>(.*?)</title\s*>")
        .expect("the pattern is a valid constant regex")
});

static ENTITY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"&(#[xX][0-9a-fA-F]+|#[0-9]+|[a-zA-Z]+);")
        .expect("the pattern is a valid constant regex")
});

/// Extracts the page title, with whitespace runs collapsed to one space.
///
/// Returns `None` when the document has no `title` element or it is blank.
pub fn extract(html: &str) -> Option<String> {
    let raw = TITLE.captures(html)?.get(1)?.as_str();
    let decoded = decode_entities(raw);
    let title = decoded.split_whitespace().collect::<Vec<_>>().join(" ");
    (!title.is_empty()).then_some(title)
}

fn decode_entities(text: &str) -> String {
    ENTITY
        .replace_all(text, |caps: &Captures| {
            decode_entity(&caps[1]).unwrap_or_else(|| caps[0].to_string())
        })
        .into_owned()
}

fn decode_entity(name: &str) -> Option<String> {
    let code = if let Some(hex) = name.strip_prefix("#x").or_else(|| name.strip_prefix("#X")) {
        u32::from_str_radix(hex, 16).ok()?
    } else if let Some(decimal) = name.strip_prefix('#') {
        decimal.parse().ok()?
    } else {
        return named_entity(name).map(str::to_string);
    };
    char::from_u32(code).map(String::from)
}

fn named_entity(name: &str) -> Option<&'static str> {
    Some(match name {
        "amp" => "&",
        "lt" => "<",
        "gt" => ">",
        "quot" => "\"",
        "apos" => "'",
        "nbsp" => " ",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_title() {
        let html = "<html><head><title>Example Domain</title></head></html>";
        assert_eq!(extract(html).as_deref(), Some("Example Domain"));
    }

    #[test]
    fn collapses_whitespace_and_newlines() {
        let html = "<TITLE id=\"t\">\n  管理画面 \n\t ログイン  </TITLE>";
        assert_eq!(extract(html).as_deref(), Some("管理画面 ログイン"));
    }

    #[test]
    fn decodes_entities() {
        let html = "<title>A &amp; B &lt;C&gt; &#12354;&#x3044; &unknown;</title>";
        assert_eq!(extract(html).as_deref(), Some("A & B <C> あい &unknown;"));
    }

    #[test]
    fn returns_none_without_usable_title() {
        assert_eq!(extract("<html><body>no title</body></html>"), None);
        assert_eq!(extract("<title>   </title>"), None);
    }

    #[test]
    fn ignores_elements_whose_name_only_starts_with_title() {
        assert_eq!(extract("<titlebar>x</titlebar>"), None);
    }
}
