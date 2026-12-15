use std::path::PathBuf;

use clap::Parser;

/// Probe URLs and report which web services are running on them.
#[derive(Debug, Parser)]
#[command(version, about)]
pub struct Cli {
    /// Target URL with scheme (repeatable)
    #[arg(short = 'u', long = "url", value_name = "URL")]
    pub urls: Vec<String>,

    /// File containing one target URL per line
    #[arg(short = 'l', long = "list", value_name = "FILE")]
    pub list: Option<PathBuf>,

    /// Ports to probe on every target, e.g. 80,8080,8000-8010
    #[arg(short = 'p', long = "ports", value_name = "PORTS")]
    pub ports: Option<String>,

    /// Number of URLs probed at the same time
    #[arg(short = 'c', long, default_value_t = 50, value_parser = clap::value_parser!(u32).range(1..))]
    pub concurrency: u32,

    /// Maximum number of requests started per second
    #[arg(long, value_name = "N", value_parser = clap::value_parser!(u32).range(1..))]
    pub rate_limit: Option<u32>,

    /// Timeout of one request in seconds
    #[arg(long, default_value_t = 10, value_name = "SECONDS", value_parser = clap::value_parser!(u64).range(1..))]
    pub timeout: u64,

    /// Do not follow redirects
    #[arg(long)]
    pub no_follow: bool,

    /// Header added to every request, e.g. 'Cookie: sid=abc' (repeatable)
    #[arg(short = 'H', long = "header", value_name = "HEADER")]
    pub headers: Vec<String>,

    /// HTTP or SOCKS5 proxy URL, e.g. http://127.0.0.1:8080
    #[arg(long, value_name = "URL")]
    pub proxy: Option<String>,

    /// Print results as JSON Lines
    #[arg(long)]
    pub json: bool,
}
