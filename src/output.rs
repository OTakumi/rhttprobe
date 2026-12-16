use serde::Serialize;

use crate::probe::{ProbeFailure, ProbeResult};

#[derive(Serialize)]
struct SuccessRecord<'a> {
    url: &'a str,
    final_url: &'a str,
    status_code: u16,
    #[serde(skip_serializing_if = "Option::is_none")]
    title: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    server: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    content_type: Option<&'a str>,
    content_length: u64,
    tech: &'a [String],
    response_time_ms: u64,
}

#[derive(Serialize)]
struct FailureRecord<'a> {
    url: &'a str,
    error: &'a str,
}

pub fn text_line(result: &ProbeResult) -> String {
    let mut line = format!("{} [{}]", result.final_url, result.status_code);
    let tech = (!result.tech.is_empty()).then(|| result.tech.join(","));
    let fields = [
        result.title.as_deref(),
        result.server.as_deref(),
        tech.as_deref(),
    ];
    for field in fields.into_iter().flatten() {
        line.push_str(&format!(" [{field}]"));
    }
    line
}

pub fn json_line(result: &ProbeResult) -> String {
    to_json(&SuccessRecord {
        url: &result.url,
        final_url: &result.final_url,
        status_code: result.status_code,
        title: result.title.as_deref(),
        server: result.server.as_deref(),
        content_type: result.content_type.as_deref(),
        content_length: result.content_length,
        tech: &result.tech,
        response_time_ms: result.response_time_ms,
    })
}

pub fn json_failure_line(failure: &ProbeFailure) -> String {
    to_json(&FailureRecord {
        url: &failure.url,
        error: &failure.error,
    })
}

fn to_json<T: Serialize>(record: &T) -> String {
    serde_json::to_string(record)
        .expect("records hold only strings and numbers, which always serialize")
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn full_result() -> ProbeResult {
        ProbeResult {
            url: "http://example.com/".into(),
            final_url: "https://example.com/".into(),
            status_code: 200,
            title: Some("Example Domain".into()),
            server: Some("nginx".into()),
            content_type: Some("text/html".into()),
            content_length: 1256,
            tech: vec!["WordPress".into(), "PHP".into()],
            response_time_ms: 42,
        }
    }

    fn bare_result() -> ProbeResult {
        ProbeResult {
            title: None,
            server: None,
            content_type: None,
            tech: Vec::new(),
            ..full_result()
        }
    }

    #[test]
    fn text_line_shows_all_fields() {
        assert_eq!(
            text_line(&full_result()),
            "https://example.com/ [200] [Example Domain] [nginx] [WordPress,PHP]"
        );
    }

    #[test]
    fn text_line_omits_missing_fields() {
        assert_eq!(text_line(&bare_result()), "https://example.com/ [200]");
    }

    #[test]
    fn json_line_contains_every_field() {
        let value: Value = serde_json::from_str(&json_line(&full_result())).unwrap();
        assert_eq!(
            value,
            json!({
                "url": "http://example.com/",
                "final_url": "https://example.com/",
                "status_code": 200,
                "title": "Example Domain",
                "server": "nginx",
                "content_type": "text/html",
                "content_length": 1256,
                "tech": ["WordPress", "PHP"],
                "response_time_ms": 42
            })
        );
    }

    #[test]
    fn json_line_omits_keys_without_value() {
        let value: Value = serde_json::from_str(&json_line(&bare_result())).unwrap();
        let object = value.as_object().unwrap();
        for key in ["title", "server", "content_type"] {
            assert!(!object.contains_key(key), "key '{key}' must be omitted");
        }
        assert_eq!(object["tech"], json!([]));
    }

    #[test]
    fn json_failure_line_has_only_url_and_error() {
        let failure = ProbeFailure {
            url: "http://example.com/".into(),
            error: "timeout".into(),
        };
        let value: Value = serde_json::from_str(&json_failure_line(&failure)).unwrap();
        assert_eq!(
            value,
            json!({"url": "http://example.com/", "error": "timeout"})
        );
    }
}
