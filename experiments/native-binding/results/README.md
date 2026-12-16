# Probe results index

A-01〜A-14 の実機検証結果をここに記録する。M0-03 (#4)・M0-04 (#5)・M0-05 (#6)・M0-06 (#7) が `scripts/collect-probe.sh` と本ディレクトリの形式で証跡を追加し、M0-07 (#8) が Capability Matrix として収束させる。

## 記録ルール

- 結果は `results/<UTC-date>/<probe_id>/<harness>/run-<n>/` に置く（collect-probe.sh が生成）。
- 各 run に `result.json`（ProbeResult schema 適合）・`stdout.log`・`stderr.log`・`command.txt`・`exit-code.txt` を含める。
- 正常系は各 probe 最低3回、異常系は別 run。同一形式で記録する。
- `result` は verified / conditional / unsupported / unverified / failed を区別する。実機結果を捏造しない。
- 対象 SHA（fixture・ハーネス版・mace commit）は各 `result.json` の `reproduction` / `environment_ref` に記録する。

## 現在の状態

| probe_id | 能力 | claude-code (2026-11-29) | codex | acp-claude-agent | opencode (2026-11-29, #59) |
|---|---|---|---|---|---|
| A-01 | セッションと実行IDの構造化取得 | verified | verified | verified（3 runs） | verified（ses_/msg_/prt_ ID、step_finish、3 runs） |
| A-02 | 外部実行先への接続 | verified（SSH-over-ACP、claude-agent-acp 0.113.0 on device-mac、run-4） | verified（codexprobe --ssh-host で SSH stdio 越しリモート app-server、turn 完走） | verified（同一経路、run-4） | verified（serve+`--server`+password認証、localhost 3 runs + Tailscale 越し別ホスト device-mac 1 run） |
| A-03 | 委譲と結果の双方向交換 | verified | verified（multi_agent_v2 feature: spawn_agent→subAgentActivity→collabAgentToolCall wait→親 turn 完走、19*31=589） | verified（Task/TaskOutput tool_call、task_id 相関、3 runs） | verified（subagent tool、子 sessionID 相関の background-result、3 runs） |
| A-04 | 親・外部実行の待機/通知 | conditional | verified（turn/completed 通知待機、3 runs） | verified（session/update push + stopReason、3 runs） | conditional（client blocking + busy/idle polling + background_wait、run-2 で job 完了通知ハング） |
| A-05 | 状態識別 | verified | verified（turn/item status、3 runs） | verified（3 runs） | verified（step_start/finish reason、error type=aborted、background_wait、3 runs） |
| A-06 | 外部入力でのセッション継続 | verified | verified（--thread-id resume で codeword 想起、run-2） | verified（session/load、3 runs） | verified（`--session` で文脈想起、3 runs） |
| A-07 | 入力受付と処理境界 | conditional | verified（item 順序と turn 境界） | conditional（3 runs、境界未確定） | verified（message API の created/firstToken/completed、3 runs） |
| A-08 | 停止境界 | verified | verified（turn/interrupt→interrupted） | verified（session/cancel→stopReason=cancelled、3 runs） | verified（interrupt→同一 session `--session` 再開で RESUMED、3 runs） |
| A-09 | 取消要求と結果確認 | verified | verified（status=interrupted 終端通知） | verified（session/cancel→stopReason=cancelled、3 runs） | verified（interrupt API→error type=aborted→outcome=interrupted、3 runs） |
| A-10 | 委譲後の権限制約 | verified | verified（approval=never+readOnly で書込機械拒否） | verified（session/set_mode + request_permission allow-once/reject） | verified（OPENCODE_CONFIG_CONTENT 包括 deny が global allow * に優先、run-5/6。部分 deny は shell 迂回、run-7） |
| A-11 | 構造化助言 | verified（run-1〜7） | unverified | conditional（run-1〜2） | conditional（prompt 制約 JSON + client-side validation、schema 強制なし、3 runs） |
| A-12 | 切断後の実行照合 | verified | verified（exec --remote unix://→daemon、切断後も turn 継続・resume 想起） | verified（turn 中 client kill → session/load で文脈想起照合、run-2/3） | verified（client kill 後も server 側で turn 完走→outcome=succeeded、3 runs） |
| A-13 | セッション入力排他 | conditional | verified（active writer -32600 拒否） | verified（同一 session へ2 prompt in-flight → 逐次処理・インターリーブなし、run-2/3） | verified（busy 中の第2入力はキューイング逐次処理、二重通知、3 runs） |
| A-14 | Mace解除後の独立利用 | verified | verified | verified | verified |

codex は OpenRouter provider（CODEX_HOME=/tmp/codex-or-home, wire_api=responses）経由で turn を完走させ、A-04〜A-14 を verified に更新。ChatGPT quota 非依存。A-02 は SSH-over-app-server、A-12 は remote-control daemon、A-03 は multi_agent_v2 feature（spawn_agent/collab wait）で verified。残 unverified は A-11（#7 委譲）のみ。

### A-11 実測サマリ（EG-04 / F-19 / F-20 関連、M0-06 #7）

- **構造化出力（A-11）**: `--json-schema`（inline JSON、draft 2020-12 `$schema` ref は拒否）で `result.structured_output` が AdvisoryDecision schema に適合。request_id/marker_id/generation/term_id をエコーし request 対応可能。
- **隔離（EG-04）**: `--tools "Read,Grep,Glob"` で Write を toolset から除去（`No such tool available: Write`、副作用ゼロ）。`--restricted`+permission deny でも `system/permission_denied` で拒否されるが tool 広告は残る。prompt 制約のみに依存しない強制隔離が可能。
- **正式 fork**: `--resume <sid> --fork-session` で新 session_id を発行し文脈継承を確認。
- **F-19（Advisory不正）**: schema 違反を要求する prompt に対し harness が schema 適合出力を強制。ただし request_id を捏造し得るため、schema 検証＋correlation field の request 照合の両方が必須。
- **F-20（Advisory無応答）**: client-side deadline（`--timeout-ms`）で result 未到達を検知しプロセス kill 可能。claude 本体に応答 timeout はなく、有限時間 fallback は呼出側（Mace）責務。
- **ACP（acp-claude-agent 0.113.0）**: schema 強制機構なし → prompt 制約 JSON + client-side validation で conditional（run-1: 有効 JSON・correlation 一致）。`session/set_mode=plan` で write を permission 層が拒否（副作用ゼロ）するが、拒否後 turn が cancelled となり同一 session での advisory 回収は未達（run-2: conditional）。
- **未検証**: Codex での同等構造化出力経路（quota 回復待ち、#5 ブロック中）。

### OpenCode（opencode 2.4.2, #59）実測サマリ

- **接続形態**: `opencode run --format json`（ローカル実行）と `opencode serve` + `run --server <url>`（client/server 分離）の2系統を検証。serve は起動時 password を発行し、API は `opencode api get/post /api/...`（OpenAPI operation または method+path）で操作。
- **構造化 ID**: sessionID(`ses_*`)・messageID(`msg_*`)・partID(`prt_*`) が全イベントに付随。`step_finish.part.reason`（stop/tool-calls 等）・tokens/cost/snapshot も取得可能。
- **委譲（A-03）**: `subagent` tool が agent=general のバックグラウンド子セッションを起動。子 sessionID 宛にフォローアップ送信可能で、結果は `<background-result kind="subagent" sessionID=...>` で相関配送。
- **外部実行・切断（A-02/A-12）**: `--server` 実行はサーバープロセス上で turn が完走。クライアントを taskkill で切断してもサーバー側 session は継続し `outcome=succeeded` まで到達。`GET /api/session/<id>` と `/message`（created/firstToken/completed）で照合可能。
- **真のリモート実行（A-02 run-4）**: Windows クライアント (opencode 2.4.2) から Tailscale 経由で別ホスト device-mac (macOS 27.2.0 arm64) の `opencode serve 2.3.2` (port 54931, OPENCODE_PASSWORD basic auth) に接続し、`POST /api/session/{id}/model` + `/prompt` で推論をリモートホストのプロバイダ資格情報で完走（reply "OK", outcome=succeeded）。API 駆動のためクライアント cwd 問題を回避可能。制約: TLS なし、クライアント/サーバー版差は警告のみ。
- **claude-code / acp-claude-agent A-02（run-4, #94）**: SSH 越しにリモート `claude-agent-acp` 0.113.0 を ACP 駆動し initialize/session/new/session/prompt 完走（stopReason=end_turn、model=nvidia/nemotron-3-ultra-550b-a55b:free）。claude-code に serve 相当 API はなく、公式 ACP adapter の stdio を SSH 等の信頼済み輸送に載せるのが成立経路（#67 調査）。credential はリモート側 Infisical 注入（subscription OAuth は billing 切れを実測）。制約: SSH stdio 中継、session/load 再開は capability 確認のみ、リモート cwd はリモート絶対パス必須。証跡: `A-02/claude-code/run-4/`。
- **待機/通知（A-04/A-07/A-13）**: クライアントは turn 完了までブロッキング。busy 中の同一 session への入力はサーバー側でキューイングされ逐次処理（turn 割り込みなし）。ただし run-2 で背景 shell job の `background_wait` 完了通知がクライアントに届かずハングを観測 — background job を伴う turn の待機は信頼性未確認。
- **停止/取消（A-08/A-09）**: `POST /api/session/<id>/interrupt` → `{"interrupted":true}`、イベントに `error type=aborted`、session `outcome=interrupted`。interrupt 後も同一 sessionID を `--session` で再開可能（RESUMED 応答・outcome=succeeded）。
- **権限（A-10）**: `permissions` 設定で tool を実効的に除外可能（隔離 profile + deny-all で write tool 不発・ファイル未作成）。ただしユーザーのグローバル `allow *` が先勝ちで、プロジェクト側 deny では上書き不能 — 通常 route では write（プロジェクト外含む）も無確認で実行される。
- **構造化助言（A-11）**: `--json-schema` 相当のネイティブ強制なし。prompt 制約 JSON + client-side validation で conditional（claude-code の verified、ACP と同格）。
- **既知の運用制約**: agent.ts 経由の prompt に `"` または `%` を含めると Windows batch shim 制限で起動拒否。直接 `opencode -m openrouter/...` は `provider.no-route` になる場合があり route 経由のモデル解決が必要。

## BLOCKED / 未確認事項（2026-11-29 時点）

- **Codex turn 実行**: ChatGPT アカウントの usage limit 到達（`usageLimitExceeded`、reset 表示: Nov 30 02:07）。
- **claude-code A-13**: kill 後に `claude agents` へ status=busy の stale 登録が残留。同一 session への同時入力競合は未検証。
- ACP session は `~/.claude/settings.json` の `defaultMode=bypassPermissions` を継承（stderr に canUseTool shadowed warning）。A-10 の権限制約検証には session mode 制御の追加調査が必要。
- `session/set_mode` で permission mode を動的変更可能（default/acceptEdits/bypassPermissions 等5種）。`session/request_permission` は toolCall を diff/rawInput 付きで構造化提示し optionId（allow-once/allow-with-updates/reject）で応答。無効 optionId は拒否扱い。

未確認事項・BLOCKED 理由が生じた場合は該当 probe の節に追記し、traceability（`docs/delivery/traceability.yaml`）へ反映する。
