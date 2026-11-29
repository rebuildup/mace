# Probe results index

A-01〜A-14 の実機検証結果をここに記録する。M0-03 (#4)・M0-04 (#5)・M0-05 (#6)・M0-06 (#7) が `scripts/collect-probe.sh` と本ディレクトリの形式で証跡を追加し、M0-07 (#8) が Capability Matrix として収束させる。

## 記録ルール

- 結果は `results/<UTC-date>/<probe_id>/<harness>/run-<n>/` に置く（collect-probe.sh が生成）。
- 各 run に `result.json`（ProbeResult schema 適合）・`stdout.log`・`stderr.log`・`command.txt`・`exit-code.txt` を含める。
- 正常系は各 probe 最低3回、異常系は別 run。同一形式で記録する。
- `result` は verified / conditional / unsupported / unverified / failed を区別する。実機結果を捏造しない。
- 対象 SHA（fixture・ハーネス版・mace commit）は各 `result.json` の `reproduction` / `environment_ref` に記録する。

## 現在の状態

| probe_id | 能力 | claude-code (2026-11-29) | codex | acp |
|---|---|---|---|---|
| A-01 | セッションと実行IDの構造化取得 | verified | verified | unverified |
| A-02 | 外部実行先への接続 | conditional | unverified | unverified |
| A-03 | 委譲と結果の双方向交換 | verified | unverified | unverified |
| A-04 | 親・外部実行の待機/通知 | conditional | conditional | unverified |
| A-05 | 状態識別 | verified | conditional | unverified |
| A-06 | 外部入力でのセッション継続 | verified | unverified | unverified |
| A-07 | 入力受付と処理境界 | conditional | unverified | unverified |
| A-08 | 停止境界 | verified | unverified | unverified |
| A-09 | 取消要求と結果確認 | verified | unverified | unverified |
| A-10 | 委譲後の権限制約 | verified | unverified | unverified |
| A-11 | 構造化助言 | unverified（M0-06 #7） | unverified | unverified |
| A-12 | 切断後の実行照合 | verified | unverified | unverified |
| A-13 | セッション入力排他 | conditional | unverified | unverified |
| A-14 | Mace解除後の独立利用 | verified | unverified | unverified |

codex の verified/conditional は branch `5`（PR #49）の `results/2026-11-29/` を参照。Codex turn は usage limit で失敗中のため残 probe は quota 回復後に継続。

## BLOCKED / 未確認事項（2026-11-29 時点）

- **Codex turn 実行**: ChatGPT アカウントの usage limit 到達（`usageLimitExceeded`、reset 表示: Nov 30 02:07）。
- **ACP (#6/M0-05)**: `@agentclientprotocol/claude-agent-acp` の導入を進行中。
- **Claude Code A-02**: `--cloud` は非対話実行を拒否、`--remote-control` はチャネル確立未確認。真の外部実行接続は claude.ai OAuth が必要で provider route では未検証。
- **claude-code A-13**: kill 後に `claude agents` へ status=busy の stale 登録が残留。同一 session への同時入力競合は未検証。

未確認事項・BLOCKED 理由が生じた場合は該当 probe の節に追記し、traceability（`docs/delivery/traceability.yaml`）へ反映する。
