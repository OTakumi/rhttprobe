# rhttprobe

A Rust CLI that probes a list of URLs and reports which web services run on
them (status code, final URL, title, headers, detected technologies). Modeled
on projectdiscovery/httpx. Intended for the discovery phase of authorized
security assessments and for CTF tasks; Japanese sites are common targets.

## Relation to the global rules

The owner decided at project start (2026-12-15) that the global workflow rules
in `~/.claude/CLAUDE.md` and `~/.claude/rules/` do not apply to this project
for now. Concretely:

- No orchestration loop, issue-driven flow, design gate, or agent hand-offs:
  work directly in the main conversation.
- A single crate, not the workspace-by-bounded-context layout.
- `docs/spec.md` is one plain document, not the `docs/spec/<capability>/` tree.
- New dependencies do not need the approval process, but say which ones were
  added and why.

Still in force: chat in Japanese, code and comments in English, documents
under `docs/` and `README.md` in Japanese, and the git guards (no commits on
`main` / `develop`, explicit staging, no history rewriting, no hook bypass).
Ask before assuming the exemption covers anything not listed here.

## Commands

Bare `cargo build` / `cargo test` / `cargo clippy` are blocked by a hook; use
the task runner.

| Task | Command |
|---|---|
| Build | `cargo make build` |
| Test (cargo-nextest) | `cargo make test` |
| Format check + clippy, warnings are errors | `cargo make lint` |
| Format | `cargo make format` |
| Dependency advisories, licenses, sources (cargo-deny) | `cargo make audit` |
| Run the pre-commit checks by hand | `prek run --all-files` |
| Run the pre-push checks by hand | `prek run --all-files --stage pre-push` |

Git hooks are managed by prek (`prek.toml`): secret scan, format check, clippy
and build on commit; tests on push. `prek install` writes to `.git/hooks`, so
the owner runs it, not Claude.

## Layout

| Path | Role |
|---|---|
| `src/main.rs` | Wiring: input → concurrent probes → output, rate limit, spinner loop |
| `src/cli.rs` | Command-line options (clap) |
| `src/input.rs` | URL collection, validation, deduplication, port expansion |
| `src/probe.rs` | HTTP client construction and the probe of one URL |
| `src/charset.rs` | Body charset detection and decoding to UTF-8 |
| `src/title.rs` | HTML title extraction |
| `src/tech.rs` | Technology detection rules and matcher |
| `src/output.rs` | Text and JSON Lines formatting |
| `src/progress.rs` | Spinner on standard error |
| `tests/cli.rs` | End-to-end tests that run the compiled binary |
| `docs/spec.md` | MVP specification |

## Conventions

- `docs/spec.md` and `README.md` describe user-visible behavior. Update both
  in the same change as the code.
- `charset`, `title`, `tech`, `output` and the parsing half of `input` do no
  I/O; test them with plain values. `probe` and `tests/cli.rs` use a local
  wiremock server. Tests never contact external hosts.
- Results go to standard output; warnings, the spinner and the summary go to
  standard error. Standard output must stay parseable when piped.
- There are no doc tests (binary-only crate) and nextest would not run them.
  If a `src/lib.rs` is introduced, add `cargo test --doc` to the `test` task.
- The crate has no license yet: `publish = false` in `Cargo.toml` and
  `[licenses.private]` in `deny.toml` exist for that reason. Revisit both when
  a license is chosen.
- Out of MVP scope by decision: scheme auto-detection, and replacing the
  built-in technology rules with Wappalyzer-format definitions (planned once
  the MVP features have been verified).
