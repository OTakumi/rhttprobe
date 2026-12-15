//! Schema and validation of the technology rule file.
//!
//! The rule file is TOML. It is read into [`RawRule`], whose shape rejects
//! unknown keys and unknown sources, and then validated into [`Rule`], which
//! holds an already parsed header name and compiled pattern. A parsed rule
//! therefore cannot fail at detection time.
//!
//! This file is compiled twice: as part of the binary and, through a `#[path]`
//! module, as part of the build script that validates the embedded rule file.
//! It must not refer to anything else in the crate.

use anyhow::{Context, Result, bail};
use http::HeaderName;
use regex::{Regex, RegexBuilder};
use serde::Deserialize;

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
pub struct Rule {
    pub tech: String,
    pub matcher: Matcher,
}

#[derive(Debug)]
pub enum Matcher {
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

/// Parses and validates a TOML rule file, keeping the order of the rules.
///
/// # Errors
///
/// - The text is not valid TOML or has no `rules` array.
/// - A rule has an unknown key, an unknown `source`, or lacks a required key
///   (`header` is required for header rules and rejected for body rules).
/// - A rule has an empty `tech`, an invalid header name, or an empty or
///   invalid `pattern`.
/// - The file contains no rule.
pub fn parse(text: &str) -> Result<Vec<Rule>> {
    let file: RuleFile = toml::from_str(text).context("failed to parse the rule file")?;
    if file.rules.is_empty() {
        bail!("the rule file contains no rule");
    }
    file.rules
        .into_iter()
        .enumerate()
        .map(|(index, raw)| {
            Rule::from_raw(raw).with_context(|| format!("rule #{} is invalid", index + 1))
        })
        .collect()
}
