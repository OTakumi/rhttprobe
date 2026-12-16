mod charset;
mod cli;
mod input;
mod output;
mod probe;
mod progress;
mod tech;
mod title;

use std::io::{self, BufRead, IsTerminal, Write};
use std::pin::pin;
use std::process::ExitCode;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use clap::Parser;
use futures::{Stream, StreamExt, stream};
use tokio::sync::Mutex;
use tokio::time::{Interval, MissedTickBehavior, interval};

use cli::Cli;
use probe::{ClientConfig, ProbeFailure, ProbeResult};
use progress::Progress;
use tech::RuleSet;

const SPINNER_INTERVAL: Duration = Duration::from_millis(80);

#[tokio::main]
async fn main() -> ExitCode {
    match run(Cli::parse()).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error:#}");
            ExitCode::FAILURE
        }
    }
}

async fn run(cli: Cli) -> Result<()> {
    let ports = match &cli.ports {
        Some(spec) => input::parse_ports(spec)?,
        None => Vec::new(),
    };
    let targets = input::collect_targets(read_lines(&cli)?, &ports);
    for line in &targets.rejected {
        eprintln!("warning: skipped '{line}': not an http:// or https:// URL");
    }
    if targets.urls.is_empty() {
        bail!("no valid target URL given");
    }

    let client = probe::build_client(&ClientConfig {
        timeout: Duration::from_secs(cli.timeout),
        follow_redirects: !cli.no_follow,
        headers: cli.headers.clone(),
        proxy: cli.proxy.clone(),
    })?;
    let rules = RuleSet::embedded()?;
    let limiter = cli.rate_limit.map(rate_limiter);

    let outcomes = stream::iter(&targets.urls)
        .map(|url| {
            let (client, rules, limiter) = (&client, &rules, &limiter);
            async move {
                if let Some(limiter) = limiter {
                    limiter.lock().await.tick().await;
                }
                probe::probe(client, rules, url).await
            }
        })
        .buffer_unordered(cli.concurrency as usize);

    let stderr = io::stderr();
    let progress = Progress::new(stderr, io::stderr().is_terminal(), targets.urls.len());
    report(outcomes, cli.json, progress).await;
    Ok(())
}

/// Prints each outcome as it arrives while animating the progress spinner.
async fn report(
    outcomes: impl Stream<Item = Result<ProbeResult, ProbeFailure>>,
    json: bool,
    mut progress: Progress<io::Stderr>,
) {
    let mut outcomes = pin!(outcomes);
    let mut stdout = io::stdout().lock();
    let mut animation = interval(SPINNER_INTERVAL);
    let (mut succeeded, mut failed) = (0u64, 0u64);
    loop {
        let outcome = tokio::select! {
            outcome = outcomes.next() => outcome,
            _ = animation.tick() => {
                progress.advance();
                continue;
            }
        };
        let Some(outcome) = outcome else { break };
        progress.record(outcome.is_ok());
        match outcome {
            Ok(_) => succeeded += 1,
            Err(_) => failed += 1,
        }
        if let Some(line) = format_outcome(&outcome, json) {
            // The spinner shares the terminal line with the results, so it is
            // erased before a result is printed and redrawn afterwards.
            progress.clear();
            if writeln!(stdout, "{line}").is_err() {
                // The reader closed the pipe (e.g. `| head`); further probing
                // would produce output nobody receives.
                return;
            }
        }
        progress.draw();
    }
    progress.clear();
    eprintln!("done: {succeeded} succeeded, {failed} failed");
}

fn format_outcome(outcome: &Result<ProbeResult, ProbeFailure>, json: bool) -> Option<String> {
    match outcome {
        Ok(result) if json => Some(output::json_line(result)),
        Ok(result) => Some(output::text_line(result)),
        Err(failure) => json.then(|| output::json_failure_line(failure)),
    }
}

fn read_lines(cli: &Cli) -> Result<Vec<String>> {
    let mut lines = cli.urls.clone();
    if let Some(path) = &cli.list {
        let content = std::fs::read_to_string(path)
            .with_context(|| format!("failed to read '{}'", path.display()))?;
        lines.extend(content.lines().map(str::to_string));
    }
    let stdin = io::stdin();
    if !stdin.is_terminal() {
        for line in stdin.lock().lines() {
            lines.push(line.context("failed to read standard input")?);
        }
    }
    Ok(lines)
}

fn rate_limiter(per_second: u32) -> Mutex<Interval> {
    let mut ticker = interval(Duration::from_secs(1) / per_second);
    // After a stall, resume at the configured pace instead of sending the
    // missed requests in one burst.
    ticker.set_missed_tick_behavior(MissedTickBehavior::Delay);
    Mutex::new(ticker)
}
