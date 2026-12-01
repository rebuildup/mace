# Dogfooding 手順（v0.0.1）

Mace を実ハーネスのネイティブプラグインとして導入し、`mace authority serve`
（Mace Runtime）へ接続して協調状態を読み書きする手順。ACP/MCP 経由ではなく、
各ハーネス固有の plugin 仕様（ADR-0008）を使う。

## 前提

- `mace` CLI が PATH 上にある（`cargo install --path crates/mace-cli`、
  crates.io 公開後は `cargo install mace-cli`）
- 対象ハーネス CLI（`claude` / `codex` / `opencode`）が導入済み

## 1. Runtime 起動

```sh
mace authority serve --db .mace/authority.db --endpoint .mace/authority.json
```

endpoint ファイル（`{port, pid, protocol_version, host_version}`）が書き出され、
以降の `mace` コマンドと hook はこれを既定で読む。`MACE_ENDPOINT` で明示指定も可。

## 2. プラグイン導入

```sh
mace plugin pack --harness all --out /tmp/mace-plugins   # bundle 生成（検査用）
mace plugin install --harness claude-code   # claude plugin marketplace add + install
mace plugin install --harness codex         # codex plugin marketplace add + add
mace plugin install --harness opencode      # ~/.config/opencode/plugins/mace.ts 配置
mace plugin doctor                          # 各ハーネスの導入状態を検査
mace plugin list                            # 導入済み plugin の確認
mace plugin remove --harness <name>         # 解除（mace 管理ファイルのみ削除）
```

- claude-code / codex: `mace` CLI が embed した `.claude-plugin` marketplace
  bundle を各ハーネスのネイティブ plugin 機構で導入する。
- opencode: `@opencode/plugin` 製の `mace.ts`（`mace_status` / `mace_send` /
  `mace_await` / `mace_complete` tool + session context hook）を user plugins
  ディレクトリへ配置する。
- claude-code: bundle 同梱の `.mcp.json` により `mace mcp`（stdio MCP server）
  が MCP tools として登録される。codex は `~/.codex/config.toml` の
  `[mcp_servers.mace]` に `command = "mace"`, `args = ["mcp"]` を手動追加する
  （plugin 同梱の自動導入経路は未実装）。MCP server は `MACE_ENDPOINT` /
  `MACE_STATE_DIR` / `.mace/authority.json` / `~/.local/share/mace/` の順で
  endpoint を解決し、connect 失敗時は後続候補へ failover する（#174）。

## 3. hook の動作

| hook | 内容 |
| --- | --- |
| `SessionStart` | marker 集計（active/unowned/other）を `additionalContext` として注入 |
| `UserPromptSubmit` | プロンプトが協調関連語を含む場合のみ同様に注入 |
| `Stop` | ターン終了時に marker 集計を stderr へ報告 |

hook は `mace hook <name>` として実装され、authority 未到達時も exit 0 で
空出力を返す（fail-safe。ハーネスをブロックしない）。

## 4. 最小協調ループ（dogfooding）

plugin ロード済みのハーネスセッション内で、エージェントは自分の shell/Bash
tool から `mace` CLI を実行できる。opencode は plugin tools、claude-code は
MCP tools（`mace mcp`）が native 経路として使える（v0.0.1 時点では CLI が
唯一の「書き込み」経路だった）。

```sh
mace marker create --policy <policy> --anchor '<json>'   # marker 作成
mace marker list                                          # 一覧
mace participant register <file.json>                     # participant 登録
mace delivery submit ...                                  # mailbox 配送
```

### 外部イベント起点の wake（`mace watch`, #216）

binding 側に常駐 watcher を置き、delivery 到着（= 外部イベントによる待機解除）を
検出したら宣言済み native session へ wake command を dispatch する。モデルの
自発的 tool 呼出や operator の手動 resume に依存しない経路。

```sh
mace watch \
  --bind <participant_id>:<namespace>:<session_ref> \
  --wake-command 'opencode run --session {session_ref} "delivery {delivery_id} arrived"' \
  --await-timeout-ms 30000
```

- `--bind` は繰返し指定可。wake 対象の participant→session 対応は deployment 宣言。
- `--auto-bind <participant_id>`（繰返し、#234）を使うと、起動時に authority の
  `admin.session.find`（`mace session find --participant <id>` でも確認可）で
  その participant の active session binding を自動解決し watch 対象に加える。
  released 済み binding は対象外。`--bind` と併用可。
- `session.find` は `session_bindings.participant_id`（`mace session bind
  --participant <id>` で記録、#240）または executions join で解決する。
  executions 行が未作成の段階では `--participant` 付きで bind すること。
- `--wake-command` の placeholder: `{participant_id}` `{session_namespace}`
  `{session_ref}` `{delivery_id}` `{marker_id}` `{payload_ref}` `{mode}`。
  harness 固有の resume/notify コマンドは deployment が指定する。
- wake 済み delivery は `delivery.await` の `exclude_delivery_ids` で除外され、
  未消費でも再接続 churn や後続 delivery の遮断（shadowing）が起きない。
- wake command が受理されたと判定した時点（短い launch window 内に exit 0、
  または window 経過後も実行中）で `delivery.transition native_accepted` を
  binding 側から報告し、delivery を `delivered` に進める（#251）。actor は
  `mace-watch:<session_namespace>:<session_ref>`。
- wake command の exit status は stderr に記録するが delivery state は変更
  しない。結果返却・失敗は resumed session / plugin の `delivery.complete`
  等に委ねる。launch window 内の即時 non-zero exit は dispatch 失敗として
  `host_accepted` に残す。
- await 失敗時は 5s backoff で再試行、spawn 失敗は stderr 記録して継続。
- `--once` で単一 await サイクルのみ実行（smoke 用）。

## 5. 検証済み証跡（2026-11-29, Windows）

- claude-code: `claude plugin list` に `mace@mace`。`--debug` ログで
  SessionStart/UserPromptSubmit/Stop の3 hook が status 0、
  `additionalContext` に実 authority の marker 集計が注入されたことを確認。
  セッション内エージェントが Bash tool 経由で `mace marker list`（→ 1件）と
  `mace marker create`（→ 新規 id 発行、authority 側で永続化）を実行。
- codex: `codex plugin marketplace add` + `plugin add` 成功。
  `codex exec` で `hook: SessionStart` / `Completed` を確認
  （モデル quota 切れのため turn 自体は未検証）。
- opencode: `~/.config/opencode/plugins/mace.ts` 配置後、opencode ログで
  plugin ロード成功（エラーなし）。`tools.mace_status()` がエージェントから
  呼び出されることを確認（tool 登録済み）。
- mace watch（#216, 2026-12-01）: 実 authority + `delivery send` 2件で wake
  command dispatch を確認。`exclude_delivery_ids` 導入後は個別 wake・
  long-poll 維持・TIME_WAIT 収束を再確認。
- mace watch --auto-bind（#234/#240, 2026-12-01）: `session bind --participant`
  → `session find` → auto-bind 解決 → `delivery send` で、実 opencode session
  （`ses_dd84…`）への `opencode run --session` resume dispatch とモデル応答
  （delivery id を含む ack）を確認。モデル自発的 tool 呼出・operator resume
  なし。詳細は Issue #110 のコメント参照。
- 同経路の全 loop（#110, 2026-12-01）: wake された opencode session が
  `delivery transition --event native_accepted` → `delivery complete` を
  自律実行し、delivery `807bf7f6…` が `host_accepted` → `delivered` →
  `consumed` まで人手なしで収束することを確認（wake exit=0）。

## 6. 既知の制約

- hook は context 注入のみ。marker 取得・転送などの協調操作は CLI 経由。
- opencode plugin の `mace_status` は読み取り専用。
- codex hook の context 注入形式は install 時の互換フィールドに依存
  （未対応フィールドはハーネス側で無視される）。
- authority は loopback TCP のみ。リモートハーネスからの直接接続は v0.0.1 範囲外。

## 7. v0.0.2 dogfooding 記録（2026-11-30, Windows, release-0-0-2 head）

- **導入**: `cargo install --path crates/mace-cli --debug --force` で
  `mace 0.0.1`（workspace version）を `~/.local/share/mise/cargo/bin` に導入。
  crates.io 公開は release tag 時の `release.yml` が担当（未公開）。
- **配布契約 smoke**: `cargo package --list` 全 5 crate OK、
  `cargo publish -p mace-core --dry-run` 成功（依存 crate は公開順序依存のため
  dry-run は leaf のみ実施）。`mace plugin pack --harness all` が
  claude-code/codex marketplace bundle + opencode `mace.ts` を生成、
  `mace plugin doctor` が 3 harness 全て installed を報告。
- **実利用**: XH-06/XH-07（`experiments/native-binding/results/2026-11-30/`）で
  実 git repo を anchor に pin した marker 上、claude-code→opencode の
  実タスク委譲（fib/multiply 実装・pytest・commit）→ consumed →
  native_reply `reply_to` 相関 → session bind → resume 想起 → term 境界
  transfer → generation fencing を実施。XH-07 は**部分実証**として扱う:
  sender 側 worker が `native_accepted` を自己報告し、receiver 側 ack は
  旧 reply の誤選択で失敗、プロンプト誘導も含まれる。非誘導の一次証跡は
  XH-08（同一 harness）・XH-11/12（異種×非誘導×native tool）・
  XH-13/14（resume 非誘導、`results/2026-12-01/`）。
- **失敗と復旧の記録**: `admin.marker.create` が objective_anchor を破棄する
  バグを XH-06 run-1 で検出 → #134 で修正。reply delivery の complete は
  receiver 側 `native_accepted` 前提であり、sender 自己遷移が必要になる
  運用上の罠を XH-06/07 で確認。`plugin doctor` は harness 検出に十数秒
  要する（timeout ではない）。
- **未対応能力**: receiver 側の reply_to 自動照合・notify 選択精度、
  execution-scoped membership（M1+）、bearer execution の実体登録、
  transfer 判断の自動化。

## 8. v0.0.2 追補記録（2026-11-30, release-0-1-0 head）

- **reply_to 相関フィルタ（#144、PR #145）**: XH-07 で観測した receiver 側の
  reply 誤選択に対し、`delivery list` / `delivery await` に `--reply-to`
  フィルタを追加し、hook の delivery summary に `reply_to` を表示するように
  した。実機 smoke（Windows）で task+reply+無関係 delivery を同一 marker に
  置き、`--reply-to` が相関返信のみを返すこと、hook context に
  `reply_to=<task-id先頭8文字>` が出ることを確認。完全自動 ack は引き続き
  agent/CLI 経路の運用に委ねる。
- **Linux（WSL2 Ubuntu）smoke**: `cargo build -p mace-cli`（release-0-1-0
  head、workspace version 0.0.2）→ `mace doctor` healthy（endpoint/authority/
  sqlite/version ok）→ `marker create`/`marker list` 永続化を確認。
  claude/codex CLI は WSL PATH に非存在のため binding FAIL は環境要因
  （opencode は /mnt/c 経由で検出）。macOS 実機 smoke は未実施。

## 9. v0.0.2 追補記録（2026-12-01, release-0-1-0 head）

- **異種ハーネス非誘導協調（XH-11/XH-12）**:
  `experiments/native-binding/results/2026-12-01/`。codex（`codex exec`）
  ↔ opencode の非誘導 run で work order → binding ack → 実作業 →
  native_reply（reply_to 相関）→ consumed → sender 独立検証が完結。
  XH-12 は codex 側も `mace mcp` の MCP tools のみで実施（CLI ゼロ）。
- **codex で `mace mcp` を使うための運用条件**（XH-11/12 で判明）:
  - `codex exec` の default approval policy（never）では MCP tool call が
    `requires approval` で失敗する。`--approve-for-me` を付けると
    automatic review 経由で実行される。
  - codex が spawn する MCP server には呼出側の `MACE_ENDPOINT` /
    `MACE_STATE_DIR` が伝播しない（`shell_environment_policy` 既定）。
    endpoint は `<cwd>/.mace/authority.json` fallback で解決されるため、
    repo root に `.mace/authority.json` を置くか、`~/.codex/config.toml`
    の `[mcp_servers.mace.env]` で明示する。
  - **authority 再起動時の注意（XH-13 で判明 → #174 で解消）**:
    `authority serve` は ephemeral port を再割当するため、再起動で
    port が変わる。旧版では `.mace/authority.json` 等の endpoint copy
    が stale になり手動再同期が必要だった。現在は `serve` が
    endpoint を全 canonical 位置（`--endpoint` 指定先・
    `$MACE_STATE_DIR`・`<cwd>/.mace`・`~/.local/share/mace/`）へ
    publish し、client 側 RPC は connect 失敗時に他候補へ
    failover するため、再起動後も自動で追従する。
    `authority serve --port <PORT>`（#170）で固定 port を指定すれば
    さらに安定する。
- **`mace mcp` await-ack（#166 → #204 で identity gate 追加）**:
  `mace_await` が `host_accepted` を返した際に `native_accepted` を
  自動報告するが、#204 以降は **delivery の address が
  `MACE_PARTICIPANT_ID` で宣言した participant と一致する場合のみ**
  ack する（await の `participant_id` 引数は検索フィルタであり
  identity ではない。他参加者 inbox の await は read-only）。
  codex は呼出側 env を MCP server spawn へ伝播しないため、
  auto-ack を有効にするには `~/.codex/config.toml` の
  `[mcp_servers.mace.env]` に `MACE_PARTICIPANT_ID` を明示する
  （claude-code は `.mcp.json` の `env` で同様）。env 未設定の
  session は auto-ack せず、受信した delivery の ack は
  `mace_ack` tool（または CLI `mace delivery transition`）で
  明示報告する。
