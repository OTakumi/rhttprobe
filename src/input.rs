use std::collections::HashSet;

use anyhow::{Context, Result, bail};
use url::Url;

/// Targets to probe plus the input lines that were rejected.
#[derive(Debug, Default)]
pub struct Targets {
    pub urls: Vec<Url>,
    pub rejected: Vec<String>,
}

/// Parses a port list such as `80,8080,8000-8010`.
///
/// # Errors
///
/// - An entry is not a number in 1..=65535.
/// - A range has its start after its end.
pub fn parse_ports(spec: &str) -> Result<Vec<u16>> {
    let mut ports = Vec::new();
    for part in spec.split(',').map(str::trim).filter(|p| !p.is_empty()) {
        let (start, end) = match part.split_once('-') {
            Some((start, end)) => (parse_port(start)?, parse_port(end)?),
            None => {
                let port = parse_port(part)?;
                (port, port)
            }
        };
        if start > end {
            bail!("invalid port range '{part}': start is greater than end");
        }
        ports.extend(start..=end);
    }
    if ports.is_empty() {
        bail!("no port given in '{spec}'");
    }
    Ok(ports)
}

fn parse_port(text: &str) -> Result<u16> {
    let port: u16 = text
        .trim()
        .parse()
        .with_context(|| format!("invalid port '{text}'"))?;
    if port == 0 {
        bail!("invalid port '0'");
    }
    Ok(port)
}

/// Turns raw input lines into the deduplicated list of URLs to probe.
///
/// Lines without an `http` / `https` scheme are reported in
/// [`Targets::rejected`] instead of failing the whole run. When `ports` is
/// non-empty, each URL is replaced by one URL per port; scheme, host and path
/// are kept as given.
pub fn collect_targets<I, S>(lines: I, ports: &[u16]) -> Targets
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut targets = Targets::default();
    let mut seen = HashSet::new();
    for line in lines {
        let line = line.as_ref().trim();
        if line.is_empty() {
            continue;
        }
        let Some(url) = parse_target(line) else {
            targets.rejected.push(line.to_string());
            continue;
        };
        for expanded in expand_ports(url, ports) {
            if seen.insert(expanded.to_string()) {
                targets.urls.push(expanded);
            }
        }
    }
    targets
}

fn parse_target(line: &str) -> Option<Url> {
    let url = Url::parse(line).ok()?;
    let supported = matches!(url.scheme(), "http" | "https") && url.host_str().is_some();
    supported.then_some(url)
}

fn expand_ports(url: Url, ports: &[u16]) -> Vec<Url> {
    if ports.is_empty() {
        return vec![url];
    }
    ports
        .iter()
        .filter_map(|&port| {
            let mut expanded = url.clone();
            expanded.set_port(Some(port)).ok()?;
            Some(expanded)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn urls(targets: &Targets) -> Vec<&str> {
        targets.urls.iter().map(Url::as_str).collect()
    }

    #[test]
    fn parses_single_ports_and_ranges() {
        assert_eq!(
            parse_ports("80, 8080,8000-8002").unwrap(),
            vec![80, 8080, 8000, 8001, 8002]
        );
    }

    #[test]
    fn rejects_invalid_port_specs() {
        for spec in ["", "abc", "0", "70000", "90-80", "80-"] {
            assert!(parse_ports(spec).is_err(), "spec '{spec}' must be rejected");
        }
    }

    #[test]
    fn skips_blank_lines_and_duplicates() {
        let targets = collect_targets(
            [
                "https://a.example",
                "",
                "  ",
                "https://a.example/",
                "http://b.example/x",
            ],
            &[],
        );
        assert_eq!(urls(&targets), ["https://a.example/", "http://b.example/x"]);
        assert!(targets.rejected.is_empty());
    }

    #[test]
    fn rejects_lines_without_http_scheme() {
        let targets = collect_targets(["a.example", "ftp://a.example", "https://ok.example"], &[]);
        assert_eq!(urls(&targets), ["https://ok.example/"]);
        assert_eq!(targets.rejected, ["a.example", "ftp://a.example"]);
    }

    #[test]
    fn replaces_port_and_keeps_scheme_and_path() {
        let targets = collect_targets(["http://a.example:3000/admin"], &[80, 443, 8080]);
        assert_eq!(
            urls(&targets),
            [
                "http://a.example/admin",
                "http://a.example:443/admin",
                "http://a.example:8080/admin"
            ]
        );
    }
}
