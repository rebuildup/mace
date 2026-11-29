# Native Binding 実測（M0）

Technical Design v1.0 Final §5–6, §20, §23 に基づく、Native Binding の実機検証（Experiment A / M0 evidence gate）の足場である。M0-03〜M0-06 がここで定義した形式に従って ProbeResult と環境記録を収集し、M0-07 (#8) が証跡を収束させる。

## 構成

| パス | 内容 |
|---|---|
| `probe-catalog.json` | A-01〜A-14 の probe 定義（能力・重要度・必要反復） |
| `schema/probe-result.schema.json` | ProbeResult の JSON Schema（人間向け契約記述） |
| `schema/environment-record.schema.json` | 実行環境記録の JSON Schema |
| `fixture/` | ハーネスが操作する独立した小規模 fixture（本リポジトリの commit SHA で版を固定） |
| `scripts/collect-probe.sh` | probe 実行ログの収集・秘密除去・結果スケルトン生成 |
| `scripts/probecheck` 相当 | `cargo run -p mace-dev --bin probecheck -- <file>` で ProbeResult / 環境記録を機械検証 |
| `environments/` | 環境記録の実ファイル置き場（`*.example.json` は雛形） |
| `examples/` | schema 検証用の valid / invalid 例 |
| `results/` | probe 実行ごとの証跡（`results/<date>/<probe_id>/<harness>/run-<n>/`） |

## ProbeResult

設計 §6 の `ProbeResult {probe_id,harness,harness_version,environment_ref,capability,result,observations,evidence_refs,reproduction,limitations}` を JSON で記録する。`result` は次を区別する。

- `verified`: 期待動作を実機で確認
- `conditional`: 条件付きで成立（条件を `limitations` / `observations` に明記）
- `unsupported`: 当該ハーネス・版では非対応と確認
- `unverified`: 未検証・部分的観測のみ
- `failed`: probe 実行自体が失敗

`verified` / `conditional` / `unsupported` / `failed` は `evidence_refs` に一次ログを必須とする。`unverified` も試行ログを残す。実機結果を捏造しない。未実施の probe は結果ファイルを作らず、catalog 上 `unverified` のままとする。

## 収集手順

1. `environments/` に環境記録を1つ作成する（`examples/environment.example.json` を複写し、OS・arch・harness 版・モデル・権限モード・機能フラグ・認証方式を記入。秘密値は書かない）。
2. `scripts/collect-probe.sh` で probe コマンドを実行する。正常系は各 probe 3 回以上、異常系（権限拒否・競合・切断等）は別 run として同じ形式で記録する。
3. 生成された `result.json` を編集し、`result`・`observations`・`evidence_refs`・`limitations` を実測に基づき記入する。
4. `cargo run -p mace-dev --bin probecheck -- <result.json>` で schema 適合を確認する。
5. 証跡を commit する前に `scripts/redact-file.sh` で秘密パターンを除去・確認する（collect-probe.sh は収集時に自動適用する）。

## 秘密除去ルール

- ログ・証跡に API キー・トークン・秘密鍵・パスワード・認証ヘッダを含めない。`collect-probe.sh` は既知パターン（`ghp_`/`gho_`/`github_pat_`/`sk-`/`AKIA`/`Bearer`/`PRIVATE KEY` 等）を `[REDACTED]` に置換するが、これだけに依存しない。
- 環境記録の `auth_method` には方式名（例: `oauth-device-flow`, `api-key-env:ANTHROPIC_API_KEY`）のみを書き、値は書かない。
- commit 前に差分を目視確認する。除去漏れが疑われる場合は当該ファイルを削除し再収集する。

## fixture

`fixture/` はハーネスの通常操作（ファイル読み書き・コマンド実行・待機/再開・取消）を安全に試すための独立した小規模題材である。fixture の版は mace リポジトリの commit SHA で固定し、結果ファイルの `reproduction` に fixture パスと SHA を記録する。fixture 自体を製品コードから参照しない。
