# Probe results index

A-01〜A-14 の実機検証結果をここに記録する。現時点で実機結果は存在しない（全 probe `unverified` / NOT RUN）。M0-03 (#4)・M0-04 (#5)・M0-05 (#6)・M0-06 (#7) が `scripts/collect-probe.sh` と本ディレクトリの形式で証跡を追加し、M0-07 (#8) が Capability Matrix として収束させる。

## 記録ルール

- 結果は `results/<UTC-date>/<probe_id>/<harness>/run-<n>/` に置く（collect-probe.sh が生成）。
- 各 run に `result.json`（ProbeResult schema 適合）・`stdout.log`・`stderr.log`・`command.txt`・`exit-code.txt` を含める。
- 正常系は各 probe 最低3回、異常系は別 run。同一形式で記録する。
- `result` は verified / conditional / unsupported / unverified / failed を区別する。実機結果を捏造しない。
- 対象 SHA（fixture・ハーネス版・mace commit）は各 `result.json` の `reproduction` / `environment_ref` に記録する。

## 現在の状態

| probe_id | 能力 | 状態 |
|---|---|---|
| A-01〜A-14 | `probe-catalog.json` 参照 | unverified（実機未実施） |

未確認事項・BLOCKED 理由が生じた場合は該当 probe の節に追記し、traceability（`docs/delivery/traceability.yaml`）へ反映する。
