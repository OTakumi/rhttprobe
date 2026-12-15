# rhttprobe

URL の一覧をプローブし、それぞれでどのような Web サービスが稼働しているか（ステータスコード、最終 URL、タイトル、ヘッダ、検出した技術）を報告する Rust 製の CLI。projectdiscovery/httpx を参考にしている。許可を得た脆弱性診断の探索フェーズと CTF での利用を想定しており、日本語のサイトを対象にすることが多い。

## グローバルのルールとの関係

プロジェクト開始時（2026-12-15）に、`~/.claude/CLAUDE.md` と `~/.claude/rules/` にあるグローバルの作業ルールを、このプロジェクトでは当面適用しないと所有者が決めた。具体的には次のとおり。

- オーケストレーションの手順、Issue 起点の進め方、設計の承認、エージェント間の引き継ぎは行わない。メインの会話で直接作業する。
- 境界づけられたコンテキストごとのワークスペース構成ではなく、単一のクレートとする。
- `docs/spec.md` は 1 つの文書とし、`docs/spec/<capability>/` の構成は取らない。
- 依存クレートの追加に承認の手続きは要らない。ただし、何をなぜ追加したかは伝える。

引き続き有効なものは次のとおり。

- チャットは日本語、コードとコメントは英語、`docs/` 配下の文書と `README.md` は日本語で書く。
- git の保護: `main` / `develop` に直接コミットしない、ステージはパスを明示する、履歴を書き換えない、フックを回避しない。

ここに挙げていない事柄まで適用外だと決めつけず、先に確認すること。

## コマンド

素の `cargo build` / `cargo test` / `cargo clippy` はフックで止められる。タスクランナーを使うこと。

| 作業 | コマンド |
|---|---|
| ビルド | `cargo make build` |
| テスト（cargo-nextest） | `cargo make test` |
| 整形の確認と clippy（警告はエラー扱い） | `cargo make lint` |
| 整形 | `cargo make format` |
| 依存クレートの脆弱性・ライセンス・取得元の検査（cargo-deny） | `cargo make audit` |
| コミット時の検査を手動で実行 | `prek run --all-files` |
| プッシュ時の検査を手動で実行 | `prek run --all-files --stage pre-push` |

git のフックは prek（`prek.toml`）で管理している。コミット時に秘密情報の検査・整形の確認・clippy・ビルドを、プッシュ時にテストを実行する。`prek install` は `.git/hooks` に書き込むので、Claude ではなく所有者が実行する。

## 構成

| パス | 役割 |
|---|---|
| `src/main.rs` | 全体のつなぎ込み: 入力 → 並行プローブ → 出力、頻度の上限、スピナーのループ |
| `src/cli.rs` | コマンドラインのオプション（clap） |
| `src/input.rs` | URL の収集、検証、重複の除外、ポートの展開 |
| `src/probe.rs` | HTTP クライアントの構築と、1 つの URL のプローブ |
| `src/charset.rs` | 本文の文字コードの判定と UTF-8 への変換 |
| `src/title.rs` | HTML のタイトルの抽出 |
| `src/tech.rs` | 技術検出のルールと判定 |
| `src/output.rs` | テキストと JSON Lines の整形 |
| `src/progress.rs` | 標準エラーに描くスピナー |
| `tests/cli.rs` | ビルドしたバイナリを起動する E2E テスト |
| `docs/spec.md` | MVP の仕様 |

## 決まりごと

- `docs/spec.md` と `README.md` は、利用者から見える挙動を説明する。挙動を変えるときは、コードと同じ変更の中で両方を更新する。
- `charset`、`title`、`tech`、`output` と、`input` のうち解析を行う部分は I/O を行わない。値を渡すだけのテストを書く。`probe` と `tests/cli.rs` はローカルの wiremock サーバーを使う。テストから外部のホストには接続しない。
- 結果は標準出力に、警告・スピナー・集計は標準エラーに出す。標準出力は、パイプで渡したときに常に機械的に読める状態を保つ。
- doc テストはない（バイナリのみのクレートのため）。nextest は doc テストを実行しないので、`src/lib.rs` を作る場合は `test` タスクに `cargo test --doc` を追加する。
- クレートにはまだライセンスがない。`Cargo.toml` の `publish = false` と `deny.toml` の `[licenses.private]` はそのための設定であり、ライセンスを決めたら両方を見直す。
- MVP の対象外と決めたもの: スキームの自動判定、および組み込みの技術検出ルールを Wappalyzer 形式の定義に置き換えること（MVP の機能を一通り検証した後に実装する予定）。
