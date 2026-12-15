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
