# 処理の流れ

URL を受け取ってから、HTTP の応答を解析して結果を出力するまでの流れを、関数名と対応づけて示す。外から見える挙動の仕様は [spec.md](spec.md) にある。

- 関数は `モジュール::関数` の形で示す。呼び出し元と同じモジュールの関数は、モジュール名を省く。
- 関数の追加、名前の変更、呼び出し順の変更をしたときは、この図も更新する。

## 1. 全体

```
main::main
 |
 +-> run
      |
      |  (1) 準備
      |
      +-> input::parse_ports         -p を Vec<u16> に変換(指定時のみ)
      +-> read_lines                 -u、-l、標準入力から行を集める
      +-> input::collect_targets     行を Targets { urls, rejected } に変換
      |    +-> parse_target            http / https の URL だけを通す
      |    +-> expand_ports            ポートごとに URL を複製
      |                                (その後、重複を除外)
      +-> probe::build_client        全プローブで共有する Client を作る
      |    +-> parse_headers           -H を HeaderMap に変換
      +-> tech::RuleSet::embedded    埋め込み済みの rules/tech.toml を読む
      |    +-> RuleSet::parse
      |         +-> schema::parse      検証と正規表現のコンパイル
      +-> rate_limiter               --rate-limit の指定時のみ
      |
      |  (2) 並行プローブ: buffer_unordered(-c の値)
      |
      |    URL 1 --> limiter --> probe::probe --+
      |    URL 2 --> limiter --> probe::probe --+
      |    URL n --> limiter --> probe::probe --+
      |                                         |
      |      Result<ProbeResult, ProbeFailure>  |
      |                                         |
      +-> report <------------------------------+
           |
           |  (3) 出力(完了した順)
           |
           +-> Progress::record / clear / draw    標準エラー(端末のときだけ)
           +-> format_outcome                     標準出力
                +-> output::text_line               成功(既定)
                +-> output::json_line               成功(--json)
                +-> output::json_failure_line       失敗(--json のみ)
```

(2) は、(3) の `report` が結果を 1 件ずつ取り出すことで進む。すべてのプローブの完了を待たず、終わったものから出力する。

## 2. 1 つの URL のプローブ

### 2.1 通信

```
probe::probe(client, rules, url)
 |
 +-> client.get(url).send()                           (reqwest)
 |    |
 |    |   rhttprobe                        server
 |    |      | --- TCP connect, TLS --------> |
 |    |      | --- GET /path ---------------> |
 |    |      | <-- 3xx + Location ----------- |   自動で追従(最大 10 回)
 |    |      | --- GET /next ---------------> |   途中の応答は残らない
 |    |      | <-- status line + headers ---- |   ここまでが response_time_ms
 |    |
 |    +-- Err --> describe --> ProbeFailure { url, error }
 |    |
 |    +-- Ok ---> Response
 |                 +-- url()     --> final_url
 |                 +-- status()  --> status_code
 |                 +-- headers() --> headers: HeaderMap
 |
 +-> read_body(response)
      |
      |   rhttprobe                        server
      |      | <-- body (chunk) ------------- |   1 MiB で打ち切る
      |      | <-- body (chunk) ------------- |   途中で切れても読めた分を使う
      |
      +--> body: Vec<u8>
```

TLS の接続は、URL が `https` の場合だけ行う。プロキシを使う場合は、プロキシを経由する。

### 2.2 解析

ここから先は通信を行わない。

```
headers: HeaderMap                body: Vec<u8>
 |                                 |
 +-> header_text                   |
 |    +-- SERVER         --> server
 |    +-- CONTENT_TYPE   --> content_type
 |    +-- CONTENT_LENGTH --> content_length (なければ body.len())
 |                                 |
 |              content_type --+   |
 |                             v   v
 |                        charset::decode
 |                         +-> charset_from_header   1. Content-Type の charset
 |                         +-> charset_from_meta     2. 本文の先頭の meta 要素
 |                         +-- UTF_8                 3. どちらもない場合
 |                             |
 |                             v
 |                        text: String (UTF-8)
 |                             |
 |                             +-> title::extract --> title
 |                             |    +-> decode_entities   文字参照を文字に戻す
 |                             |
 v                             v
tech::RuleSet::detect(headers, text) --> tech
 +-> matches                  ルールごとに正規表現で判定
      +-- Matcher::Header       指定したヘッダの値を調べる
      +-- Matcher::Body         text 全体を調べる
```

得られた値を `ProbeResult` にまとめて返す。
