# Traceability

`traceability.yaml` は JSON-compatible YAML 1.2 として管理する。初期設計commitに対応する要求、契約、検証ID、GitHub Issueと依存関係の投影である。Issue本文の受入条件や技術設計を上書きしない。

- `work_units`: 作業単位→Issue番号、担当範囲、依存、計画状態。
- `coverage`: FR/NFR/INV/F/AC/A/EG→担当work unit/Issue→検証ID→status/evidence。
- `NOT RUN` は未実施。PASSには対象SHA、実行環境・手順・期待/実測・証跡を要求する。
- Planning modeでは欠損・未知ID・参照先欠落・循環・未割当を拒否する。Qualification modeは必須NOT RUN/FAIL/BLOCKED・根拠なしPASS・候補と異なるSHAを拒否する。
- GitHubネイティブIssue依存metadata（blocked_by）は OPS-01 (#43) で `depends_on` に基づき登録・readback済み（ADR-0004）。`depends_on_work_units` のみの依存は本ファイルがSoT。`depends_on` は実装依存、`acceptance_depends_on` は受入・正式認定依存を表す（ADR-0011）。

## 機械検証（#44 / M0-02b）

`src/bin/tracecheck.rs` が validator。`docs/delivery/traceability.yaml` を JSON として読み、次を検査する。

- coverage の ID 集合が正本の全 ID（FR-01〜15, NFR-01〜08, INV-01〜15, F-01〜27, AC-01〜15, A-01〜14, EG-01〜09）と一致し、未知ID・欠落がない
- work unit の Issue 番号の一意性・正の整数性、`depends_on` / `acceptance_depends_on`（Issue番号）と `depends_on_work_units`（work unit名）の参照解決、依存 DAG の非循環
- coverage ↔ work unit の双方向整合（coverage.work_units が存在し design_ids に当該IDを含み、coverage.issues が work unit の Issue と一致）
- `test_ids` が coverage キーを参照すること、`status` が `NOT RUN / PASS / FAIL / BLOCKED` のいずれか
- PASS に `evidence_refs` または構造化 `evidence` があること（全 mode で根拠なし PASS を拒否）

### 実行方法

```sh
# planning mode（CI と同じ。NOT RUN を許容し構造を検査）
mise run traceability
# または
cargo run -p mace-dev --bin tracecheck -- --mode planning docs/delivery/traceability.yaml

# Issue の実在を GitHub API で追加確認（gh 認証が必要、任意）
cargo run -p mace-dev --bin tracecheck -- --mode planning --github-repo rebuildup/mace docs/delivery/traceability.yaml

# qualification mode（RC 用。全 coverage が candidate SHA の証跡付き PASS を要求）
cargo run -p mace-dev --bin tracecheck -- --mode qualification --candidate-sha <sha> docs/delivery/traceability.yaml
```

CI（`.github/workflows/ci.yml` の `traceability` job）が pull_request / push(main) で planning mode を実行する。qualification mode の証跡収束は M3-01 (#35) / M3-07 (#42) の範囲。

### 構造化 evidence の形式

qualification mode で PASS を認めるには、coverage entry に `evidence` 配列を置き、各要素に次を必須とする（Technical Design §25 の証跡項目に対応）。

```json
{
  "ref": "証跡への参照",
  "sha": "対象 candidate SHA（qualification mode で --candidate-sha と一致必須）",
  "environment": "実行環境の記述",
  "procedure": "実行手順",
  "expected": "期待結果",
  "actual": "実測結果",
  "artifacts": ["log/artifact への参照"]
}
```

`unknowns` は任意フィールドとして追加できる。
