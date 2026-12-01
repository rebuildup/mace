# XH-05: native session resume 連携の実機検証（#110）

2026-11-30 実施。XH-04 で消費された opencode worker session を
`admin.session.bind`/`get`（#128）で execution に紐付け、`opencode run
--session` で resume して文脈継続を確認した記録。

## 構成

- authority: XH-04 と同一（`/tmp/mace-xh04b/.mace/authority.json`、transfer 後 gen=2）
- session: `ses_dd54f5dc6ffeKsgswAChyny15s`（opencode 2.4.2, title `xh04-worker4`）
- execution: `22222222-0000-4000-8000-0000000000e2`（transfer 後の新 bearer）

## フローと証跡（`session-resume.log`）

1. `mace session bind --namespace opencode --session-ref <ses> --execution <EXEB>`
   → binding `84c87101-…` 発行（(namespace, session_ref) exclusivity index 配下）。
2. `mace session get --execution <EXEB>` → active binding を解決。
   delivery の `execution_id` → session_ref の resume 連鎖が wire 上で成立。
3. `opencode run --standalone --session <ses>` で resume probe を実行。
   モデルは「以前 mace_complete で submit した result_ref」を
   `reply:task:compute-fib10-xh04=55` と正確に想起 — session 文脈が継続。

## 判定

- **成立（conditional）**: `admin.session.bind/get` の wire 経路と、opencode の
  native `--session` resume が実機で連携することを確認。delivery→execution→
  session→resume の連鎖の各要素が個別に実測済み。
- **未検証**: delivery 実行時に execution_id が participant の正しい execution
  を指す運用（現状 `delivery send` の execution_id は送信者任意指定/自動生成）。
  execution-scoped membership 強制と合わせて M1+ で本格化する範囲。
- claude-code / codex / ACP の resume 経路（session/load 等）は未実施。

## 参照

- Issue: #110（native delivery loop 残スコープ）、#98 Stage-2
- 実装: #128（`admin.session.bind/get` + `mace session` CLI）
- 前段: `../2026-11-30/XH-04/`（transfer 後 bearer に bind）
