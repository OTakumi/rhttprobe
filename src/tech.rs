//! Technology detection driven by a rule file.
//!
//! The rule file is TOML. It is read into [`RawRule`], whose shape rejects
//! unknown keys and unknown sources, and then validated into [`Rule`], which
//! holds an already parsed header name and compiled pattern. A [`RuleSet`]
//! therefore never contains a rule that can fail at detection time.

use anyhow::{Context, Result, bail};
use regex::{Regex, RegexBuilder};
use reqwest::header::{HeaderMap, HeaderName};
use serde::Deserialize;

const EMBEDDED_RULES: &str = include_str!("../rules/tech.toml");

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RuleFile {
    rules: Vec<RawRule>,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "source", rename_all = "lowercase", deny_unknown_fields)]
enum RawRule {
    Header {
        tech: String,
        header: String,
        pattern: String,
    },
    Body {
        tech: String,
        pattern: String,
    },
}

#[derive(Debug)]
struct Rule {
    tech: String,
    matcher: Matcher,
}

#[derive(Debug)]
enum Matcher {
    Header { name: HeaderName, pattern: Regex },
    Body { pattern: Regex },
}

impl Rule {
    fn from_raw(raw: RawRule) -> Result<Self> {
        let (tech, matcher) = match raw {
            RawRule::Header {
                tech,
                header,
                pattern,
            } => {
                let name = HeaderName::from_bytes(header.as_bytes())
                    .with_context(|| format!("invalid header name '{header}'"))?;
                let pattern = compile(&pattern)?;
                (tech, Matcher::Header { name, pattern })
            }
            RawRule::Body { tech, pattern } => {
                let pattern = compile(&pattern)?;
                (tech, Matcher::Body { pattern })
            }
        };
        if tech.trim().is_empty() {
            bail!("'tech' must not be empty");
        }
        Ok(Self { tech, matcher })
    }

    fn matches(&self, headers: &HeaderMap, body: &str) -> bool {
        match &self.matcher {
            Matcher::Header { name, pattern } => headers
                .get_all(name)
                .iter()
                .filter_map(|value| value.to_str().ok())
                .any(|value| pattern.is_match(value)),
            Matcher::Body { pattern } => pattern.is_match(body),
        }
    }
}

fn compile(pattern: &str) -> Result<Regex> {
    // An empty pattern matches every response, which is never what a rule
    // author means.
    if pattern.is_empty() {
        bail!("'pattern' must not be empty");
    }
    RegexBuilder::new(pattern)
        .case_insensitive(true)
        .build()
        .with_context(|| format!("invalid pattern '{pattern}'"))
}

/// Validated technology detection rules, in reporting order.
#[derive(Debug)]
pub struct RuleSet {
    rules: Vec<Rule>,
}

impl RuleSet {
    /// Loads the rules compiled into the binary.
    ///
    /// # Errors
    ///
    /// Fails when the embedded rule file is invalid, for the reasons listed
    /// on [`RuleSet::parse`].
    pub fn embedded() -> Result<Self> {
        Self::parse(EMBEDDED_RULES).context("embedded technology rules are invalid")
    }

    /// Parses and validates a TOML rule file.
    ///
    /// # Errors
    ///
    /// - The text is not valid TOML or has no `rules` array.
    /// - A rule has an unknown key, an unknown `source`, or lacks a required
    ///   key (`header` is required for header rules and rejected for body
    ///   rules).
    /// - A rule has an empty `tech`, an invalid header name, or an empty or
    ///   invalid `pattern`.
    /// - The file contains no rule.
    pub fn parse(text: &str) -> Result<Self> {
        let file: RuleFile = toml::from_str(text).context("failed to parse the rule file")?;
        if file.rules.is_empty() {
            bail!("the rule file contains no rule");
        }
        let rules = file
            .rules
            .into_iter()
            .enumerate()
            .map(|(index, raw)| {
                Rule::from_raw(raw).with_context(|| format!("rule #{} is invalid", index + 1))
            })
            .collect::<Result<Vec<_>>>()?;
        Ok(Self { rules })
    }

    /// Returns the technologies whose rules match the response, without
    /// duplicates.
    pub fn detect(&self, headers: &HeaderMap, body: &str) -> Vec<String> {
        let mut detected: Vec<String> = Vec::new();
        for rule in &self.rules {
            let already_detected = detected.contains(&rule.tech);
            if !already_detected && rule.matches(headers, body) {
                detected.push(rule.tech.clone());
            }
        }
        detected
    }
}

#[cfg(test)]
mod tests {
    use reqwest::header::HeaderValue;

    use super::*;

    fn headers(pairs: &[(&'static str, &'static str)]) -> HeaderMap {
        let mut map = HeaderMap::new();
        for (name, value) in pairs {
            map.append(
                HeaderName::from_static(name),
                HeaderValue::from_static(value),
            );
        }
        map
    }

    fn embedded() -> RuleSet {
        RuleSet::embedded().unwrap()
    }

    fn parse_error(text: &str) -> String {
        format!("{:#}", RuleSet::parse(text).unwrap_err())
    }

    #[test]
    fn embedded_rule_file_is_valid() {
        assert!(!embedded().rules.is_empty());
    }

    #[test]
    fn detects_from_headers() {
        let headers = headers(&[
            ("server", "nginx/1.25.3"),
            ("x-powered-by", "PHP/8.2.1"),
            ("set-cookie", "theme=dark"),
            ("set-cookie", "laravel_session=abc; path=/"),
        ]);
        assert_eq!(embedded().detect(&headers, ""), ["nginx", "PHP", "Laravel"]);
    }

    #[test]
    fn detects_from_body() {
        let body = r#"<meta name="generator" content="WordPress 6.5">
            <link rel="stylesheet" href="/wp-content/themes/x/bootstrap.min.css">
            <script src="/wp-includes/js/jquery/jquery.min.js?ver=3.7.1"></script>"#;
        assert_eq!(
            embedded().detect(&HeaderMap::new(), body),
            ["WordPress", "jQuery", "Bootstrap"]
        );
    }

    #[test]
    fn reports_each_technology_once() {
        let headers = headers(&[
            ("x-powered-by", "PHP/8.2.1"),
            ("set-cookie", "PHPSESSID=abc"),
        ]);
        assert_eq!(embedded().detect(&headers, ""), ["PHP"]);
    }

    #[test]
    fn tomcat_connector_is_not_reported_as_apache_httpd() {
        let headers = headers(&[("server", "Apache-Coyote/1.1")]);
        assert_eq!(embedded().detect(&headers, ""), ["Apache Tomcat"]);
    }

    #[test]
    fn returns_empty_when_nothing_matches() {
        assert!(
            embedded()
                .detect(&HeaderMap::new(), "<html></html>")
                .is_empty()
        );
    }

    #[test]
    fn parses_header_and_body_rules_and_matches_case_insensitively() {
        let rules = RuleSet::parse(
            r#"
            [[rules]]
            tech = "Acme Server"
            source = "header"
            header = "X-Acme"
            pattern = '^acme/'

            [[rules]]
            tech = "Acme CMS"
            source = "body"
            pattern = 'powered by acme'
            "#,
        )
        .unwrap();

        let detected = rules.detect(&headers(&[("x-acme", "ACME/2.0")]), "Powered by Acme");

        assert_eq!(detected, ["Acme Server", "Acme CMS"]);
    }

    #[test]
    fn rejects_rule_files_that_break_the_schema() {
        let cases = [
            ("not toml [", "failed to parse the rule file"),
            ("", "failed to parse the rule file"),
            ("rules = []", "contains no rule"),
            (
                "[[rules]]\ntech = 'A'\nsource = 'cookie'\npattern = 'a'",
                "failed to parse the rule file",
            ),
            (
                "[[rules]]\ntech = 'A'\nsource = 'header'\npattern = 'a'",
                "failed to parse the rule file",
            ),
            (
                "[[rules]]\ntech = 'A'\nsource = 'body'\nheader = 'server'\npattern = 'a'",
                "failed to parse the rule file",
            ),
            (
                "[[rules]]\ntech = 'A'\nsource = 'body'\npatern = 'a'",
                "failed to parse the rule file",
            ),
            (
                "[[rules]]\ntech = 'A'\nsource = 'body'\npattern = 'a'\nnote = 'x'",
                "failed to parse the rule file",
            ),
        ];
        for (text, expected) in cases {
            let error = parse_error(text);
            assert!(
                error.contains(expected),
                "rule file {text:?} must fail with {expected:?}, got {error:?}"
            );
        }
    }

    #[test]
    fn rejects_rules_with_invalid_values_and_names_the_rule() {
        let valid = "[[rules]]\ntech = 'Ok'\nsource = 'body'\npattern = 'ok'\n";
        let cases = [
            (
                "[[rules]]\ntech = ' '\nsource = 'body'\npattern = 'a'",
                "'tech' must not be empty",
            ),
            (
                "[[rules]]\ntech = 'A'\nsource = 'body'\npattern = ''",
                "'pattern' must not be empty",
            ),
            (
                "[[rules]]\ntech = 'A'\nsource = 'body'\npattern = '('",
                "invalid pattern '('",
            ),
            (
                "[[rules]]\ntech = 'A'\nsource = 'header'\nheader = 'bad name'\npattern = 'a'",
                "invalid header name 'bad name'",
            ),
        ];
        for (invalid, expected) in cases {
            let error = parse_error(&format!("{valid}{invalid}"));
            assert!(
                error.contains("rule #2 is invalid") && error.contains(expected),
                "rule {invalid:?} must fail with {expected:?}, got {error:?}"
            );
        }
    }
}
