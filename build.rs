//! Validates the embedded technology rule file so that an invalid rule fails
//! the build instead of the first run.

use std::process::ExitCode;

// Only the validation half of the schema is used here; matching against a
// response happens in the binary.
#[allow(dead_code)]
#[path = "src/tech/schema.rs"]
mod schema;

const RULE_FILE: &str = "rules/tech.toml";

fn main() -> ExitCode {
    for path in [RULE_FILE, "src/tech/schema.rs", "build.rs"] {
        println!("cargo::rerun-if-changed={path}");
    }
    let outcome = std::fs::read_to_string(RULE_FILE)
        .map_err(anyhow::Error::from)
        .and_then(|text| schema::parse(&text));
    match outcome {
        Ok(_) => ExitCode::SUCCESS,
        Err(error) => {
            // Each line is reported separately because a `cargo::error`
            // directive cannot span lines, and TOML errors do.
            for line in format!("{RULE_FILE}: {error:#}").lines() {
                println!("cargo::error={line}");
            }
            ExitCode::FAILURE
        }
    }
}
