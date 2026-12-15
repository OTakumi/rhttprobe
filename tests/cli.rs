//! End-to-end tests that run the compiled binary against a local mock server.

use std::io::Write;
use std::process::{Command, Output, Stdio};

use serde_json::{Value, json};
use wiremock::matchers::{header, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

const CLOSED_PORT_URL: &str = "http://127.0.0.1:1/";

struct Run {
    code: Option<i32>,
    stdout: String,
    stderr: String,
}

impl Run {
    fn stdout_lines(&self) -> Vec<&str> {
        self.stdout.lines().collect()
    }

    fn json_lines(&self) -> Vec<Value> {
        self.stdout
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }
}

/// Runs the binary with `args`, feeding `stdin` when given.
///
/// The process is driven on a blocking thread so the mock server keeps
/// answering while the test waits for the binary to exit.
async fn rhttprobe(args: &[&str], stdin: Option<&str>) -> Run {
    let args: Vec<String> = args.iter().map(|arg| arg.to_string()).collect();
    let stdin = stdin.map(str::to_string);
    let output = tokio::task::spawn_blocking(move || spawn(&args, stdin.as_deref()))
        .await
        .unwrap();
    Run {
        code: output.status.code(),
        stdout: String::from_utf8(output.stdout).unwrap(),
        stderr: String::from_utf8(output.stderr).unwrap(),
    }
}

fn spawn(args: &[String], stdin: Option<&str>) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_rhttprobe"));
    command
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        // A proxy configured in the developer's environment must not
        // intercept requests to the local mock server.
        .env("NO_PROXY", "127.0.0.1");
    let Some(input) = stdin else {
        return command.stdin(Stdio::null()).output().unwrap();
    };
    let mut child = command.stdin(Stdio::piped()).spawn().unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    child.wait_with_output().unwrap()
}

async fn mock_site() -> MockServer {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("server", "nginx/1.25.3")
                .set_body_raw("<title>Top Page</title>", "text/html; charset=utf-8"),
        )
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/old"))
        .respond_with(ResponseTemplate::new(302).insert_header("location", "/"))
        .mount(&server)
        .await;
    server
}

#[tokio::test(flavor = "multi_thread")]
async fn prints_one_text_line_per_responding_url_from_stdin() {
    let server = mock_site().await;
    let input = format!("{}/\n\n{CLOSED_PORT_URL}\n", server.uri());

    let run = rhttprobe(&[], Some(&input)).await;

    assert_eq!(run.code, Some(0));
    assert_eq!(
        run.stdout_lines(),
        [format!(
            "{}/ [200] [Top Page] [nginx/1.25.3] [nginx]",
            server.uri()
        )]
    );
    assert!(run.stderr.contains("done: 1 succeeded, 1 failed"));
}

#[tokio::test(flavor = "multi_thread")]
async fn json_output_includes_failures_with_error() {
    let server = mock_site().await;
    let target = format!("{}/", server.uri());

    let run = rhttprobe(&["-u", &target, "-u", CLOSED_PORT_URL, "--json"], None).await;

    assert_eq!(run.code, Some(0));
    let records = run.json_lines();
    assert_eq!(records.len(), 2);
    let success = records.iter().find(|r| r["url"] == target).unwrap();
    assert_eq!(success["final_url"], target);
    assert_eq!(success["status_code"], 200);
    assert_eq!(success["title"], "Top Page");
    assert_eq!(success["server"], "nginx/1.25.3");
    assert_eq!(success["content_type"], "text/html; charset=utf-8");
    assert_eq!(success["content_length"], "<title>Top Page</title>".len());
    assert_eq!(success["tech"], json!(["nginx"]));
    let failure = records
        .iter()
        .find(|r| r["url"] == CLOSED_PORT_URL)
        .unwrap();
    assert!(failure["error"].is_string());
    assert_eq!(failure.as_object().unwrap().len(), 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn merges_and_deduplicates_all_input_sources() {
    let server = mock_site().await;
    let target = format!("{}/", server.uri());
    let list = std::env::temp_dir().join(format!("rhttprobe-list-{}.txt", std::process::id()));
    std::fs::write(&list, format!("{target}\n{}/old\n", server.uri())).unwrap();

    let run = rhttprobe(
        &["-u", &target, "-l", list.to_str().unwrap(), "--json"],
        Some(&format!("{target}\n")),
    )
    .await;
    std::fs::remove_file(&list).unwrap();

    let mut probed: Vec<String> = run
        .json_lines()
        .iter()
        .map(|record| record["url"].as_str().unwrap().to_string())
        .collect();
    probed.sort();
    assert_eq!(probed, [target.clone(), format!("{}/old", server.uri())]);
}

#[tokio::test(flavor = "multi_thread")]
async fn no_follow_reports_the_redirect_itself() {
    let server = mock_site().await;
    let target = format!("{}/old", server.uri());

    let followed = rhttprobe(&["-u", &target, "--json"], None).await;
    let not_followed = rhttprobe(&["-u", &target, "--json", "--no-follow"], None).await;

    let followed = &followed.json_lines()[0];
    assert_eq!(followed["status_code"], 200);
    assert_eq!(followed["final_url"], format!("{}/", server.uri()));
    let not_followed = &not_followed.json_lines()[0];
    assert_eq!(not_followed["status_code"], 302);
    assert_eq!(not_followed["final_url"], target);
}

#[tokio::test(flavor = "multi_thread")]
async fn ports_option_replaces_the_port_of_each_url() {
    let server = mock_site().await;
    let port = server.address().port().to_string();

    let run = rhttprobe(&["-u", CLOSED_PORT_URL, "-p", &port, "--json"], None).await;

    let records = run.json_lines();
    assert_eq!(records.len(), 1);
    assert_eq!(records[0]["url"], format!("http://127.0.0.1:{port}/"));
    assert_eq!(records[0]["status_code"], 200);
}

#[tokio::test(flavor = "multi_thread")]
async fn header_option_is_sent_with_the_request() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(header("x-pentest", "acme"))
        .respond_with(ResponseTemplate::new(204))
        .mount(&server)
        .await;
    let target = format!("{}/", server.uri());

    let with_header = rhttprobe(&["-u", &target, "-H", "X-Pentest: acme", "--json"], None).await;
    let without_header = rhttprobe(&["-u", &target, "--json"], None).await;

    assert_eq!(with_header.json_lines()[0]["status_code"], 204);
    assert_eq!(without_header.json_lines()[0]["status_code"], 404);
}

#[tokio::test(flavor = "multi_thread")]
async fn rate_limit_spaces_out_requests() {
    let started = std::time::Instant::now();

    let run = rhttprobe(
        &[
            "-u",
            "http://127.0.0.1:1/a",
            "-u",
            "http://127.0.0.1:1/b",
            "-u",
            "http://127.0.0.1:1/c",
            "--rate-limit",
            "4",
        ],
        None,
    )
    .await;

    // Three requests at four per second start at 0 ms, 250 ms and 500 ms.
    assert!(started.elapsed() >= std::time::Duration::from_millis(450));
    assert!(run.stderr.contains("done: 0 succeeded, 3 failed"));
}

#[tokio::test(flavor = "multi_thread")]
async fn skips_lines_without_scheme_with_a_warning() {
    let server = mock_site().await;
    let input = format!("example.com\n{}/\n", server.uri());

    let run = rhttprobe(&[], Some(&input)).await;

    assert_eq!(run.code, Some(0));
    assert_eq!(run.stdout_lines().len(), 1);
    assert!(run.stderr.contains("warning: skipped 'example.com'"));
}

#[tokio::test(flavor = "multi_thread")]
async fn fails_when_no_valid_url_is_given() {
    let run = rhttprobe(&["-u", "example.com"], None).await;

    assert_eq!(run.code, Some(1));
    assert!(run.stdout.is_empty());
    assert!(run.stderr.contains("error: no valid target URL given"));
}

#[tokio::test(flavor = "multi_thread")]
async fn fails_on_invalid_options() {
    let cases: [&[&str]; 8] = [
        &["-u", "http://127.0.0.1:1/", "-p", "0"],
        &["-u", "http://127.0.0.1:1/", "-p", "90-80"],
        &["-u", "http://127.0.0.1:1/", "-H", "no-colon"],
        &["-u", "http://127.0.0.1:1/", "-H", "bad name: x"],
        &["-u", "http://127.0.0.1:1/", "-H", "X-Test: bad\nvalue"],
        &["-u", "http://127.0.0.1:1/", "--proxy", "not a url"],
        &["-u", "http://127.0.0.1:1/", "-c", "0"],
        &["-l", "/nonexistent/rhttprobe-urls.txt"],
    ];
    for args in cases {
        let run = rhttprobe(args, None).await;

        assert_ne!(run.code, Some(0), "args {args:?} must be rejected");
        assert!(run.stdout.is_empty(), "args {args:?} must print no result");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn piped_stderr_contains_no_spinner_control_sequences() {
    let server = mock_site().await;
    let target = format!("{}/", server.uri());

    let run = rhttprobe(&["-u", &target], None).await;

    assert!(!run.stderr.contains('\u{1b}'));
    assert!(!run.stderr.contains('\r'));
}

#[tokio::test(flavor = "multi_thread")]
async fn decodes_shift_jis_title() {
    let server = MockServer::start().await;
    let (body, _, _) = encoding_rs::SHIFT_JIS.encode("<title>管理画面 ログイン</title>");
    Mock::given(method("GET"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_raw(body.into_owned(), "text/html; charset=Shift_JIS"),
        )
        .mount(&server)
        .await;
    let target = format!("{}/", server.uri());

    let run = rhttprobe(&["-u", &target, "--json"], None).await;

    assert_eq!(run.json_lines()[0]["title"], "管理画面 ログイン");
}

#[tokio::test(flavor = "multi_thread")]
async fn reads_only_the_first_mebibyte_of_the_body() {
    let server = MockServer::start().await;
    let mut html = String::from("<title>Big</title>");
    html.push_str(&"a".repeat(2 * 1024 * 1024));
    html.push_str("<script src=\"/jquery.js\"></script>");
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(200).set_body_string(html.clone()))
        .mount(&server)
        .await;
    let target = format!("{}/", server.uri());

    let run = rhttprobe(&["-u", &target, "--json"], None).await;

    let record = &run.json_lines()[0];
    assert_eq!(record["title"], "Big");
    assert_eq!(record["content_length"], html.len());
    assert_eq!(
        record["tech"],
        json!([]),
        "content past the limit is not read"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn header_option_overrides_the_default_user_agent() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(header("user-agent", "custom-agent"))
        .respond_with(ResponseTemplate::new(204))
        .mount(&server)
        .await;
    let target = format!("{}/", server.uri());

    let custom = rhttprobe(
        &["-u", &target, "-H", "User-Agent: custom-agent", "--json"],
        None,
    )
    .await;
    let default = rhttprobe(&["-u", &target, "--json"], None).await;

    assert_eq!(custom.json_lines()[0]["status_code"], 204);
    assert_eq!(default.json_lines()[0]["status_code"], 404);
}
