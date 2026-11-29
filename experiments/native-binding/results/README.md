# Probe results index

A-01〜A-14 の実機検証結果をここに記録する。M0-03 (#4)・M0-04 (#5)・M0-05 (#6)・M0-06 (#7) が `scripts/collect-probe.sh` と本ディレクトリの形式で証跡を追加し、M0-07 (#8) が Capability Matrix として収束させる。

## 記録ルール

- 結果は `results/<UTC-date>/<probe_id>/<harness>/run-<n>/` に置く（collect-probe.sh が生成）。
- 各 run に `result.json`（ProbeResult schema 適合）・`stdout.log`・`stderr.log`・`command.txt`・`exit-code.txt` を含める。
- 正常系は各 probe 最低3回、異常系は別 run。同一形式で記録する。
- `result` は verified / conditional / unsupported / unverified / failed を区別する。実機結果を捏造しない。
- 対象 SHA（fixture・ハーネス版・mace commit）は各 `result.json` の `reproduction` / `environment_ref` に記録する。

## 現在の状態

| probe_id | 能力 | claude-code (2026-11-29) | codex | acp-claude-agent |
|---|---|---|---|---|
| A-01 | セッションと実行IDの構造化取得 | verified | verified | verified（3 runs） |
| A-02 | 外部実行先への接続 | conditional | unverified | unverified |
| A-03 | 委譲と結果の双方向交換 | verified | unverified | conditional（Agent tool async subagent、1 run） |
| A-04 | 親・外部実行の待機/通知 | conditional | conditional | verified（session/update push + stopReason、3 runs） |
| A-05 | 状態識別 | verified | conditional | verified（3 runs） |
| A-06 | 外部入力でのセッション継続 | verified | unverified | conditional（session/load 1 run） |
| A-07 | 入力受付と処理境界 | conditional | unverified | conditional（3 runs、境界未確定） |
| A-08 | 停止境界 | verified | unverified | conditional（session/cancel 1 run、stopReason=cancelled） |
| A-09 | 取消要求と結果確認 | verified | unverified | conditional（同上） |
| A-10 | 委譲後の権限制約 | verified | unverified | verified（session/set_mode + request_permission allow-once/reject） |
| A-11 | 構造化助言 | unverified（M0-06 #7） | unverified | unverified（M0-06 #7 へ委譲） |
| A-12 | 切断後の実行照合 | verified | unverified | conditional（session/load 再開確認、turn中切断は未実施） |
| A-13 | セッション入力排他 | conditional | unverified | unverified（promptQueueing=true の示唆のみ） |
| A-14 | Mace解除後の独立利用 | verified | unverified | verified |

codex の verified/conditional は branch `5`（PR #49）の `results/2026-11-29/` を参照。Codex turn は usage limit で失敗中のため残 probe は quota 回復後に継続。

## BLOCKED / 未確認事項（2026-11-29 時点）

- **Codex turn 実行**: ChatGPT アカウントの usage limit 到達（`usageLimitExceeded`、reset 表示: Nov 30 02:07）。
- **Claude Code A-02**: `--cloud` は非対話実行を拒否、`--remote-control` はチャネル確立未確認。真の外部実行接続は claude.ai OAuth が必要で provider route では未検証。
- **claude-code A-13**: kill 後に `claude agents` へ status=busy の stale 登録が残留。同一 session への同時入力競合は未検証。
- ACP session は `~/.claude/settings.json` の `defaultMode=bypassPermissions` を継承（stderr に canUseTool shadowed warning）。A-10 の権限制約検証には session mode 制御の追加調査が必要。
- `session/set_mode` で permission mode を動的変更可能（default/acceptEdits/bypassPermissions 等5種）。`session/request_permission` は toolCall を diff/rawInput 付きで構造化提示し optionId（allow-once/allow-with-updates/reject）で応答。無効 optionId は拒否扱い。

未確認事項・BLOCKED 理由が生じた場合は該当 probe の節に追記し、traceability（`docs/delivery/traceability.yaml`）へ反映する。
