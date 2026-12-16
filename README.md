# rhttprobe

URL の一覧を受け取り、それぞれでどのようなサービスが稼働しているかを高速に調べる CLI ツールです。[projectdiscovery/httpx](https://github.com/projectdiscovery/httpx) を参考に、Rust で実装しています。

脆弱性診断の探索フェーズや CTF での利用を想定しています。**調査の許可を得ている対象にだけ使用してください。**

## 調べられる内容

- ステータスコード
- リダイレクトを追従した後の最終 URL
- HTML のタイトル（Shift_JIS、EUC-JP、ISO-2022-JP にも対応）
- `Server`、`Content-Type`、`Content-Length` ヘッダ
- 使われている技術（Web サーバー、言語、フレームワーク、CMS など）
- 応答時間

## インストール

Rust のツールチェーンが必要です。使うバージョンは `rust-toolchain.toml` で固定しており、rustup が自動で導入します。

```sh
cargo install --path .
```

## 使い方

URL はスキーム（`http://` または `https://`）付きで指定します。入力元は 3 つあり、同時に指定するとすべてを合わせて調べます。

```sh
# 引数で指定する（複数指定可）
rhttprobe -u https://example.com -u http://example.org

# ファイルから読む（1 行 1 URL）
rhttprobe -l urls.txt

# 標準入力から読む
cat urls.txt | rhttprobe
```

出力は 1 行 1 結果で、完了した順に出ます（入力の順序とは一致しません）。

```
https://example.com/ [200] [Example Domain] [cloudflare] [Cloudflare]
```

並びは、最終 URL、ステータスコード、タイトル、`Server` ヘッダ、検出した技術です。値のない項目は角括弧ごと省かれます。

応答がなかった URL は出力されません。終了時に、成功と失敗の件数が標準エラーに出ます。

```
done: 3 succeeded, 1 failed
```

処理中は、スピナーと進捗が標準エラーに表示されます。

```
⠹ 12/50 probed, 2 failed
```

この表示は標準エラーが端末のときだけ出ます。結果をパイプやファイルに渡しても、結果には混ざりません。

## オプション

| オプション | 既定値 | 内容 |
|---|---|---|
| `-u, --url <URL>` | | 調べる URL（複数指定可） |
| `-l, --list <FILE>` | | URL を 1 行 1 件で書いたファイル |
| `-p, --ports <PORTS>` | | 各 URL を、指定したポートごとに調べる（例: `80,8080,8000-8010`） |
| `-c, --concurrency <N>` | 50 | 同時に調べる URL の数 |
| `--rate-limit <N>` | 制限なし | 1 秒あたりに送るリクエスト数の上限 |
| `--timeout <SECONDS>` | 10 | 1 つの URL にかける時間の上限（秒） |
| `--no-follow` | | リダイレクトを追従しない |
| `-H, --header <HEADER>` | | すべてのリクエストに付けるヘッダ（複数指定可） |
| `--proxy <URL>` | | 経由する HTTP または SOCKS5 のプロキシ |
| `--json` | | 結果を JSON Lines で出力する |
| `-h, --help` | | ヘルプを表示する |
| `-V, --version` | | バージョンを表示する |

## 使用例

### 複数のポートを調べる

入力した URL のポートを、指定したポートに置き換えて調べます。スキーム、ホスト、パスは入力のままです。

```sh
rhttprobe -u http://target.example -p 80,8000-8010,8080
```

スキームは自動で切り替わりません。`http://` の URL に `-p 443` を指定すると、`http://target.example:443` を調べます。

### 診断対象への負荷を抑える

```sh
rhttprobe -l urls.txt -c 10 --rate-limit 5
```

`--rate-limit` が数えるのは、入力した URL への最初のリクエストだけです。リダイレクトの追従で発生するリクエストは数えません。

### 認証情報や識別用のヘッダを付ける

```sh
rhttprobe -l urls.txt -H 'Cookie: session=abc123' -H 'X-Pentest: company-name'
```

`User-Agent` を指定しない場合は `rhttprobe/<バージョン>` を送ります。

### Burp Suite などのプロキシを経由する

```sh
rhttprobe -l urls.txt --proxy http://127.0.0.1:8080
rhttprobe -l urls.txt --proxy socks5://127.0.0.1:1080
```

### リダイレクト元の応答を見る

```sh
rhttprobe -u http://example.com/login --no-follow
```

### 他のツールと連携する

`--json` を付けると、1 行 1 結果の JSON を出力します。

```sh
# 200 を返した URL だけを取り出す
rhttprobe -l urls.txt --json | jq -r 'select(.status_code == 200) | .final_url'

# WordPress が動いている URL を取り出す
rhttprobe -l urls.txt --json | jq -r 'select(.tech // [] | index("WordPress")) | .final_url'
```

## JSON Lines の形式

```json
{"url":"https://example.com/","final_url":"https://example.com/","status_code":200,"title":"Example Domain","server":"cloudflare","content_type":"text/html; charset=utf-8","content_length":577,"tech":["Cloudflare"],"response_time_ms":167}
```

| キー | 内容 |
|---|---|
| `url` | 調べた URL（`-p` を指定した場合は、ポートを置き換えた後の URL） |
| `final_url` | リダイレクトを追従した後の URL |
| `status_code` | ステータスコード |
| `title` | HTML のタイトル |
| `server` | `Server` ヘッダの値 |
| `content_type` | `Content-Type` ヘッダの値 |
| `content_length` | `Content-Length` ヘッダの値。ヘッダがなければ、読み込んだ本文のバイト数 |
| `tech` | 検出した技術の配列 |
| `response_time_ms` | 応答時間（ミリ秒） |

`title`、`server`、`content_type` は、値がなければキーごと省かれます。

応答がなかった URL は、`--json` のときに限り、`url` と `error` だけを持つ行として出力されます。

```json
{"url":"http://127.0.0.1:1/","error":"Connection refused (os error 111)"}
```

## 知っておくべき挙動

- TLS 証明書は検証しません。自己署名や期限切れの証明書を持つホストも結果に出ます。
- スキームのない行（`example.com` など）は、警告を標準エラーに出して読み飛ばします。
- 空行と重複した URL は除外します。
- リダイレクトは最大 10 回まで追従します。超えた場合は失敗として扱います。
- 本文は先頭 1 MiB まで読み込みます。それより後ろにあるタイトルや技術の手がかりは検出されません。
- `--timeout` は、リダイレクトの追従と本文の読み込みを含めた全体にかかります。
- 技術の検出は、バイナリに埋め込んだルール（`rules/tech.toml`）による簡易的な判定です。検出されないことは、その技術が使われていないことを意味しません。
- 終了コードは、調べる URL が 1 件以上あれば 0 です。個々の URL の失敗は終了コードに影響しません。引数の誤りや、有効な URL が 1 件もない場合は 0 以外になります。

## 開発

タスクランナーに [cargo-make](https://github.com/sagiegurari/cargo-make)、テストの実行に [cargo-nextest](https://nexte.st/) を使います。 依存クレートの検査に [cargo-deny](https://github.com/EmbarkStudios/cargo-deny)、秘密情報の検査に [gitleaks](https://github.com/gitleaks/gitleaks) を使うので、あらかじめ導入してください。

```sh
cargo make build   # ビルド
cargo make build-release  # 最適化したバイナリをビルド（`target/release/rhttprobe`）
cargo make test    # テスト（単体テストと、バイナリを起動する E2E テスト）
cargo make lint    # 整形の確認と clippy
cargo make format  # 整形
cargo make audit   # 依存クレートの脆弱性・ライセンスの検査
```

コミット時の検査には [prek](https://github.com/j178/prek) を使います。クローンした後に 1 度だけ、フックを有効にしてください。

```sh
prek install
```

- コミット時: 秘密情報の検査（gitleaks）を毎回実行します。Rust のソースや `Cargo.toml` などを含むコミットでは、整形の確認、clippy、ビルドも実行します。どれかが失敗するとコミットは中断されます。
- プッシュ時: テストを実行します。失敗するとプッシュは中断されます。

手動で実行する場合は、`prek run --all-files`（コミット時の検査）と `prek run --all-files --stage pre-push`（プッシュ時の検査）を使います。

仕様は [docs/spec.md](docs/spec.md) に、処理の流れと関数の対応は [docs/processing-flow.md](docs/processing-flow.md) にあります。
