use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use reqwest::header::{
    CONTENT_LENGTH, CONTENT_TYPE, HeaderMap, HeaderName, HeaderValue, SERVER, USER_AGENT,
};
use reqwest::{Client, Proxy, Response, redirect};
use url::Url;

use crate::tech::RuleSet;
use crate::{charset, title};

const MAX_REDIRECTS: usize = 10;
const BODY_LIMIT: usize = 1024 * 1024;
const DEFAULT_USER_AGENT: &str = concat!("rhttprobe/", env!("CARGO_PKG_VERSION"));

pub struct ClientConfig {
    pub timeout: Duration,
    pub follow_redirects: bool,
    pub headers: Vec<String>,
    pub proxy: Option<String>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct ProbeResult {
    pub url: String,
    pub final_url: String,
    pub status_code: u16,
    pub title: Option<String>,
    pub server: Option<String>,
    pub content_type: Option<String>,
    pub content_length: u64,
    pub tech: Vec<String>,
    pub response_time_ms: u64,
}

#[derive(Debug, PartialEq, Eq)]
pub struct ProbeFailure {
    pub url: String,
    pub error: String,
}

/// Builds the HTTP client shared by all probes.
///
/// Certificate verification is disabled so that hosts with self-signed or
/// expired certificates are still reported.
///
/// # Errors
///
/// - A header is not in `Name: value` form or contains invalid characters.
/// - The proxy URL is invalid.
pub fn build_client(config: &ClientConfig) -> Result<Client> {
    let mut headers = parse_headers(&config.headers)?;
    if !headers.contains_key(USER_AGENT) {
        headers.insert(USER_AGENT, HeaderValue::from_static(DEFAULT_USER_AGENT));
    }
    let policy = if config.follow_redirects {
        redirect::Policy::limited(MAX_REDIRECTS)
    } else {
        redirect::Policy::none()
    };
    let mut builder = Client::builder()
        .timeout(config.timeout)
        .redirect(policy)
        .default_headers(headers)
        .danger_accept_invalid_certs(true);
    if let Some(proxy) = &config.proxy {
        let proxy = Proxy::all(proxy).with_context(|| format!("invalid proxy URL '{proxy}'"))?;
        builder = builder.proxy(proxy);
    }
    builder.build().context("failed to build the HTTP client")
}

fn parse_headers(raw: &[String]) -> Result<HeaderMap> {
    let mut headers = HeaderMap::new();
    for entry in raw {
        let Some((name, value)) = entry.split_once(':') else {
            bail!("invalid header '{entry}': expected 'Name: value'");
        };
        let name = HeaderName::from_bytes(name.trim().as_bytes())
            .with_context(|| format!("invalid header name in '{entry}'"))?;
        let value = HeaderValue::from_str(value.trim())
            .with_context(|| format!("invalid header value in '{entry}'"))?;
        headers.append(name, value);
    }
    Ok(headers)
}

/// Sends one GET request and summarizes the response.
///
/// # Errors
///
/// Returns a [`ProbeFailure`] when no response is received: connection or TLS
/// failure, timeout, or more than ten redirects.
pub async fn probe(
    client: &Client,
    rules: &RuleSet,
    url: &Url,
) -> Result<ProbeResult, ProbeFailure> {
    let started = Instant::now();
    let response = client
        .get(url.clone())
        .send()
        .await
        .map_err(|error| ProbeFailure {
            url: url.to_string(),
            error: describe(&error),
        })?;
    let response_time_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);

    let final_url = response.url().to_string();
    let status_code = response.status().as_u16();
    let headers = response.headers().clone();
    let body = read_body(response).await;

    let content_type = header_text(&headers, &CONTENT_TYPE);
    let text = charset::decode(content_type.as_deref(), &body);
    let declared_length = header_text(&headers, &CONTENT_LENGTH).and_then(|v| v.parse().ok());

    Ok(ProbeResult {
        url: url.to_string(),
        final_url,
        status_code,
        title: title::extract(&text),
        server: header_text(&headers, &SERVER),
        content_type,
        content_length: declared_length.unwrap_or(body.len() as u64),
        tech: rules.detect(&headers, &text),
        response_time_ms,
    })
}

// A body that is cut off by an error or the timeout is still useful: the
// status line and headers arrived, so the bytes read so far are kept.
async fn read_body(mut response: Response) -> Vec<u8> {
    let mut body = Vec::new();
    while body.len() < BODY_LIMIT {
        match response.chunk().await {
            Ok(Some(chunk)) => body.extend_from_slice(&chunk),
            Ok(None) | Err(_) => break,
        }
    }
    body.truncate(BODY_LIMIT);
    body
}

fn header_text(headers: &HeaderMap, name: &HeaderName) -> Option<String> {
    let value = headers.get(name)?;
    Some(String::from_utf8_lossy(value.as_bytes()).trim().to_string())
}

// reqwest's top-level message hides the cause ("error sending request"), so
// the innermost source is reported instead.
fn describe(error: &reqwest::Error) -> String {
    if error.is_timeout() {
        return "timeout".to_string();
    }
    if error.is_redirect() {
        return "too many redirects".to_string();
    }
    let mut source: &dyn std::error::Error = error;
    while let Some(inner) = source.source() {
        source = inner;
    }
    source.to_string()
}

#[cfg(test)]
mod tests {
    use encoding_rs::SHIFT_JIS;
    use wiremock::matchers::{header, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    use super::*;

    fn config() -> ClientConfig {
        ClientConfig {
            timeout: Duration::from_secs(5),
            follow_redirects: true,
            headers: Vec::new(),
            proxy: None,
        }
    }

    fn rules() -> RuleSet {
        RuleSet::embedded().unwrap()
    }

    fn url(server: &MockServer, path: &str) -> Url {
        Url::parse(&format!("{}{path}", server.uri())).unwrap()
    }

    #[tokio::test]
    async fn reports_status_title_server_and_tech() {
        let server = MockServer::start().await;
        let html = "<html><head><title>Admin Login</title></head>\
                    <script src=\"/js/jquery.min.js\"></script></html>";
        Mock::given(method("GET"))
            .and(path("/"))
            .respond_with(
                ResponseTemplate::new(200)
                    .insert_header("server", "nginx/1.25.3")
                    .insert_header("x-powered-by", "PHP/8.2.1")
                    .set_body_raw(html, "text/html; charset=utf-8"),
            )
            .mount(&server)
            .await;

        let target = url(&server, "/");
        let result = probe(&build_client(&config()).unwrap(), &rules(), &target)
            .await
            .unwrap();

        assert_eq!(result.url, target.as_str());
        assert_eq!(result.final_url, target.as_str());
        assert_eq!(result.status_code, 200);
        assert_eq!(result.title.as_deref(), Some("Admin Login"));
        assert_eq!(result.server.as_deref(), Some("nginx/1.25.3"));
        assert_eq!(
            result.content_type.as_deref(),
            Some("text/html; charset=utf-8")
        );
        assert_eq!(result.content_length, html.len() as u64);
        assert_eq!(result.tech, ["nginx", "PHP", "jQuery"]);
    }

    #[tokio::test]
    async fn decodes_shift_jis_title() {
        let server = MockServer::start().await;
        let (body, _, _) = SHIFT_JIS.encode("<title>管理画面 ログイン</title>");
        Mock::given(method("GET"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_raw(body.into_owned(), "text/html; charset=Shift_JIS"),
            )
            .mount(&server)
            .await;

        let result = probe(
            &build_client(&config()).unwrap(),
            &rules(),
            &url(&server, "/"),
        )
        .await
        .unwrap();

        assert_eq!(result.title.as_deref(), Some("管理画面 ログイン"));
    }

    async fn mount_redirect(server: &MockServer) {
        Mock::given(method("GET"))
            .and(path("/old"))
            .respond_with(ResponseTemplate::new(302).insert_header("location", "/new"))
            .mount(server)
            .await;
        Mock::given(method("GET"))
            .and(path("/new"))
            .respond_with(ResponseTemplate::new(200).set_body_string("<title>New</title>"))
            .mount(server)
            .await;
    }

    #[tokio::test]
    async fn follows_redirects_to_final_url() {
        let server = MockServer::start().await;
        mount_redirect(&server).await;

        let result = probe(
            &build_client(&config()).unwrap(),
            &rules(),
            &url(&server, "/old"),
        )
        .await
        .unwrap();

        assert_eq!(result.final_url, url(&server, "/new").as_str());
        assert_eq!(result.status_code, 200);
        assert_eq!(result.title.as_deref(), Some("New"));
    }

    #[tokio::test]
    async fn reports_redirect_response_when_following_is_disabled() {
        let server = MockServer::start().await;
        mount_redirect(&server).await;
        let client = build_client(&ClientConfig {
            follow_redirects: false,
            ..config()
        })
        .unwrap();

        let result = probe(&client, &rules(), &url(&server, "/old"))
            .await
            .unwrap();

        assert_eq!(result.final_url, url(&server, "/old").as_str());
        assert_eq!(result.status_code, 302);
    }

    #[tokio::test]
    async fn sends_custom_headers() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(header("cookie", "sid=abc"))
            .and(header("user-agent", "custom-agent"))
            .respond_with(ResponseTemplate::new(200))
            .mount(&server)
            .await;
        let client = build_client(&ClientConfig {
            headers: vec!["Cookie: sid=abc".into(), "User-Agent: custom-agent".into()],
            ..config()
        })
        .unwrap();

        let result = probe(&client, &rules(), &url(&server, "/")).await.unwrap();

        assert_eq!(result.status_code, 200);
    }

    #[tokio::test]
    async fn truncates_body_at_limit_but_reports_declared_length() {
        let server = MockServer::start().await;
        let mut html = String::from("<title>Big</title>");
        html.push_str(&"a".repeat(BODY_LIMIT * 2));
        html.push_str("<script src=\"/jquery.js\"></script>");
        Mock::given(method("GET"))
            .respond_with(ResponseTemplate::new(200).set_body_string(html.clone()))
            .mount(&server)
            .await;

        let result = probe(
            &build_client(&config()).unwrap(),
            &rules(),
            &url(&server, "/"),
        )
        .await
        .unwrap();

        assert_eq!(result.title.as_deref(), Some("Big"));
        assert_eq!(result.content_length, html.len() as u64);
        assert!(result.tech.is_empty(), "content past the limit is not read");
    }

    #[tokio::test]
    async fn reports_failure_when_nothing_listens() {
        // Bind and drop a listener to get a port that is very likely closed.
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        drop(listener);
        let target = Url::parse(&format!("http://127.0.0.1:{port}/")).unwrap();

        let failure = probe(&build_client(&config()).unwrap(), &rules(), &target)
            .await
            .unwrap_err();

        assert_eq!(failure.url, target.as_str());
        assert!(!failure.error.is_empty());
    }

    #[test]
    fn rejects_malformed_headers() {
        for header in ["no-colon", "bad name: x", "X-Test: bad\nvalue"] {
            let result = build_client(&ClientConfig {
                headers: vec![header.into()],
                ..config()
            });
            assert!(result.is_err(), "header '{header}' must be rejected");
        }
    }

    #[test]
    fn rejects_invalid_proxy_url() {
        let result = build_client(&ClientConfig {
            proxy: Some("not a url".into()),
            ..config()
        });
        assert!(result.is_err());
    }
}
