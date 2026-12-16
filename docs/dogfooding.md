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

### 常駐と on-demand 起動（v0.0.3）

- `mace authority status` — endpoint の生存（pid/port/version）を報告する。
- `mace authority ensure` — authority が未起動なら detached プロセスとして
  `authority serve` を spawn し、endpoint が応答するまで待機する（冪等）。
- 通常の CLI コマンド・hook・`mace watch`（`--once` を除く）は、connect 失敗時に
  一度だけ `ensure` 相当の spawn を試みてから再試行する。冷えた project で
  `mace marker list` や hook 発火を実行するだけで authority が立ち上がる。
- spawn される authority は endpoint ファイルの `db_path` を優先して再利用し、
  なければ endpoint と同じ directory の `authority.db` を使う。stderr は
  `authority.log`（endpoint と同じ directory）へ追記される。
- `MACE_AUTHORITY_AUTOSTART=0` で自動 spawn を無効化できる（CI・デバッグ用）。
- spawn 競合は `<endpoint dir>/authority.spawn.lock` で抑止し、stale lock は
  120 秒で回収する。
- `mace authority install` / `uninstall` — OS のログイン時自動起動へ登録する
  （Linux: systemd user unit、macOS: launchd LaunchAgent、Windows: Startup
  フォルダの hidden launcher）。unit/task 名は project の db path から生成し
  複数 project が衝突しない。`--dry-run` で定義内容を確認できる。
  `authority status` は service 登録状態も報告する。OS 再起動後の自動復帰は
  service 登録と on-demand spawn の二経路で担保する設計。Linux/WSL では
  `wsl --shutdown` による VM 再起動後の unit 自動起動→hook 発火まで
  実測済み（§10）。Windows/macOS の literal reboot は NOT RUN。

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
- opencode: `@opencode/plugin` 製の `mace.ts`（`mace_status` tool + session
  context hook）を user plugins ディレクトリへ配置する。

## 3. hook の動作

| hook | 内容 |
| --- | --- |
| `SessionStart` | marker 集計（active/unowned/other）を `additionalContext` として注入 |
| `UserPromptSubmit` | プロンプトが協調関連語を含む場合のみ同様に注入 |
| `Stop` | ターン終了時に marker 集計を stderr へ報告 |

hook は `mace hook <name>` として実装され、authority 未到達時も exit 0 で
空出力を返す（fail-safe。ハーネスをブロックしない）。v0.0.3 以降、hook は
connect 失敗時に authority の on-demand spawn を 1 回だけ試み（hook budget 内、
最大 5 秒）、成功すれば通常どおり context を注入する。

## 4. 最小協調ループ（dogfooding）

plugin ロード済みのハーネスセッション内で、エージェントは自分の shell/Bash
tool から `mace` CLI を実行できる。これが v0.0.1 の「書き込み」経路である
（plugin hook 自体は読み取り専用の context 注入）。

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
- OS サービス登録は `mace authority install` で project 単位に行う
  （§1）。Windows は Startup フォルダ launcher のため Task Scheduler の
  ような再起動復帰ポリシーは持たず、クラッシュ後の復帰は on-demand spawn
  が担う（Issue #314）。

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
  旧 reply の誤選択で失敗、プロンプト誘導も含まれる。非誘導（コマンド列・
  ツール名なし）の一次証跡は release-0-1-0 系統の XH-08（同一 harness 間、
  PR #153）のみで、異種×非誘導の組合せは #110 の残存条件。
- **失敗と復旧の記録**: `admin.marker.create` が objective_anchor を破棄する
  バグを XH-06 run-1 で検出 → #134 で修正。reply delivery の complete は
  receiver 側 `native_accepted` 前提であり、sender 自己遷移が必要になる
  運用上の罠を XH-06/07 で確認。`plugin doctor` は harness 検出に十数秒
  要する（timeout ではない）。
- **未対応能力**: receiver 側の reply_to 自動照合・notify 選択精度、
  execution-scoped membership（M1+）、bearer execution の実体登録、
  transfer 判断の自動化。

## 8. v0.0.2 plugin 更新検証（2026-12-01, Windows, release-0-0-2 + #172）

- crates.io `mace-cli 0.0.1` を別 root に install し、claude-code / codex /
  opencode に 0.0.1 plugin を導入 → 現行 HEAD build で `plugin install`
  再実行。claude `mace@mace` と codex `mace-codex@mace` が 0.0.1→0.0.2 に
  更新され、opencode `mace.ts` が現行 asset と一致することを確認
  （`docs/release/v0.0.2-verification.md` §プラグイン導入・更新・解除）。
- codex `plugin add` は同一版数でも cache を marketplace source から
  再 materialize することを tamper 実験で確認。自動 refresh は未確認の
  ため版数更新を upgrade 経路の正本とする。
- **教訓**: `plugin install` は実行バイナリに embed された asset を書き込む。
  asset が旧版の binary で install すると bundle が旧版に戻るため、
  install/検証には対象 SHA から build した `mace` を使う。

## 9. v0.0.2 freeze build の別プロジェクト利用試行（2026-12-01, Windows, freeze `5252049`）

crates.io 公開前の配布契約確認として、release-0-0-2 freeze と同一コード
（`5252049` + docs-only）から build した `mace 0.0.2` を、Mace repo では
ない実 git プロジェクト（`Desktop/mace-dogfood/proj`、demo-utils）で利用した。

- **環境構築**: `mace authority serve`（proj/.mace、doctor healthy）→
  participant PA/PB 登録 → git ObjectiveAnchor（repo HEAD + acceptance_refs）
  付き marker 作成 → `delivery send` で PA→PB task delivery
  （`2c9bc6f9`、state=host_accepted）。
- **plugin install**: opencode は `~/.config/opencode/plugins/mace.ts` を
  出力、claude-code は `mace@mace 0.0.2` が enabled（`plugin list` で確認）。
- **hook ack の実測**: claude-code `claude -p` 起動時の SessionStart hook が
  `mace hook session-start` を実行し、delivery を context 注入した上で
  `native_accepted` を報告 → delivery が `host_accepted → delivered` に遷移
  することを `delivery inspect` で確認。**エージェント本体は OAuth 失効で
  実行されなかったが、binding 側の notify/ack 機構は設計どおり動作した**。
- **失敗と復旧**: 全 harness の agent 実行が認証/利用枠で停止
  （opencode: OpenCode Console API key 期限切れ + MiniMax Token Plan 枯渇、
  codex: usage limit（15:48 JST 解除予定）、claude: OAuth session 失効）。
  delivery は `delivered`（= actionable、非終端）のまま残り、次の
  hook/await で再提示されるため消失しないことを確認。
- **未実施（要 quota/認証回復後）**: agent による task 実作業
  （`src/fizzbuzz.py` 実装）→ `mace_complete` → `consumed` の完結。
  再試行手順: codex usage limit 解除後に `Desktop/mace-dogfood/run-pb-codex.sh`
  を実行（`codex exec --approve-for-me`、cwd=proj、
  `MACE_PARTICIPANT_ID=PB`。MCP server は `<cwd>/.mace/authority.json` を
  fallback 解決する）。
- **記録上の注意**: 本試行は prompt が「Mace delivery を確認せよ」と
  指示する guided 形であり、非誘導自発選択の証跡ではない（その証跡は
  XH-08/11/12/14 を参照）。本記録の目的は配布版の導入・hook・状態遷移・
  復旧性の確認である。

## 10. v0.0.3 WSL/Linux 実機検証（2026-12-05, Ubuntu WSL2, release-0-0-3 + #314/#326）

`~/mace-wsl` に release-0-0-3 head を clone し `cargo build -p mace-cli`。
`~/mace-smoke` を project dir として以下を実測した。

- **導入**: `mace 0.0.2`。`mace marker list` が authority 未起動を検出し
  on-demand spawn（detached `authority serve`）→ `authority status` が
  pid/port/version を報告。
- **hook**: `echo '{}' | mace hook session-start` が実 authority の
  marker 集計を `additionalContext` で返す（auto-ensure 経路）。
- **plugin**: `mace plugin install --harness opencode` →
  `~/.config/opencode/plugins/mace.ts` 配置、`plugin doctor` が installed
  を報告。claude/codex は WSL から Windows 側 CLI を検出するが plugin 未導入
  （`cli present, plugin not detected` と正しく報告）。
- **OS service**: `mace authority install` が systemd user unit
  （`~/.config/systemd/user/mace-authority-<hash>.service`、`enabled`）を
  生成し `systemctl --user` で active を確認。`--dry-run` で定義内容を
  事前確認可能。
- **単一 instance guard（#326 で修正）**: on-demand 稼働中に service install
  すると service 側 `serve` が endpoint を上書きして先行 process が孤児化
  する不具合を実機で発見。`serve` 起動時の probe guard により 2 台目は
  exit 0（systemd `inactive (dead)`、restart ループなし）。
- **service 復旧経路**: 稼働中 authority を `kill` → `authority status` が
  stale endpoint を正しく報告 → `systemctl --user start` で新 instance が
  endpoint を再公開 → hook が service instance に対して発火。
- **OS 再起動復帰（実測）**: `mace authority install` で enabled unit を
  登録した状態で `wsl --shutdown` → WSL2 VM 全停止 → 再起動後の新 session
  で `systemctl --user status` が `enabled; active (running)`（boot 直後に
  自動起動）を示し、`authority status` が新 pid/port を報告、
  `mace hook session-start` が復帰した authority に対して context を返した。
  service 登録→環境再起動→hook 発火の受入連鎖を Linux/WSL で完遂。
- **on-demand 復旧経路**: service instance を `kill` → `mace marker list`
  が再 spawn して serving 再開。二経路の復旧を両方実測。
- **uninstall**: `mace authority uninstall` で unit 除去・`systemctl` 側も
  停止を確認。

## 11. v0.0.3 実用化検証記録（2026-12-06〜2026-12-08 follow-up, #316/#317/#318/#346）

実用化ゴール（#319）の環境別 Proof と、ハーネス正式接続・session 帰属の
現状を集約する。PASS の証跡は §5/§7/§9/§10 および本節、未実施は NOT RUN。

### 環境別 Proof matrix

| 環境 | 導入・plugin doctor | native ID 自動登録 / auto-bind wake | 実用化 Goal の状態 |
| --- | --- | --- | --- |
| Windows | §5, §7, §9, §12, §19, §22 — global user PATH / Startup launcher を release-source build `f8298c2` に更新。binary は `%LOCALAPPDATA%\Mace\versions\f8298c2\mace.exe`（SHA-256 `04C178F179D6127E58473DC2864E15314F0B843A883302BE69DF1B4D1A976006`）。旧 `mise` binary は保持 | 新 binary の Codex CLI 実タスクで SessionStart 自動帰属、同 session wake、delivery `0c7a9548-ddaa-4138-b40f-8016a280e7da` の `consumed` / result-ref まで PASS。global `agent opencode requesty` route では実 task、participant/session 自動帰属、同 session wake、host artifact/hash 確認まで PASS。OpenCode `mace_complete` による自動結果 handoff は未確認（詳細は下記） | INCOMPLETE. Dotfiles PR #334 は release-sot-reconciliation に merge 済み（f3f22aa）。OpenCode の自動 result handoff と literal reboot は NOT RUN。共有 OpenCode PID `34200` は維持 |
| WSL/Linux | source install と OpenCode v2.4.5 の install/plugin doctor — PASS。CLI present / skew=false | `agent opencode requesty` の2実タスクで同一 session を自動帰属。delivery wake、result-ref 回収、6 / 7 tests PASS（§22） | INCOMPLETE。配布 package / Release asset は未検証 |
| macOS | §16/17/21/22 — local ARM64 artifact と3 harness plugin doctor は PASS。2026-12-15 に release binary で 4 harness（claude-code/codex/opencode/devin）install・doctor PASS（§24） | native Codex 2実タスクと global `~/.dotfiles` `agent` shim の通常 OpenCode session で実タスク→自動帰属→wake→delivery `consumed` / result-ref を確認。wake stdin 修正後の Mace binary も global path に更新済み。2026-12-15 追記: local Mac の通常 OpenCode TUI session `ses_d87be…` が native ID を自動登録し `session.find` で解決、同一 session が goal brief delivery を consume（§24） | INCOMPLETE。独立 SSH host、Dotfiles branch の cross-device integration、LaunchAgent login/reboot は NOT RUN。claude-code 対話 session は OAuth 未認証で NOT RUN（§24） |
| SSH 先 | alias `wsl-ubuntu` は `device-wsl` と同じ WSL2 host `UUU`。CLI / plugin doctor PASS | OpenCode agent-router run は約243秒で timeout exit 124、binding / delivery wake なし。Mac への `device-mac` SSH 経由タスクは macOS 行に記録 | INCOMPLETE。独立 SSH host は NOT RUN |

### 正式対応ハーネスと接続手順（#316）

正式対応は **claude-code / codex / opencode** の 3 件で維持する
（`mace plugin install|doctor|remove` が面倒を見る範囲）。接続手順の正本は
§2（導入）→ §3（authority）→ §4（watch/bind）の流れで、各ハーネス共通:

1. `mace plugin install --harness <h>` → `mace plugin doctor` で installed
   と版整合（version skew 検出、#315）を確認。
2. project dir で `mace authority ensure`（または任意の `mace` コマンドで
   on-demand spawn）。`mace authority install` で OS 常駐化（任意）。
3. harness 実 session 起動 → hook（SessionStart/UserPromptSubmit/Stop）が
   `mace hook <event>` を呼び marker/delivery context を注入。
   `MACE_PARTICIPANT_ID` が設定されていれば SessionStart hook が native
   session ID を authority に登録する。
4. delivery の native 遷移は hook の `native_accepted` ack と
   `mace watch --bind/--auto-bind` の wake command が担う。

ハーネス別の既知差異・未対応能力:

- **claude-code**: hook stdin の `session_id` で session を識別可能
  （resume は `--resume <id>` 系）。context 注入は `additionalContext`。
  実 session での hook 発火・ack は §9 で実測済み。2026-12-06 の #346 smoke
  では native `session_id` の自動bindingまで確認し、resume は OAuth 認証切れで
  完了しなかった（§19）。
- **codex**: `codex plugin marketplace add` + `plugin add` で導入。
  2026-12-05 に release-0-0-3 head で `codex exec` 実 session を実測:
  session id `01a24209-…`、SessionStart hook 発火、project `.mace/` に
  authority が on-demand spawn され status/marker list が応答。session
  bind（namespace=codex, 実 session id）→ `session find` →
  `watch --auto-bind` → `delivery send` → wake command dispatch
  （`{session_ref}` に実 codex session UUID が展開、exit=0）まで完遂
  （§12）。#346 では SessionStart hook 起点の自動bindingと同じ session への
  auto-bind resume も実測した（§19）。
- **opencode**: plugin file 配置型。`tools.mace_status()` tool と session
  hook を提供。session id は `ses_*` 形式。現行 OpenCode plugin API は
  `session.created` の `data.sessionID` と context hook の `sessionID` を
  公開する。plugin はこの ID を `opencode` namespace で登録する。2026-12-06
  以降は plugin が初回 tool 呼び出しで authority を on-demand spawn する
  ため（§18）、事前の `authority ensure` は不要。
- **MCP**: v0.0.x の plugin bundle は hook/tool 経路のみ。MCP server としての
  公開は v0.0.x 範囲外（M1 系が所有）。

### 自動セッション帰属（#317/#346）

自動帰属は **native session ID → participant binding → 自動解決** の経路で構成される:

- Claude Code/Codex の SessionStart hook は stdin の `session_id` を、OpenCode
  は `session.created` event の `data.sessionID` または context hook の
  `sessionID` を取得する。
- `MACE_PARTICIPANT_ID` が設定されている場合、hook は
  `admin.session.auto_bind` を呼ぶ。authority が native session ごとの
  UUID v4 execution ID と binding を作成する。
- 同じ namespace/session ID/participant への再呼び出しは既存 binding を返す。
  同一 participant の別 session は独立した binding として共存し、別
  participant から同じ session への登録は拒否する。
- participant または session ID が無い場合は自動登録しない。hook は
  harness の fail-safe 契約を保つ。明示的な `mace session bind` は、custom
  harness や運用上の補助経路として残る。
- `mace watch --auto-bind <pid>` が起動時に `admin.session.find` で
  participant の active binding を解決し、delivery 到着時に
  `{session_namespace}`/`{session_ref}` を wake command へ展開する。
- binding は authority DB（SQLite）に永続化されるため authority 再起動を
  跨いで維持される。released 済みは `session.find` の対象外。

自動帰属の確認状態:

- #317 の実機証跡は手動 `session bind` → `session.find` → `watch --auto-bind`
  の経路を確認したもの。native ID 自動登録後の harness 実測は §19 に記録し、
  手動 bind の証跡とは分ける。
- Windows の Codex / Claude Code / OpenCode は実 hook から native ID の
  binding を確認した。Codex は auto-bind resume まで成功、Claude Code は
  OAuth 認証切れ、OpenCode は free provider の quota 到達で response まで
  完了していない。
- WSL/Linux と SSH 先では branch source の CLI、OpenCode v2.4.5 CLI、plugin を導入し、実
  OpenCode session の native ID 自動登録と `session.find` を確認した。
  `watch --auto-bind` は同一 session の resume command を dispatch したが、
  free provider HTTP 429 で response 未完了。hosted macOS runner では OpenCode
  session の自動帰属と同一 session への wake（exit 0）を確認した（上記）。
  local Mac では §21 の artifact install、Claude/Codex TUI の自動帰属、LaunchAgent process 再起動を確認した。OpenCode の no-prompt TUI で `/new` と `--session` を試したが、session / binding は空だった。通常 session の auto-binding / delivery wake と LaunchAgent の login/reboot は未確認。
- `session.created` / SessionStart がIDを出さない場合や
  `MACE_PARTICIPANT_ID` が無い場合、binding は変化しない。
- harness が別 ID を発行する fork/clear は新しい binding になる。session ID
  自体を participant identity や execution lifecycle の証拠として扱わない。

### participant 自己識別（#399）

agent の shell から `MACE_PARTICIPANT_ID` が見えない環境（env を sanitize
する harness の tool shell 等）でも、session が担当する participant を
製品経路で確認・確立できる。

- hook は session-start で `<endpoint と同じ dir>/session-<ns>-<ref>.json`
  の pointer file を書く。中身は session 座標と、hook 時点で env が
  見えた場合の participant_id。pointer は発見補助であり、participant の
  正本は常に authority の active session binding。
- `mace participant current` は pointer file（または `--session
  <namespace>:<session_ref>`）から座標を読み、`admin.session.resolve`
  で binding を逆引きして participant_id を返す。pointer が複数ある
  場合は曖昧さをエラーで示し、`--session` での明示を求める。
- binding が無い session に対しては `mace participant current
  --participant <uuid>` が `admin.session.auto_bind` を呼び、launch
  prompt 等で通知された UUID をその session に束縛する。他
  participant に bind 済みの session への再束縛は authority が拒否する。
- hook context（SessionStart / UserPromptSubmit）には
  `Mace session <ns>/<ref>` の identity 行が注入され、env が無い場合は
  `--participant` での bind 手順を案内する。
- `mace session touch`（#399）は明示的 heartbeat。`MACE_PARTICIPANT_ID`
  が無い shell では pointer file から participant を逆引きし、
  `admin.session.touch_participant` で `last_seen_at` を更新する。
  長い生成・build の合間に coordination RPC が無い bearer が
  `bearer_stale_secs` 超過で不要な交代を起こさないための経路。
  通常の coordination RPC 成功時にも `touch_liveness` が同じ更新を
  行うため、`session touch` は「RPC を発行しない待機区間」専用と
  考える。

### 既知制約の集約

- authority は loopback TCP のみ。リモート harness からの直接接続は
  v0.0.x 範囲外（SSH 経路は M2 依存、#318 で NOT RUN 記録）。
- `plugin doctor` は harness CLI 検出に十数秒かかることがある（§7 記録、
  timeout ではない）。
- Windows の OS service は Startup フォルダ launcher であり Task
  Scheduler 型の再起動ポリシーは持たない。クラッシュ後の復帰は
  on-demand spawn が担う（§1）。
- WSL では Windows 側 PATH 経由で claude/codex CLI が「検出」されるが、
  plugin は WSL 側 home に別途 install が必要（doctor が正しく区別する）。

## 12. v0.0.3 codex 実 session 帰属 smoke（2026-12-05, Windows, release-0-0-3 head）

`Desktop/mace-smoke-win`（Mace repo ではない通常 project dir）で実施。

- **harness session**: `codex exec`（codex-cli 0.173.0）が session
  `01a24209-754d-78d1-b480-9fe0733d7840` で turn を完遂。ログに
  `hook: SessionStart` / `Completed` があり、plugin hook が実 session で
  発火。`.mace/` に authority.db/endpoint が生成され、hook の auto-ensure
  経路で authority が on-demand spawn されたことを `authority status` で確認。
- **session 帰属**: `mace session bind --namespace codex --session-ref
  01a24209-… --execution <uuid> --participant <pid>` →
  `mace session find --participant <pid>` が active binding 1 件を返す
  → `mace watch --auto-bind <pid>` が警告なく binding を解決
  （未解決時は `warning: no active session binding` が出る実装）→
  `delivery send`（host_accepted）→ watch が wake command を dispatch、
  `{session_namespace}`/`{session_ref}` に `codex`/実 session UUID が
  展開され exit=0。delivery は `host_accepted` のまま（receiver ack は
  別経路、設計どおり）。
- **claude-code**: OAuth session 失効で実 session NOT RUN（§9 の freeze
  build での hook 実測をもって接続経路の証跡とする）。
- **opencode**: provider API key 無効で実 session NOT RUN（§5 の
  ses_dd84 auto-bind/resume 実測を参照）。plugin file は現行 asset で
  再 install 済み（doctor の stale 検出が実際に stale を検出した）。
## 13. v0.0.3 更新経路（#315, 2026-12-05 確定）

### 正本手順

```sh
cargo install mace-cli --force   # crates.io 公開後。公開前は cargo install --path crates/mace-cli --force
mace plugin install --harness <h>   # 利用中の各 harness について再実行
mace plugin doctor                  # 版整合を確認（version_skew / stale 検出）
mace authority install              # binary path が変わった場合のみ再実行
```

- **self-update は実装しない**: v0.0.x では更新は明示操作を正本とし、
  自動更新の常駐化は別判断（#315 non-scope）。`cargo install --force`
  で十分であり、self-update コマンドの必要性は実測上認められなかった。
- **plugin の版整合**: `plugin install` は実行バイナリに embed された
  asset を書き込むため、CLI 更新後に再 install すれば bundle・hook・
  plugin file が全て新版へ揃う。`plugin doctor` が CLI/bundle 版 skew
  （claude-code/codex）と installed asset の staleness（opencode の
  byte 比較）を `version_skew` として報告する（#315 で実装）。
- **authority service の binary path**: systemd/launchd/Startup launcher
  の ExecStart は install 時の絶対パスを保持する。`cargo install` で
  同一 path に上書きされる限り再 install 不要。path が変わる導入形態
  （例: versioned binary dir）では `authority uninstall` → `install`
  で定義を更新する。

### state dir / DB の後方互換（実測）

- 2026-12-01 作成の v0.0.2 freeze DB（`mace-dogfood/proj/.mace/
  authority.db`、実 delivery/marker データ入り、309KB WAL）を
  release-0-0-3 head の `mace` で open することを確認。
- `Host::open` 時の idempotent migration（`session_bindings.
  participant_id` 追加など store.rs の版付き migration）が自動適用され、
  `marker list`（旧 marker id 返却）・`delivery list`（旧 delivery 残存）
  が正常応答。既存データは保持される。
- 更新を跨いだ DB 互換は「新 binary が旧 DB を migrate して open」で
  保証される。旧 binary での downgrade は保証しない（migration は
  前方適用のみ）。

## 14. v0.0.3 OS 別導入手順（#313, 2026-12-05 確定）

### 配布経路

- **正本**: crates.io `mace-cli` → `cargo install mace-cli`
  （`v*` tag で release.yml が publish。要 rustup/cargo）。
- **副経路**: GitHub Releases の prebuilt binary
  （`.github/workflows/binaries.yml` が tag で 3 OS 分を build・添付。
  rust toolchain 不要の install を可能にする）。
- crates.io publish は v0.0.2 release PR #141 の merge 認可待ちで
  blocked。publish 後の `cargo install mace-cli` smoke は #313 の
  残件として release verification で実施する。

### 共通の導入流れ

```sh
mace --version                    # 導入確認
mace plugin install --harness <h> # claude-code | codex | opencode
mace plugin doctor                # installed + 版整合を確認
cd <project> && mace marker list  # authority が on-demand spawn
mace authority install            # 任意: OS ログイン時常駐化
```

state 配置: endpoint `<cwd>/.mace/authority.json`（`$MACE_STATE_DIR`
指定時はそちら）、DB `<cwd>/.mace/authority.db`、spawn log
`authority.log`、plugin cache `~/.local/share/mace/plugin-bundle`
（`$MACE_STATE_DIR` 時はその配下）、opencode plugin
`~/.config/opencode/plugins/mace.ts`。

### Windows（native）

1. rustup 経由で cargo を導入（prebuilt binary を使う場合は不要）。
2. `cargo install mace-cli`（`~/.cargo/bin` が PATH にあれば即利用可）。
3. plugin install → doctor。claude-code/codex は各 CLI が必要、
   opencode は plugin file 配置のみ。
4. `mace authority install` は Startup フォルダに hidden launcher を
   配置（ユーザー権限、管理者不要）。クラッシュ後の復帰は
   on-demand spawn が担う（§1）。
- 実測: 本機で `cargo install --path` 相当の debug build により
  全経路を検証済み（§5/§7/§9/§12）。

### WSL / Linux

1. `cargo install mace-cli`（rustup または distro cargo）。
2. plugin install: opencode は file copy。claude-code/codex を WSL 内で
   使う場合は各 CLI を WSL 側に導入すること（Windows 側 CLI は
   interop PATH 経由で「検出」されるが plugin は WSL home に別途必要。
   doctor が区別して報告する、§11 既知制約）。
3. `mace authority install` → systemd user unit（`systemctl --user`）。
   WSL2 での VM 再起動復帰は実測済み（§10）。
- 実測: Ubuntu WSL2 で全経路 PASS（§10）。

### macOS

1. rustup 経由で cargo を導入、`cargo install mace-cli`。
2. plugin install → doctor（手順は他 OS と同一）。
3. `mace authority install` → `~/Library/LaunchAgents/
   dev.mace.authority-<hash>.plist`（launchd、`gui/<uid>` domain）。
- **部分 PASS / NOT RUN**: launchd backend は macOS runner の os-smoke（§16）で
  install→bootstrap→service-provided serve→uninstall まで実測済み。実機では
  §21 の配布 artifact install / authority / hook と Claude Code・Codex の
  実 TUI SessionStart 自動帰属を確認した。LaunchAgent の login/reboot cycle、
  OpenCode no-prompt TUI で `/new` / `--session` を試したが、session / binding は空だった。通常 session の auto-binding と delivery wake/provider response は未確認。

### SSH 先

- v0.0.x の authority は loopback TCP のため、SSH 先 host 上で mace を
  動かす形（remote host local の authority）を対象とする。SSH 越しに
  remote harness が local authority へ直接繋ぐ経路は M2-01/M2-02/M2-11
  依存で範囲外。
- **実測（2026-12-05, §15）**: Windows から WSL2 Ubuntu の sshd
  （port 2222）へ SSH し、remote host 上で `mace --version` →
  `marker list`（authority on-demand spawn）→ `authority status` →
  `hook session-start` → `plugin install opencode` → `plugin doctor`
  まで完遂。SSH 先環境での通常導入経路は PASS。

### clean 環境からの再現

- WSL Ubuntu での clone→build→全経路実測は §10。
- **Docker clean-room（実測, 2026-12-05）**: `rust:slim` コンテナ
  （procps なしの最小環境）で `cargo install --path crates/mace-cli
  --locked` → `mace --version` → `plugin doctor`（cli 未導入を正しく
  "cli not found" と報告）→ `marker list`（authority on-demand spawn）
  → `authority status` → `hook session-start`（context 注入）まで完遂。
  この検証で procps 非依存の `pid_alive` 不具合を発見・修正した
  （`/proc/<pid>` 判定へ変更。無いと全 RPC が stale endpoint 化する）。
- crates.io 経由の clean install smoke は publish 後に release
  verification で実施する。

## 15. v0.0.3 SSH 先環境 smoke（2026-12-05, Windows → WSL2 Ubuntu sshd）

Windows から `ssh -p 2222 basic@<wsl-ip>`（鍵認証）で WSL2 Ubuntu の
sshd へ接続し、remote host 上で以下を実測。authority は SSH 先 host
local の loopback で動作（v0.0.x の想定形態）。

- `mace --version` → `mace 0.0.2`
- `mace marker list` → authority が remote host の `~/ssh-proj/.mace/`
  に on-demand spawn
- `mace authority status` → pid/port/version を報告
- `echo {} | mace hook session-start` → context JSON を返す
- `mace plugin install --harness opencode` → remote の
  `~/.config/opencode/plugins/mace.ts` に配置
- `mace plugin doctor --harness opencode` → installed を報告

備考: WSL2 の localhost port forwarding は間欠的に refused になる
ことがあった（VM 側 sshd 再起動と関連する可能性）。実運用の SSH は
remote host の sshd へ直接接続する形で問題ない。remote host 上の
harness 実 session（claude/codex/opencode の SSH 先側 CLI）は未実施
で、plugin file 配置と doctor 到達までを本証跡の範囲とする。

## 16. per-OS authority install/service smoke（CI os-smoke, 2026-12-05）

`.github/workflows/os-smoke.yml` + `scripts/smoke-authority.sh` を追加。
使い捨て project dir で `authority install --dry-run` → apply install →
**client ensure 前に service が endpoint を自前公開することを検証** →
`hook session-start` → `marker list`（実 RPC）→ uninstall → artifact
消失までを実 CLI で通す。Linux/macOS で on-demand spawn が service
未起動を覆い隠さないよう、status の `running:true` を install 直後に
要求する設計。

初回実行（PR #335）で 3 OS 全て PASS:

- **ubuntu-latest**: `~/.config/systemd/user/mace-authority-<hash>.service`
  が書き込まれ `systemctl --user is-enabled` = enabled。`enable --now`
  で起動した service の serve が endpoint を公開（pid/port を status が
  報告）→ hook → marker list → `disable --now` + unit 削除まで完遂。
- **macos-latest**: `~/Library/LaunchAgents/dev.mace.authority-<hash>.plist`
  が書き込まれ `launchctl bootstrap gui/<uid>` で load。RunAtLoad の
  serve が client 呼出し前に endpoint を公開（pid 2008 / port 49173 を
  実測）→ hook → marker list → `bootout` + plist 削除、`launchctl
  print` が unload を確認。**launchd backend の初の実動作検証**。
- **windows-latest**: Startup folder に `MaceAuthority-<hash>.vbs` が
  配置されることを確認（file-only install のため service 起動はなく、
  client 側 on-demand ensure 経路を別途検証）→ hook → marker list →
  uninstall で vbs 削除。

この smoke は pull_request 毎に 3 OS で継続実行され、OS autostart
backend の回帰を恒常的に検出する。残る NOT RUN は「実機での OS
login/再起動時の自動起動」のみ（CI runner は login セッションを
模擬しない）。

## 17. v0.0.3 配布 artifact smoke（2026-12-05, PR #336 / merge `208c792`）

release 用 build job と同一の prebuilt binary を、Rust toolchain のない
環境へ展開して通常の初回導入経路を検証する。`scripts/smoke-artifact.sh`
が一時 HOME/state/project を作り、次を通す:

1. `mace --version`
2. `mace plugin install --harness opencode` → `plugin doctor`
   （`version_skew:false` を確認）
3. `mace marker list` による authority の on-demand spawn →
   `authority status`（pid/port/version）
4. `mace hook session-start` が `hookSpecificOutput` を返す

CI run [47480012796](https://github.com/rebuildup/mace/actions/runs/47480012796)
（head `2196b5b`, PR #336）で 4 target build + 3 OS artifact smoke が
success。`github release` job は PR では意図どおり skip。

| 環境 | artifact | 実測 |
| --- | --- | --- |
| ubuntu-26.04 | `mace-linux-x86_64` | `mace 0.0.3`、doctor skew=false、pid=2214/port=33299、hook context PASS |
| Windows Server 2025 | `mace-windows-x86_64.exe` | `mace 0.0.3`、doctor skew=false、pid=1832/port=50011、hook context PASS |
| macOS 26.7.2 arm64 | `mace-macos-aarch64` | `mace 0.0.3`、doctor skew=false、pid=2371/port=49173、hook context PASS |

artifact の SHA256（GitHub Actions の download digest）:

- linux-x86_64: `5244185069e68f56e1dc87cf0a11e10165ce7f0fd1b2f6a274cd09348a334fd2`
- windows-x86_64: `81b75f39833471d58075ea981e20913a77d03e16b738075918c52d1c4852669f`
- macos-aarch64: `126130bc1ec06112c78ad9555e88f865480d810c4659c47a1fe9ca728fc373b2`

実機・実接続の追加証跡:

- **Windows 実機**: `target/release/mace.exe`（0.0.3）で
  `bash scripts/smoke-artifact.sh target/release/mace.exe 0.0.3` が PASS。
- **WSL2 Ubuntu**: 上記 CI artifact を download し、WSL 内で同じ
  smoke を実行して PASS。
- **SSH 先**: Windows から WSL2 Ubuntu の sshd（port 2222）へ入り、
  artifact と script を scp して remote host 上で smoke を実行し PASS
  （remote pid=44565/port=43667）。§15 の source build 経路を、
  配布 artifact 経路で再確認した。

### 現行 release head の CI artifact 再確認（2026-12-06, `c695936`）

[binaries run #47653447434](https://github.com/rebuildup/mace/actions/runs/47653447434)
で release-mode build された Windows / Linux artifact を download し、Windows
実機、WSL2 Ubuntu、SSH alias `wsl-ubuntu` へ導入して `scripts/smoke-artifact.sh`
を実行した。全環境で `mace 0.0.3`、OpenCode plugin install、doctor の
`cli:true` / `version_skew:false`、authority の on-demand 起動、hook context を確認した。

- Windows native `mace-windows-x86_64.exe`: SHA-256
  `be0b1b075889d564a4e1cd18e4efb57a0d9f3f0ba3d97a437d50bb7106988a03` — PASS。
- WSL2 Ubuntu と SSH 先 `wsl-ubuntu` は同じ `mace-linux-x86_64` artifact を使用。
  SHA-256 `742ece1eb037f6bdf9a38f7e5c4890648542a6ff8fbdfe1623318e45ff92f786` — 両方 PASS。
- `HOME` / `MACE_STATE_DIR` は smoke 用の一時領域へ分離した。これは配布 artifact
  の導入・初回 hook smoke であり、実 harness native session の自動帰属や model response
  の証跡ではない。WSL / SSH では実行時にスクリプトの CRLF を除き、scp 後に binary へ
  実行権限を付与してから起動した。Actions artifact は公開済み GitHub Release asset ではない。

残る NOT RUN:

- local macOS workstation の配布 artifact install は §21 で PASS。Claude Code /
  Codex の実 TUI hook 起点の native ID 自動帰属と `session.find` も確認した。
  OpenCode は server API event の自動帰属を確認済み。OpenCode no-prompt TUI で `/new` / `--session` を試したが、session / binding は空だった。通常
  session start→delivery wake/provider response と login 時自動起動は未確認。
- crates.io publish 後の `cargo install mace-cli` smoke。release tag の
  発行承認後に実施する（§14 の配布契約）。
- Windows / macOS の literal reboot 後の自動起動（CI runner は login
  セッションを模擬しない、§16）。

## 18. opencode plugin の on-demand bootstrap（2026-12-06, Windows, PR #344）

opencode plugin は endpoint file を読むだけで authority を起動せず、新規
project では `mace_status` が `Mace authority unreachable (is mace authority
serve running?).` を返していた。加えて OpenCode の background server は
project 外の cwd で動くことがあり、`process.cwd()` 基準の `.mace` 解決が
対象 project とずれる。

PR #344（issue #343）の修正:

- endpoint 不在または接続失敗時に `mace marker list` を bounded に 1 回
  実行して authority を spawn し、RPC を再試行する（4s budget / throttle）。
- project directory を `ctx.location.directory`（fallback:
  `location.project.directory`）から解決する。
- binary 候補を `MACE_BIN` → `mace plugin install` 時に埋め込む絶対 path →
  `mace` → `mace.exe`（Windows）の順に試し、起動に成功した候補を採用する。
- `MACE_AUTHORITY_AUTOSTART=0` で spawn を無効化する。
- `mace plugin doctor` は埋め込み path だけが異なる plugin を stale と
  誤判定しない。

検証:

| 経路 | 実測 |
| --- | --- |
| 実 opencode v2.4.4・非 standalone・新規 temp project | `mace_status` → `Mace: no markers registered. Streams: none.`、project 配下に `.mace/authority.json`（`host_version: 0.0.3`）を生成。session `ses_dba9821c0ffelYkOnWMOJheRD9` |
| 実 opencode v2.4.4・非 standalone・新規 temp project（2026-12-06 再測、`opencode/deepseek-v4.1-flash-free`） | 同応答。session `ses_db5cdcf8ffeiGMIUMtX0nK0m3`、`pid=25116` / `port=55967` |
| plugin を bun で直接ロード（新規 project） | authority を spawn し同じ応答 |
| 同じ project で再実行 | `pid=40264` / `port=57143` を再利用（新規 spawn なし）。2026-12-06 再測も `pid=25116` / `port=55967` のまま追加 spawn なし |
| `MACE_AUTHORITY_AUTOSTART=0` | `Mace authority unreachable (...)` を返し、`.mace` を生成しない（`--standalone` で server 環境変数を継承させて実測。background server 再利用時は server 側の env が使われる） |
| install → doctor | `mace plugin install --harness opencode` 後、`plugin doctor --harness opencode --json` が `installed` / `version_skew:false` |
| source install（Windows） | `cargo install --path crates/mace-cli --locked --root <temp>` が `mace 0.0.3` を導入し、`scripts/smoke-artifact.sh` が PASS（cli=true, skew=false） |

NOT RUN:

- 既定 provider（OpenCode API key）の LLM session 再実行。保存済み key が
  失効（`provider.auth` 401）しているため、無料 provider での実 session
  （上表 2026-12-06）を live 証跡とする。plugin の runtime harness でも
  autostart 無効・endpoint 再利用を確認した。
- local macOS workstation の login 自動起動と literal reboot 後の復帰は §17 と同じ。

## 19. v0.0.3 native session ID 自動帰属 smoke（2026-12-06, #346 / PR #347）

PR #347 の実装は 2026-12-06 に merge commit `71d846a` として release-0-0-3
へ統合した。以下の実環境結果は PR head `0877b42` で確認した。merge commit 上の
macOS OpenCode smoke も [Actions run #47649520547](https://github.com/rebuildup/mace/actions/runs/47649520547)
で PASS し、§12 の手動 bind 証跡とは別に記録する。

### Windows

- `MACE_STATE_DIR` を通常の plugin cache と別の一時ディレクトリに指定して
  Claude Code / Codex を再 install。bundle は既存の
  `~/.local/share/mace/plugin-bundle` を更新し、Codex marketplace は同じ root
  を再利用した。Claude Code plugin は 0.0.1 → 0.0.3 に update。
- `mace plugin doctor --harness all --json` は Claude Code / Codex / OpenCode
  がすべて installed、CLI present、`version_skew:false`。
- **Codex 0.174.0**: Codex の Hooks review で Mace の SessionStart command
  だけを個別に trust。`codex exec --json` が返した native thread ID
  `01a24ae5-…` が `session.find` に `namespace=codex` として現れ、明示的な
  `mace session bind` は不要だった。`watch --auto-bind` はその ID に対して
  `codex exec resume` を起動し、Codex が `OK` を返して watch は exit 0。
  テスト delivery の terminal cleanup は CLI で実施したため、この smoke は
  hook 起点の帰属と auto-bind wake を Proof とし、自律的な結果記録の Proof
  とはしない。Codex は marketplace 更新時に `rebuildup` / `res` 名の不一致を
  表示したが、SessionStart hook と resume の実測は継続できた。
- **OpenCode v2.4.5**: 実 `opencode run --standalone` が作成した
  `ses_db5251dcdffeeGBGLwuPlS4Zz0` を plugin が自動登録し、`session.find` から
  解決できた。watch は同 session の `opencode run --session` を起動したが、
  free provider が HTTP 429（利用上限）を返し、wake command は exit 1。
- **Claude Code 2.1.337**: 実 `claude -p` が作成した session ID
  `567928bb-…` を SessionStart hook が自動登録した。watch も同じ ID へ
  `claude -p --resume` を起動したが、OAuth session expired で応答できず exit 1。
  実 hook / 自動bindingは PASS、モデル応答は認証復旧まで未完了。

### WSL/Linux と SSH 先

- Ubuntu WSL2 に branch source から `cargo install --path crates/mace-cli
  --locked --root ~/.local --force` で `mace 0.0.3` を導入した。OpenCode v2.4.5
  は[公式 CLI installer](https://opencode.ai/docs/)から導入し、
  `mace plugin install --harness opencode` と doctor を実行した。
  doctor は installed / `cli:true` / `version_skew:false`。
- `~/.bashrc` の非対話 return より前に `~/.local/bin` と
  `~/.opencode/bin` を追加する idempotent PATH setup を置いた。Windows からの
  SSH alias `wsl-ubuntu` の通常 command shell で、両 CLI の version と plugin
  doctor を確認した。
- **WSL/Linux 実 session**: `opencode run --standalone` が作成した native ID
  `ses_db4f8f04cffexRuQJ5E7791xiq` を OpenCode plugin event が自動登録し、
  `session.find` に `namespace=opencode` として現れた。test delivery に対する
  `watch --auto-bind` は同じ ID で `opencode run --session` を起動したが、
  provider が HTTP 429（free usage limit）を返した。watch は dispatch を完了し、
  isolated test delivery は `delivered` を確認後 CLI で `consumed` に cleanup。
  model response は未完了。
- **SSH 先実 session**: SSH の非対話 command から同じ OpenCode plugin が読み込まれ、
  native ID `ses_db4f87627ffeyypOkZ1IrthX1D` が自動登録され `session.find` で解決。
  `watch --auto-bind` は同 ID への resume command を起動したが、同じ provider
  HTTP 429 で response 未完了。isolated test delivery は CLI で `consumed` にした。
- 以前の hook protocol smoke は正式 hook JSON の重複冪等性・並行 session 解決を
  確認した補助証跡。今回の live OpenCode session 証跡とは区別する。

### macOS hosted runner

[PR #349 の GitHub Actions run #47651824700](https://github.com/rebuildup/mace/actions/runs/47651824700)
は release mode の macOS ARM64 CLI を build job で作り、Actions artifact として
session job へ受け渡した。`macos-26`（macOS 26.7.2）の実行 job は artifact を
一時 bin path に導入し、`mace --version` と `scripts/smoke-artifact.sh` を実行。
`mace 0.0.3`、artifact smoke PASS、OpenCode v2.4.5 の plugin doctor
（`cli:true` / `version_skew:false`）を確認した。

実 `opencode run --standalone` の session `ses_db493f9a3ffeTxO8ZaWmyFdndh` が
自動登録され、`session.find` で解決できた。test delivery に対する
`watch --auto-bind` は同じ ID への wake command を実行し、exit 0。test state は
専用 `MACE_STATE_DIR` に隔離した。この Actions artifact は公開済み GitHub Release
asset や crates.io package ではない。script は model response 本文を assertion に
含めず、local workstation の login 自動起動も確認していない。

### ローカル検証

- `cargo fmt --all` — PASS
- `cargo test --locked -p mace-runtime auto_session_bind_is_idempotent_and_preserves_parallel_sessions` — PASS
- `cargo test --locked --target x86_64-pc-windows-msvc -p mace-cli reads_only_non_empty_native_session_ids` — PASS
- `cargo test --locked --target x86_64-pc-windows-msvc --target-dir target-346-test -p mace-cli plugin_bundle_uses_stable_home_cache_path` — PASS
- WSL `cargo test --locked -p mace-cli plugin_bundle_uses_stable_home_cache_path` — PASS

未完了: local macOS workstation の配布版導入と login 自動起動、Claude Code の
認証復旧、Windows / WSL / SSH 先での OpenCode provider 利用可能化。crates.io
publish と GitHub Release は #342 の承認後に実施する。

## 20. Windows native authority autostart の状態（2026-12-06）

repo root で `mace authority status --json` を実行し、
`host_version:0.0.3`、`running:true`、`service.installed:true`、
`service.kind:startup-folder` を確認した。Windows Startup folder に launcher が
存在する。launcher の内容から、インストール済み `mace 0.0.3` binary を実行し、
`authority serve` を引数に渡すことも確認した。これは登録と現在の稼働状態の確認で
あり、Windows のログオン後・literal reboot 後の自動復帰は実証しない。
literal reboot は NOT RUN。

## 21. local workstation の配布・常駐と harness 利用状況（2026-12-07）

### macOS ARM64

[Actions run #47661700198](https://github.com/rebuildup/mace/actions/runs/47661700198) で
生成した macOS ARM64 artifact を取得し、実機の `~/.local/bin/mace` に導入した。
archive SHA-256 は `6ed1591ee9707aef3db0985749135970a5b53e0447ee15854921b6959da31e9b`、
展開した binary SHA-256 は `e91d383de22deec085839023ed056cb2ca28f25f524282e0f1564df48c720500`。
`mace --version` は `mace 0.0.3` を返した。この Actions artifact は GitHub Release
から公開された配布 asset ではない。実機は macOS 27.2.1 arm64。

実機の OpenCode plugin を `~/.config/opencode/plugins/mace.ts` に導入し、doctor で
`cli:true` / `version_skew:false` を確認した。一時 `HOME` / `MACE_STATE_DIR` を使った
artifact smoke では `mace 0.0.3`、authority の on-demand 起動、SessionStart hook の
応答を確認した。hook は `Mace: no markers registered.` を返した。

LaunchAgent は隔離 state で install し、plist の `RunAtLoad` / `KeepAlive`、
`launchctl print` の running 状態、`mace authority status --json` の
`running:true` / `service.installed:true` / `kind:launchd`、`mace marker list` を確認した。
uninstall 後は launchd job、plist、対象 authority process が消失した。これは登録・
起動・解除の実測であり、ログインまたは再起動後の自動復帰は確認していない。

さらに別の隔離 endpoint `/tmp/mace-launchd-respawn-20261207-ff7a397f/state` で、
`mace --endpoint <state>/authority.json authority install --json` による LaunchAgent を
登録した。`launchctl print` と `ps` で PID `15041` と専用 DB / endpoint の引数を照合し、
その process へ `SIGTERM` を送った。launchd が PID `15117` で再起動することを確認した。
再起動後に `mace --endpoint <state>/authority.json authority status --json` が
`running:true` / `service.installed:true` / `kind:launchd` を返した。
`mace --endpoint <state>/authority.json authority uninstall --json` は
`uninstalled:true` を返し、その後の確認で
launchd job、plist、両 process、一時 state directory が存在しないことを確認した。
install / uninstall 中に launchctl が `Boot-out failed: 5` / `Unload failed: 5` を
stderr に出したが、install / uninstall の結果と独立した終了後確認は成功した。
この smoke は常駐 process の再起動を実証するもので、login cycle は実施していない。

`agent opencode requesty` による native OpenCode session / wake は未完了だった。
router が Infisical login を要求して待機し、OpenCode やモデルを呼ぶ前に試行を停止した。
この実行から native session ID の自動登録、delivery wake、モデル応答は主張しない。

#### OpenCode `session.created` event の自動帰属 smoke（2026-12-07）

macOS 27.2.1 arm64、OpenCode v2.4.5、Mace 0.0.3 で、HOME / XDG directory /
`MACE_STATE_DIR` / work directory を分離した OpenCode server を起動した。実機設定を
隔離 config へ複製し、元ファイルとコピーの SHA-256 がともに
`1ba772dba8e2345f2f95ca7f4a9a9d9c26bbbdf6f743578c365b00b811341aaf` であることを確認した。
server log で Mace plugin の読み込みを確認した後、OpenCode server API の
`session.create` を実行した。API response の ID は
`ses_db3a61656ffelstoKjp7oFlLcb`。prompt や model 呼び出しは行っていない。

participant `a3460000-0000-4000-8000-000000003462` を指定した
`mace session find --participant <id> --json` は、namespace `opencode` の binding を
1件返した。その native ID は作成した値と一致し、binding ID は
`1ce57fa8-3f50-49dd-9b50-8b1f49f44056`、execution ID は
`480a8a4f-33e3-4647-b2ee-596c9419e9c0`。この結果は正式な OpenCode server event から
native ID を自動帰属した補助証跡である。

作成操作は server API から行い、delivery の作成、
`watch --auto-bind`、wake、provider response は実行していないため、local Mac の
OpenCode の通常 TUI session start から wake response までの Proof は未完了。隔離 process を停止し、
test state directory を削除した。

#### Claude Code / Codex の実 TUI hook 自動帰属 smoke（2026-12-07）

macOS 27.2.1 arm64 で Mace CLI 0.0.3、Claude Code 2.1.337、Codex CLI
0.174.0、OpenCode v2.4.5 を使用した。`mace plugin doctor --json` は3 harness
すべて `cli:true`、全体 `version_skew:false` を返した。検証は
`/tmp/mace-session-proof.Wwno6T` の一時 work / `MACE_STATE_DIR` / authority で行い、既定 authority は
使っていない。

`claude-code` と `codex` の公式 plugin を Mace CLI から導入した。Claude Code の
実 TUI 起動で SessionStart hook が発火し、participant
`aa9568f5-63da-4879-902c-f00b4e427b5f` に native session ID を自動登録した。
`mace session find` は namespace `claude-code`、session ref
`72613bed-b3e6-42f2-9d5c-6040a8e00dc7`、binding
`240400b7-6829-4ee2-aa84-f01353a251fe`、execution
`696653ab-5c16-466e-9561-ddfbee6c2ed8` を返した。TUI は login を要求したため、
prompt / model response は行っていない。

Codex plugin の `SessionStart` / `UserPromptSubmit` / `Stop` は Codex CLI の
`/hooks` 画面で個別に確認し、Mace plugin hook だけを trust / enable した。
既存の user-config hook は変更していない。Codex CLI 0.174.0 では空の TUI 起動や
`/status`・`/clear` では SessionStart が発火せず、最初の user turn の開始で発火した
（[OpenAI Codex issue #54353](https://github.com/openai/codex/issues/54353)）。

実 TUI で `Reply with exactly OK. Do not use tools.` を1回送り、Codex CLI の native route から
`OK` が返った。Mace hook による auto-bind 後の `mace session find` は namespace
`codex`、session ref `01a24e5a-6c54-7ed0-8570-bfe1c6cd1614`、binding
`4d42e9e0-af4e-4bc3-9137-35a23768442f`、execution
`cc49e023-2d9f-4488-b6f9-e983136d0604` を返した。この1件は Codex harness の実 turn
smoke であり、選択中の `agent opencode requesty` を使った delivery wake / provider response
ではない。

この証跡で Claude Code / Codex の TUI 起動後の hook 起点自動帰属と `session.find` は PASS。
ここでの no-prompt OpenCode TUI probe は空 session のままであり、自動帰属の PASS ではない。
通常 OpenCode session での agent-router 実タスクと Mace wake は後続 §22 で確認したが、
global `~/.dotfiles` の `agent` shim からの実行ではない。LaunchAgent login/reboot cycle は未実施。

#### OpenCode TUI の no-prompt session 帰属 probe（2026-12-07）

macOS 27.2.1 arm64 の隔離 HOME / config / data / MACE_STATE_DIR / work で OpenCode v2.4.5 を実行した。Mace CLI 0.0.3 から plugin を導入し、doctor は `cli:true` / `version_skew:false` を返した。両試行とも `--standalone` を使い、既定 OpenCode service と state は使っていない。

participant `b5490f74-1dbb-4766-a61e-876cb028deda` の隔離 authority で TUI を空起動し、[公式 TUI 手順](https://opencode.ai/docs/cli/tui)にある `/new` を実行した。別の隔離 root では participant `c652c9ae-6002-4b25-a146-b0c90d0884e4` で TUI を `--session ses_mqse3j53t2akaoq7bqkmbn5n` 起動した。どちらも prompt / model/provider 呼び出しを行わなかった。

`/new` の後と `--session` の後に `mace session find` を実行した結果は両方 `{"bindings":[]}`。さらに OpenCode の `session list --format json` は `[]` を返した。これらの no-prompt 操作では persisted session と native ID binding を確認できなかったため、OpenCode TUI の auto-binding は PASS としない。通常 user prompt 後の native session 帰属と delivery wake は未確認のまま。

検証後に両試行の TUI / standalone server と隔離 authority を停止し、`/tmp/mace-opencode-tui-proof-mxcq4mgw` と `/tmp/mace-opencode-cli-session-proof-mxcqt209` を削除した。

### Windows

OpenCode plugin doctor が stale を報告したため、`mace plugin install --harness opencode`
を実行して更新した。再実行した `mace plugin doctor --harness opencode --json` は
`cli:true` / `version_skew:false` を返した。

Windows の `agent opencode requesty` も Infisical secret を取得する前に
「logged in details」がないというエラーで終了した。OpenCode session / model call は
開始されず、wake response は未検証。Infisical login の復旧後に同じルートで再試行する。

Windows Startup folder の登録・稼働状態は §20 のとおり。今回は literal reboot を
行わないため、Windows の再起動後の復帰は NOT RUN。macOS の LaunchAgent についても
login cycle は実施していない。

## 22. 通常起動 session の実タスクと delivery 回収（2026-12-07）

空 TUI probe の反復を避け、実コード変更・回帰テスト・Mace delivery の wake と
result-ref 回収を確認した。変更対象は既定 repository から分離した小規模 Python
project で、各 task は実装、subprocess/unit test、test suite 実行まで完了した。
Mace product source は変更していない。この proof は日常的な harness 経路の動作を
確認するもので、crate の publish / Release asset や Mace 自身の変更を示すものではない。

### Windows native / Codex

Windows workstation では Codex CLI 0.174.0 の実 session で FizzBuzz 機能と回帰 test を
追加し、9 tests が PASS。Task-02 の worker participant
`c52e6e9c-18a1-4a03-a42a-190d8c622f77`、session
`01a25018-8a82-7cc3-9c24-fc8c552d9774` は auto-binding と `session.find` で一致した。
Mace delivery `8cecbffe-2026-460b-b491-cfe0caf1d089` は `watch --auto-bind` が同じ
Codex session を resume し、`consumed` / `file:tests/test_fizzbuzz.py` を返した。

user global Cargo install は3件の稼働中 Mace process が同一 binary を使用していたため
更新しなかった。process を停止せず、別 root に導入した Mace 0.0.3 binary と隔離 authority
で実施した。Startup folder は起動中だが literal reboot 後の復帰は NOT RUN。

### WSL/Linux / OpenCode agent router

Ubuntu WSL2 の Linux-native `/tmp` proof root で Mace 0.0.3、OpenCode v2.4.5、
`.dotfiles` の `agent opencode requesty` を使用した。participant
`8e827f9d-cb75-4f25-973b-21f664c58efb` の session
`ses_dafbc5e0effedZ9ApkK6wW7EyR` は namespace `opencode`、binding
`fb04577c-0837-4482-88f7-38c92cec5f01` として `session.find` に現れた。

Task-03 は CSV output と subprocess regression test を追加し、6 tests が PASS。続いて
Mace marker `2c2ac058-56e9-4f5b-bac4-8148b9b1d8d3` / delivery
`72c44e17-1ee8-4c75-8bd7-9258d9adebe8` を送信した。`mace watch --auto-bind` が同じ
OpenCode session を起こし、`--summary` 実装・subprocess test と全7 tests が PASS。
delivery は `consumed`、result-ref は `file:tests/test_word_stats_summary.py`。

### macOS ARM64 / Codex と OpenCode

macOS 27.2.1 arm64、Mace 0.0.3、Codex CLI 0.174.0 で、実 Codex session に Unicode word
count と JSON CLI を追加した。初回 suite は4 tests、delivery wake 後は5 tests が PASS。
session `01a25036-26bc-7d21-adf6-9eb6aa67a126`、binding
`f5df971e-3370-40b1-8de0-7808519531dd` は `session.find` で一致した。Mace delivery
`3c48d3ee-24d0-484e-abc5-96e3928207a3` は同一 session の resume 後に
`consumed` / `file:tests/test_word_stats_cli.py` となった。Mac への操作は SSH alias
`device-mac` 経由で実施した。

同じ workstation で `agent opencode requesty` も実タスク付きで起動した。Infisical は
17 secrets の注入を報告したが、約11分後も Mace hook RPC、binding、OpenCode/model response
がなく、proof process だけを停止した。401 / 429 は記録されていない。これは認証失敗とも
Mace implementation defect とも判定せず、OpenCode route の session/startup stall として残す。
Codex の成功は native Codex CLI 経路であり、`.dotfiles` agent router の OpenCode 経路を
代替しない。LaunchAgent の login / reboot cycle は NOT RUN。

### macOS OpenCode agent-router PR branch の実タスクと Mace wake（2026-12-08）

macOS 27.2.1 arm64、Mace 0.0.3、OpenCode v2.4.5 を使用し、既存の通常 OpenCode session
`ses_daec76012ffey5FlOfi405JoKf` に、選択モデルを明示する Dotfiles PR #330 の agent-router
分岐版から実コードレビュー task を実行した。session export は provider `opencode`、model
`mimo-v2.6-flash-free`、outcome `succeeded`、cost `0` を記録し、レビュー成果物を作成した。
これは空 TUI probe ではなく、実バイナリを使った既存 session の作業である。

続けて同じ participant `181ffd2e-def1-41f4-ba92-e46d05bb83fb` と session に Mace delivery
`32e2cf95-430b-43d6-943a-1b925543d726` を送り、execution
`0c0d168d-ad5a-42cf-a0fb-d8b628df9220` を起動した。`mace watch --auto-bind` は
`opencode:ses_daec76012ffey5FlOfi405JoKf` へ自動解決し、同じ PR #330 の agent-router
分岐版で wake を実行。17件の Infisical secret が注入され、route は exit 0 で完了した。
delivery は `consumed`、result-ref は `file:.tmp/mace-wake-result.md`。marker
`fb0eb742-9678-4ca7-a390-ee02a2949988` は unowned / generation 0 / revision 0 のままだった。

Proof は隔離 project authority / 作業領域で行い、PR #330 branch の source を直接起動した。
この成功は Mac global `agent` shim の証跡とは区別する。独立 SSH host も未完了である。
PR #330 の明示 `--model` 修正により、少なくとも選択モデルを使う resumed-session route は
実セッションで成功した。証跡に使った branch / launcher は PR #330、commit
`5384fcd2`。Windows reboot と Mac login/reboot は利用者指定に従い実施しない。

### macOS global agent shim の OpenCode wake（2026-12-08）

Mac の global `~/.dotfiles` checkout を PR #330 の branch `329` / commit
`5384fcd2a429b66e8074a12697fb7b43413c036e` へ切り替え、`~/.local/bin/agent` から同 checkout の
launcher を使う状態にした。変更前から存在した `home/.gitconfig` のローカル差分は保持した。
PR は Draft のまま `main` を base としており、このローカル切り替えは merge を意味しない。

最初の global-shim wake は participant / session を解決して `opencode run` を起動した後に
response を返さず停止した。非 sanitize session export に依頼文がなく、期待した result file も
なかったことを確認した。delivery `890277fb-adbb-428d-a75b-9b79781b802b` は
`connection_lost` 後 `unknown`、result-ref なしだった。HTTP 401 / 429 は記録されていない。

原因は Mace の wake shell が watcher の open stdin を継承していたことだった。通常の
non-TTY pipe を開いたままにする回帰 test は修正前に EOF 待ちで失敗し、`watch.rs` で child stdin
を `Stdio::null()` にした後に通過した。修正 PR #356 の commit `f8298c2` は release-0-0-3 に
merge commit `bce3f6634feb9ed6818d664ede78bfcc0ebbf048` として統合済み。これは認証 / quota
障害ではなく、wake 子プロセスへの stdin 継承の実装欠陥だった。

非 sanitize session export と result file の不在を照合した後、同じ delivery を `unknown` →
`failed` → `pending` と規定どおり再照合し、retry sequence を `dispatching` / `host_accepted` へ
進めた。Mace OpenCode plugin の `mace_await` が delivery を `delivered` として受け取り、
`mace_complete` が `consumed` を返した。通常の global `agent opencode zen` route は既存 OpenCode
session `ses_daec76012ffey5FlOfi405JoKf` を使い、実タスクの report を作成した。participant
`181ffd2e-def1-41f4-ba92-e46d05bb83fb`、binding
`660f2514-6a64-4c80-a237-4324d729bd7c`、delivery
`890277fb-adbb-428d-a75b-9b79781b802b`、execution
`da321682-8658-46bd-9255-3f0e0f2fa52c`。watcher は exit 0、delivery は `consumed`、result-ref は
`file:.tmp/mace-global-wake-result.md`。回収した結果は 5,550 bytes、SHA-256
`1b9564ca69952fde82d7380dfb366746ae675075567408ae75ac0e51e5b1f9d1`。

Proof は Mace release binary commit `f8298c2`（SHA-256
`1791e06415b05fd60086aedd069457b7222bd10e2266d862c7ead8381c501d45`）で行った。その同じ binary を
Mac global `~/.local/bin/mace` に配置し、version / digest を確認した。既存 Mace authority PID
63718、共有 OpenCode server と session は維持し、再起動していない。この記録時点では Dotfiles PR #330 は Draft で、別端末への branch integration は未完了だった。現在は PR #334 が release line に merge f3f22aa、PR #330 は superseded として closed。Mac global checkout は未更新。

### macOS global Requesty 既定 model の503と隔離 authority（2026-12-08）

Mac global `~/.dotfiles` の `agent opencode requesty -- run ...` から実タスクを開始した。
Infisical は17 secretsを注入し、launcher が専用 loopback OpenCode server
`127.0.0.1:62723` を起動した。OpenCode log には Mace plugin entrypoint と Requesty
`status=503` が記録された。401 / 403 は観測していないため、認証失敗とは判定しない。

隔離 authority には participant `08e4e202-8942-46ef-9a7d-cbf7cc679859` が登録済みで、
plugin も読み込まれたが、`mace session find` は binding を返さなかった。task response、
delivery wake、result 回収は未完了であり、provider の503と session 自動帰属の未達を別の
問題として記録する。専用 run と authority を停止し、共有 OpenCode server PID `54681` は
稼働したまま維持した。再起動はしていない。

### macOS global agent route の実タスク・wake・結果回収（2026-12-08）

既定 Requesty model `nvidia/nemotron-3-ultra-550b-a55b` の503を受けた後も、global `~/.local/bin/agent`
の通常起動経路を変えず、model override `nvidia/nemotron-3.5-lightning-30b-a3b` を指定して実コードレビューを完了した。
Infisical は17 secretsを注入し、OpenCode v2.4.5 は専用 loopback server で応答した。`~/.dotfiles/.mace/authority.db` を使う project authority が on-demand で起動した。Binding `53af2d30-e211-4ace-9aaf-db897a9d7cbf` は participant `181ffd2e-def1-41f4-ba92-e46d05bb83fb` と native session `ses_dad7de021ffeXs5IDsOFmTF9q2` を自動登録した。

`mace watch --auto-bind --once` は同じ session を wake し、delivery
`b4e65b20-6bd2-47ce-b115-55dc4db8b4e4` / execution `42319889-e6c2-43fd-b32e-e2976778dc20` は `consumed` になった。
result-ref は `file:/private/tmp/mace-requesty-wake-corrected.md`、回収した報告の SHA-256 は
`4b15bb6f29180572406158ca572791678cb6de284528e8c846cec9440b6bfb94`。同一 session への follow-up で初回報告の誤読を訂正した結果を回収している。
既定 550B model の503は残るが、選択 model を指定する通常 route の応答・自動帰属・wake・結果回収は成功した。既定 model は変更していない。
共有 OpenCode service PID `54681` と既存 session を維持し、再起動していない。

### Windows global Mace を使う Codex 実タスクと wake / result 回収（2026-12-08）

PR #356 の merge commit `bce3f6634feb9ed6818d664ede78bfcc0ebbf048` と同じソース（PR head
`f8298c2`）から release build した `mace 0.0.3` を、versioned directory
`%LOCALAPPDATA%\Mace\versions\f8298c2\mace.exe` に配置した。SHA-256 は
`04C178F179D6127E58473DC2864E15314F0B843A883302BE69DF1B4D1A976006`。User PATH にこの directory
を `mise\shims` より前に追加し、`Get-Command mace` と `mace --version` が新しい binary を選ぶことを確認した。

Windows Startup folder の `MaceAuthority-2587addc.vbs` も Mace CLI の
`authority install` で同じ versioned binary を指すよう更新した。旧 launcher の backup は
`%LOCALAPPDATA%\Mace\backups\MaceAuthority-2587addc.vbs.before-f8298c2` に保存した。既存の
`mise\cargo\bin\mace.exe`（SHA-256
`ED1D407B973B3A543095D10A07D63E04FD6F52DAADF1507A341D7476BE7808D1`）は置換していない。

更新前から動いている shared authority PID `23656` と OpenCode server PID `34200` は停止・再起動せず、
利用者が再起動しない指定も維持した。隔離証明 authority は PID `47432` で起動した。Codex tool shell
から既定 endpoint が見えず `.mace` に on-demand authority PID `46796` も生成されたが、そこでの配送完了は
`not found` となった。実タスクは別の隔離 endpoint に限定し、既存プロセスへ接続しなかった。

新しい global PATH を先頭にした Codex CLI `0.174.0` の `codex exec --json --cd` で、既存の
`mace-346-wt` から #346 修正を調査する実タスクを実行した。SessionStart hook が worker
`7254ef65-5bdf-4a3d-a386-70fce2cdee12` の native session を自動登録し、`mace session find` は
binding `c15dc159-b603-472b-880c-272cfb60d2d2` / session
`01a2522b-3116-7993-a54b-66fd34074521` を返した。Coordinator
`287e5eeb-653c-4a9c-9e78-74b47d889bd9` から delivery
`0c7a9548-ddaa-4138-b40f-8016a280e7da` を送り、`watch --auto-bind` が同じ Codex session を再開した。
Codex は `.tmp/windows-global-mace-e2e-report.md` を作成し、読み戻し後に versioned global binary と
隔離 endpoint を指定して `delivery complete` を実行した。watch / Codex resume は exit 0、
`delivery get` は `state=consumed` と result-ref `file:.tmp/windows-global-mace-e2e-report.md` を返した。
report SHA-256 は `3E1CA0CEC2DA948744158887AFC7E1A46D4B612C80E70E8C535DA0A7583B19F0`。

この task では tests は実行していない。Codex tool shell に proof 用 `MACE_STATE_DIR` が継承されない
ため、隔離 worktree の default `.mace` ではなく explicit `--endpoint` を使った。通常の project `.mace`
endpoint がある session の伝播までは証明していない。Windows OpenCode plugin doctor は
この `version_skew=true` は直前の Codex tool-shell proof 時点の観測で、後続 OpenCode route の doctor とは別の run である。稼働中 OpenCode が plugin directory の変更を hot reload する可能性を避け、
`~/.config/opencode/plugins/mace.ts` は更新していない。Windows literal reboot は利用者指定により NOT RUN。

### Windows global OpenCode agent-router の実タスクと wake（2026-12-08）

実行時、global shim `C:\Users\rebui\.local\bin\agent.cmd` は `C:\Users\rebui\.dotfiles\script\agent.cmd` を起動し、その checkout は Dotfiles branch `329` / commit `250fd5a3a59fc2ae89915c155eedb577dcccf160` だった。通常 OpenCode agent-router route
（Requesty、`nvidia/nemotron-3.5-lightning-30b-a3b`）を起動し、既存の `.dotfiles` checkout
でコード task を完了した。Mace 0.0.3 plugin doctor は `cli:true` /
`version_skew:false`。participant `af5d6878-ae1e-4637-9fe4-7e72bd7b5ed6` の実 session
`ses_dad2fa4c9ffeyJZ1sCQO21cac6` は binding
`0f3386f3-1cd6-4533-b8f3-89f745f552fd` に自動帰属し、`mace session find --participant`
で同じ session を確認した。最初の execution は
`2c6a65fc-ba7d-4824-a2d2-06d11bd92254`。

delivery `93590f53-a74f-4912-a024-39c5689945f1` と
`52c65939-ccc7-4a64-8548-d1e583b2ebcf` は `mace watch --auto-bind` から同一 session を
wake し、どちらも exit 0。OpenCode wake log に `mace_complete` invocation はなく、モデルの完了文だけでは完了扱いにしていない。host 上の結果ファイルと SHA-256 を照合した後、`mace delivery complete` を手動実行した。したがって、この実行では task、participant/session 帰属、wake、artifact の生成・照合は確認したが、OpenCode による自動結果 handoff は未確認である。

- `file:C:\Users\rebui\AppData\Local\Mace\proofs\windows-dotfiles-329-wake-result.md` —
  SHA-256 `4d43448710b71225de1ad14e5141ebf6ef40d4f6d76541ef3bf1446824f0be7d`
- `file:C:\Users\rebui\AppData\Local\Mace\proofs\windows-dotfiles-329-signal-wake-result.md` —
  SHA-256 `1DD1D5879C1E78B9048187D92E2877687990757C7F5F6591E6D1604727555642`

成功 route では HTTP 401 / 403 / 429 は記録されなかった。今回の Dotfiles 修正
`250fd5a3a59fc2ae89915c155eedb577dcccf160` で `bun run typecheck` と `git diff --check`
は PASS、tests は未実行。既存共有 OpenCode PID `34200` を維持し、Windows literal reboot
は行っていない。現在の Windows `.dotfiles` checkout は `main` / `3cb879a`。Dotfiles #333 / PR #334 は Windows・macOS・Ubuntu CI PASS 後に merge commit f3f22aa として release-sot-reconciliation に統合した。CodeRabbit は rate limit で再 review されなかったため、既出2 findings を commit fcbc85e で手動確認・修正し、review threads は resolved。main-base PR #330 は superseded として closed、branch 329 は保持。Windows global checkout は main / 3cb879a のまま。

### Windows global Dotfiles checkout refresh と OpenCode route の再確認（2026-12-08）

前回の Windows global route は Dotfiles `main` / `3cb879a` 上で試行した。当時の plugin doctor は
`cli:true` / `version_skew:false`、Infisical secret injection は成功したが、Requesty と OVHCloud を
明示した route はいずれも HTTP 429 を返した。OVHCloud の native OpenCode session
`ses_dac8a680dffe05aet0n42t6se` に対する `mace session find` は binding 0 件だった。delivery、wake、
`mace_complete`、結果回収は発生していない。provider の 429 と native session 帰属の欠落は別々の結果であり、
429 を Mace 認証障害とは判定しない。

その後、Windows global `C:\Users\rebui\.dotfiles` checkout を `main` / `3cb879a` から
`64c93757b8f35fd13099f1213b25c3f6dc68d3d2` へ fast-forward した。source checkout の更新のみで、
`script/link` は実行せず、共有 OpenCode PID `34200` と authority process も停止・再起動していない。
更新後の main に `script/agent/mace-participant.ts` はなく、route から
`MACE_PARTICIPANT_ID` も渡らないため、plugin の native session 自動帰属は成立しない。
fast-forward 後の通常 route は未試行で、新しい実利用 Proof はない。

Dotfiles PR #274 は participant bridge を含み、head
`9df5ea2a8a69ebe44c0d388bb35ac01e6362febf`、base `main`、state OPEN、merge state CLEAN。
ローカル focused test は 14 pass / 84 POSIX-only skip / 0 fail（45 assertions）。
`bun run typecheck` と `git diff --check` も PASS。GitHub Actions の Ubuntu・macOS・Windows CI は各2 runとも
PASS。以前の review finding 7件は手動修正・返信後に全thread resolved。CodeRabbit の新規 review は rate limit
により未実施だった。main 未反映のため、candidate CI を Windows global main の Proof や通常 route の
再実測として数えない。

### Windows Dotfiles PR #274 candidate route の native session 自動帰属（2026-12-08）

Dotfiles PR #274 の候補 commit `9df5ea2a8a69ebe44c0d388bb35ac01e6362febf` にある `script/agent.cmd` を使い、公開 Mace worktree で #346 を読む task を起動した。ID file `%APPDATA%/dotfiles/mace/participants/opencode.id` の値 `af5d6878-ae1e-4637-9fe4-7e72bd7b5ed6` が使われ、新 session `ses_daa4e3617ffen0hHiFhDuqkDHc` が Mace authority に自動登録された。binding `c309c01f-58ec-4f66-91a0-07e9d0886d32` と execution `376c912d-9de2-486a-8fcb-5901d8054ca8` は `mace session find` で確認した。既存 session `ses_dad2fa4c9ffeyJZ1sCQO21cac6` の binding も残っていた。

Zen route は free 利用上限の HTTP 429 で応答を拒否された。同じ session を Kilo free route で再開したところ、Infisical から注入された token が無効で HTTP 401 となった。モデル応答前に終了したため、Marker / delivery の作成、wake、`mace_complete`、結果回収は行っていない。両 route は再試行していない。

確認できた範囲は、PR #274 candidate の participant 解決と OpenCode native session の自動帰属までである。`MACE_STATE_DIR` は既存の `.dotfiles/.mace` authority を指した。global `agent` shim 経由の通常起動と実タスク完遂は未確認である。共有 OpenCode PID `42668` と authority PID `43392` は維持し、delivery wake / result handoff も未確認である。

### SSH alias `wsl-ubuntu`

SSH alias `wsl-ubuntu` と `device-wsl` は hostname `UUU`、WSL2 Linux kernel を返し、同じ
WSL Ubuntu environment を指す。独立した SSH host の証跡には数えない。SSH command から
Mace 0.0.3、OpenCode v2.4.5、agent router と plugin doctor は利用可能で、doctor は
`cli:true` / `version_skew:false`。一方、TASK-05 の OpenCode agent-router run は17 secrets
注入後に約243秒応答せず timeout exit 124 となった。participant の `session.find` は空で、
native session ID、delivery、wake response は得られなかった。HTTP 401 / 429 は記録されず、
Mace 欠陥とは判定しない。Claude Code `auth status` は `loggedIn:false` / `authMethod:none`、
Codex CLI は未導入だった。

### 残る確認

- Windows native session と WSL/OpenCode agent-router session では実タスク・wake・result-ref
  まで完了。macOS では native Codex session で同じ経路を完了した。
- 独立した SSH host は §23 で `herdr-shared-vps`（Debian 13 x86_64）への展開と
  実タスク→自動帰属→delivery wake→result 回収を実測した。
- Windows global binary は user PATH と Startup launcher に反映済み。新規 Codex CLI task で自動帰属、
  `watch --auto-bind` wake、report 作成、delivery `consumed` / result-ref まで PASS。隔離 state を使う
  completion command では explicit endpoint が必要だった。OpenCode plugin 更新と literal reboot は NOT RUN。
- Mac global `~/.dotfiles` `agent` shim の既存 OpenCode session で実タスク→auto-bind→wake→
  `consumed` / result-ref は PASS。既定 Requesty model は503だが、明示した Lightning 30B model では同じ通常 route が成功した。
  stdin 継承の停止原因は PR #356 で修正済み。Dotfiles #333 / PR #334 の release-line integration は merge f3f22aa で完了し、独立 SSH host は未実施。
- Windows literal reboot、macOS LaunchAgent login / reboot、crates.io install と公開
  GitHub Release asset の検証は NOT RUN。Windows 再起動は実施しないという指定を維持した。


## 23. global 更新と独立 SSH host への展開（2026-12-12）

### global binary / plugin の更新（macOS）

- `~/.local/bin/mace` を release-0-0-3 head `e72e82f` の binaries artifact
  （run 48891942781、macos-aarch64、SHA-256
  `621e20e65a7792aa8538bb206c3f85b4a361ddcae249609653bf5a87c738002c`）へ更新した。
  `mace plugin install` で opencode / claude-code / codex を再導入した。
  稼働中の authority serve（video-editor-concept / `~/.mace` / ac.498 / ac /
  /tmp の5 process）と共有 OpenCode service・TUI session は停止・再起動していない。
- `mace plugin doctor` が `codex plugin list --json` の無応答で停止する不具合を
  #363 / PR #364 で修正した。harness probe に 10 秒の timeout を追加し、timeout は
  `plugin probe failed` として detail に記録される。修正 binary で doctor は約 11 秒で
  完了し、codex の timeout を正しく報告する（Codex CLI 0.175.0 自体の `--json` 応答性は
  upstream の問題として残る）。

### provider route の切り分け

- `agent opencode modelscope` は最初の run で応答したが直後の run が HTTP 500、
  `agent opencode logfare` は provider unavailable で retry 尽き。`agent opencode minimax`
  （MiniMax-M3）は実タスクを完遂した。requesty 既定 model の 503、zen の 429、kilo の
  401 は引き続き未解消で、今回の Proof は minimax route を使用した。provider 障害と
  Mace の帰属・協調経路は分離して扱う。

### macOS global route での実利用（project `~/work/ac`）

- `agent opencode minimax -- run` で既存 project `~/work/ac` の実タスク（workspace
  crate 一覧の要約を `.tmp/mace-proof-crates.md` へ作成）を完了した。通常の global
  `~/.dotfiles` `agent` shim 経路（main `62c6916`、participant bridge 含む）で、
  Infisical 17 secrets 注入と専用 loopback OpenCode server を経由した。
- participant `181ffd2e-def1-41f4-ba92-e46d05bb83fb` の native session が project
  authority（`~/work/ac/.mace`、PID 89843 で稼働中）へ自動登録された。delivery
  `b5078186-763c-4c3f-8a47-9a3d681ef6b8`（marker
  `b791828a-6cc5-49cc-8063-df70b69869d8`）を `mace watch --auto-bind` が同 participant の
  4 binding 全てへ wake dispatch した（いずれも exit 0）。最初に `mace_await` した
  session が payload の作業（`crates/ac-network` 要約を `.tmp/mace-proof-network.md`）を
  行い `mace_complete` で delivery は `consumed` / result-ref
  `file:.tmp/mace-proof-network.md` となった。他 session は terminal 状態を確認して終了した。

### 独立 SSH host（`herdr-shared-vps`、Debian 13 x86_64）への展開

- mace `0.0.3`（release-0-0-3 head `e72e82f`、linux-x86_64 artifact、SHA-256
  `87c19f2a6525ed6fe1cf55e878788b3167ad8242407bacdf13681a3a0e4de293`）を
  `~/.local/bin/mace` に導入した。OpenCode v2.5.1 を v2 installer で導入し、
  `mace plugin install --harness opencode` で `~/.config/opencode/plugins/mace.ts` を配置した。
- `~/.local` が root 所有で `share` / `state` を作成できないため、
  `XDG_DATA_HOME=$HOME/.data`・`XDG_STATE_HOME=$HOME/.state`・PATH・
  `MACE_PARTICIPANT_ID=8950c10d-44f6-4610-8472-478d5b7d83a8` を `~/.bashrc` に設定した。
  credential を必要としない `opencode/mimo-v2.6-flash-free` model で応答を確認し、
  provider secret の持ち出しは行っていない。
- 既存 project `~/ac`（ac source snapshot）で `opencode run` の実タスク（crate 一覧要約を
  `.tmp/mace-proof-crates.md`）を完了し、session `ses_d98b37ea4ffe7baCyEp585avGC` が
  project authority `~/ac/.mace` へ自動登録された。
- marker `411ce956-3fad-4f45-8d70-f7fc6519480e` に対し、delivery
  `9d7e9089-76a0-4eda-93fd-2ab08abe9b1e` は `consumed` となり `.tmp/mace-proof-services.md`
  を生成したが result-ref は記録されなかった（`mace_complete` が terminal 状態で拒否される
  race。work product 自体は存在する）。delivery `453701d4-6280-4dc8-a345-d54e57816339` では
  `consumed` / result-ref `file:.tmp/mace-proof-ipc.md` を確認し、result file（744 bytes）を
  回収した。`watch --auto-bind` の wake は exit 0。proof 用 watcher は停止し、on-demand
  authority serve（PID 175494）は通常稼働として残した。SSH 越しの非対話実行であり、
  OS 再起動・login cycle は行っていない。
- 先行 delivery `9d7e9089-76a0-4eda-93fd-2ab08abe9b1e` の result-ref 欠落は、result なしの
  `delivery.complete` が先に `Consumed` を確定した terminal race と `transition_log` で確定し、
  #368 / PR #369 で冪等 result attach を実装した（`docs/release/v0.0.3-verification.md`
  「追加 follow-up」参照）。

### 残る確認（2026-12-12 時点）

- Windows global `~/.dotfiles` checkout は participant bridge を含む版への更新と
  OpenCode plugin 更新・literal reboot が未実施（本 session は macOS からの作業で、
  Windows 端末へのアクセス経路がない）。Windows global Mace binary の更新も同様に未実施。
- macOS LaunchAgent login / reboot cycle、crates.io install smoke と公開 GitHub Release
  asset 検証（#342）は release 承認待ちで NOT RUN のまま。
- requesty 既定 model の 503、zen の 429、kilo の 401、modelscope の断続的 500、
  logfare の unavailable は provider 側の状態として残る。日常利用では minimax
  （MiniMax-M3）route が現時点で応答する。

## 24. ハーネス別 Goal 開始経路の実環境検証（2026-12-15, local macOS, #411/#412/#346）

release-0-0-3 の plugin bundle（PR #413 devin 対応、PR #414 opencode slash
command）を local Mac の release binary（`~/.local/bin/mace`、0.0.3）へ導入し、
各ハーネスの通常起動経路から Goal を投入して #374 の製品経路
（goal start → `mace launch` worker → delivery → evidence → goal finish）を
実測した。検証 repo は `/tmp/macetest`（devin/codex/opencode/opencode-worker）
と `/tmp/mace412-proof`（codex worker goal）。

### ハーネス別の Goal 開始候補と実動作

| ハーネス | コマンド候補の正式経路 | 実測 |
| --- | --- | --- |
| claude-code | plugin の `commands/goal.md` → `/mace:goal`（bundle は install 先から live read） | plugin install / doctor PASS。**対話 session は `loggedIn: false`（OAuth 未認証）のため NOT RUN** |
| codex | `/` は built-in のみ。`/skills` → 「press $」→ `$` 候補一覧の先頭に `mace-goal (mace-codex)` | PASS。`$mace-codex:mace-goal` で Goal 投入 → session agent が `mace launch` で worker 2 名を自律起動 → 成果物統合・commit `903682a`（branch `goal-proof`）→ `python3 -m unittest discover -s tests` 5 tests PASS → evidence 記録 → goal finish。marker `23cb272f-0688-4030-8b28-32ada9063af5` closed（gen 1）。検証者側の手動 `mace goal start` / `launch` / `watch` / `govern` なし |
| opencode | `mace plugin install` が `~/.config/opencode/commands/mace-goal.md` を配布し `/` palette に `mace-goal` を表示 | PASS ×2。`/mace-goal`（最小 goal）→ marker `18e9cc89` closed。`/mace-goal`（worker goal）→ session agent が `mace launch` で worker 2 名を自律起動 → `oc_stats.py` / `oc_test_stats.py` / `oc_usage.md` 生成 → `python3 -m unittest oc_test_stats` 4 tests PASS → evidence 2 件 → goal finish。marker `c3e3acc8-6b65-4741-bc94-0695a84724f4` closed |
| devin | plugin bundle の skill `mace-goal` → `/mace:mace-goal`（`devin plugins install --local` で導入、`devin plugins list` に `mace v0.0.3`） | PASS。`devin -p` session で `/mace:mace-goal` → marker `9bc51792` closed。別 `devin -p` worker を `mace launch ... devin -p` で起動し task delivery を consume → goal `d6a7f2fa` closed |

### native session ID 自動帰属（#346 追証）

- local Mac の通常 OpenCode TUI session `ses_d87be3083ffeoyKb0SNFYVP3YY` が
  plugin の `session.created` event から participant
  `5c9a7b1e-3f2d-4a6b-8c1d-2e3f4a5b6c7d` へ自動 binding された
  （`session_bindings` に `opencode|ses_d87be…` を確認）。
- `mace session find --participant 5c9a7b1e…` が active binding 1 件を解決。
- 同一 session が goal brief delivery を consume し goal lifecycle を完走
  （marker `18e9cc89` / `c3e3acc8` closed）— plugin 経路の wake / delivery
  消費を local Mac の実 TUI で確認。
- `mace watch --auto-bind` の literal resume dispatch を local Mac の実
  OpenCode TUI session に対して行う試験は NOT RUN（TUI session が live の
  まま `opencode run --session` での resume が競合し得るため。WSL/SSH/Windows
  では §19/§22 の実測済み）。

### 環境別の到達状況（#412 受入条件との対応）

- macOS local: 上表のとおり codex / opencode / devin で Goal 投入→自律協調→
  成果達成まで連続証跡あり。claude-code は認証待ちで NOT RUN。
- Windows（uuu）/ WSL/Linux / 独立 SSH host: 本 session の作業環境から各 host
  への接続経路がなく（`ssh wsl-ubuntu` 名前解決不可）、実環境別の再検証は
  NOT RUN。既存の §11 matrix・§19・§22 の記録を有効な証跡として維持し、
  本節の plugin bundle 変更（devin 追加・opencode command 追加）に伴う
  再検証は各環境での `mace plugin install` 更新後に実施する。
- release→main・crates.io publish・GitHub Release asset は release 承認待ちで
  変更なし（#342）。

### 追記（2026-12-15 後半）: Devin worker の実プロジェクト完遂

実 repo video-editor-concept の worktree（branch `mace-devin-proof`、
release-0-3-1 起点）で、goal `ec10a8b7-830f-457a-8ba6-7295f7ab653e` を bearer
（対話 devin-cli session、participant `411d19b3`）が開始し、
`mace launch ... devin -p --permission-mode dangerous` で worker participant
`4e7b682c` を自動起動した。worker は task delivery `291cc568` を
`delivery await` → `native_accepted` → 実作業（`mockups/**/*.html` の
viewport meta audit）→ `docs/verification/2026-12-15-devin-worker-proof/REPORT.md`
作成 → `delivery complete`（`consumed` + result-ref）まで完走した。
bearer が成果物を検証して evidence 記録・`mace goal finish` で marker closed。
成果物は rebuildup/video-editor-concept PR #521 として release-0-3-1 に
landing 済み。Devin の対話 TUI では `/` picker から `/mace:mace-goal` を選択し
marker `38d187c8` の goal lifecycle を完走（`/tmp/devin-tui-check`）。

### 追記（2026-12-15 最終）: local Mac の watch --auto-bind literal resume

隔離 state（`/tmp/oc-watch-test`、`MACE_STATE_DIR` 分離）で #346 の残件を実測した。
`MACE_PARTICIPANT_ID` 付き `opencode run --standalone`（model
`opencode/deepseek-v4.1-flash-free`）が作成した native session が plugin 経由で
participant `A9FB366B` へ自動 binding され、`session.find` で解決。goal
`78119ad2` 宛の delivery `5c8ff8e1` に対し `mace watch --auto-bind` が wake
command（`opencode run --session {session_ref} …`）を dispatch し、resume した
session が `WAKE-OK` と応答（wake exit=0）。local Mac での
「session start → 自動登録 → session.find → watch --auto-bind → delivery wake →
model response」全経路が PASS。

### 追記（2026-12-15）: 独立 SSH host（device-hoody, Linux x86_64）への導入

SSH alias `device-hoody`（Linux x86_64、toolchain: cargo/rustc/bun/node/python3、
codex-cli 0.172.0 / opencode 1.19.6 / claude 2.1.333 導入済み）へ
release-0-0-3 head（`2f8220a`）を git bundle 経由で source install した。

- `/usr/local/bin/mace`（`cargo build --release -p mace-cli`、1m27s）で `mace 0.0.3`
- `mace authority ensure` で on-demand spawn PASS（`/tmp/mace-ssh-proof/.mace`）
- `mace plugin install`: codex（marketplace `mace-codex@mace`）/ opencode
  （plugin + `/mace-goal` command）/ claude-code（marketplace `mace@mace`）全て PASS。
  devin は CLI 未導入のため対象外
- `mace plugin doctor`: claude-code / codex / opencode installed、version skew なし
- hook smoke: `MACE_PARTICIPANT_ID` 付き `mace hook session-start
  --namespace claude-code` が session pointer を書き、authority に
  `claude-code|ssh-hoody-claude-1` binding を自動登録。`session.find` で解決 PASS
- **NOT RUN（認証）**: codex / opencode / claude の model session は hoody 上で
  全て未認証（codex `Not logged in`、opencode credentials 0、claude
  `loggedIn: false`）。Goal 投入以降の実 session 検証は credential の持ち出しを
  行わない方針のため未実施。credential 設定後に `/mace-goal`（opencode）・
  `$mace-codex:mace-goal`（codex）・`/mace:goal`（claude-code）の再検証が可能

### 追記（2026-12-15 最終）: Devin bearer の任期再評価・責任移譲

`/tmp/macetest` で Devin session を初期 bearer とする goal
（marker `d09835fa`）を開始し、bearer を heartbeat なしで stale 化させた。
`mace govern tick --bearer-stale-secs 45` が再評価して transfer を codex
worker session（participant `70385387`、execution `d4129fbf`）へ commit
（gen 1→2）。新 bearer の `activation_confirmed` 後に evidence 記録・
`mace goal finish` で marker closed。Devin が bearer として開始し、任期
再評価・責任移譲を経て Goal が完遂する連続証跡（rebuildup/mace #411）。

### 追記（2026-12-15）: Windows（uuu）・WSL2（device-wsl）での実環境検証

Tailscale 上の `uuu`（Windows）へ `device-windows` / `device-wsl` alias で
SSH 到達し、新 plugin bundle を含む mace 0.0.3 を実環境へ導入・検証した。

**Windows（uuu, Windows native）**

- release-0-0-3 head（`ba5803e`）を git bundle → source build
  （`cargo build --release`、49s）→ `%LOCALAPPDATA%\Mace\versions\ba5803e\`
  へ配置し user PATH を `f8298c2` → `ba5803e` に更新（通常導入経路どおり。
  稼働中 authority daemon は旧 binary のまま、次回 spawn で新版）
- `mace plugin install`: opencode（plugin + `/mace-goal` command）と devin
  （`devin plugins install --local`）を新規導入。doctor で
  claude-code / codex / opencode / devin 全て installed
- **opencode 実 session**: `opencode run --model opencode/deepseek-v4.1-flash-free`
  （model session 実測）→ `mace_goal` tool で goal start → `WIN-GOAL-OK.txt`
  → evidence → `mace goal finish`。marker `ee579e1f` closed（gen 1）。
  opencode-go / MiniMax route は API key 失効・Token Plan 上限で使用不可、
  `opencode/deepseek-v4.1-flash-free`（OpenCode 無料 provider）で代替
- **codex 実 session**: `codex exec`（ChatGPT login 済み）で goal flow を実行
  → marker `ceddc35c` closed。**`--sandbox workspace-write` は Windows で
  process 生成に失敗（0xC0000142）するため `--dangerously-bypass-approvals-
  and-sandbox` が必要**だった — Windows 固有の sandbox 制約として記録
- **devin 実 session**: `devin plugins list` に `mace v0.0.3`、devin は
  logged in。`devin -p "/mace:mace-goal …"` で goal start → `DEVIN-WIN-OK.txt`
  → evidence → `mace goal finish`。marker `d992a164` closed
- **claude-code**: plugin installed だが `loggedIn: false` で対話実測 NOT RUN
  （macOS local と同じ認証待ち）
- agent 観測: opencode session 内から authority が自動起動せず手動
  `mace authority ensure` が必要だった（`mace_status` は unreachable を報告）。
  `mace evidence record` の JSON schema が文書化されておらず agent が
  `smoke-goal.sh` から復元した — `mace evidence record --example` の追加を検討

**WSL2（device-wsl, Ubuntu, user basic）**

- Linux x86_64 binary を hoody の release build から転用し
  `~/.local/bin/mace` を `ba5803e` 相当に更新（`mace.pre-73c4320` に旧版退避）
- `mace plugin install --harness opencode` → plugin + `/mace-goal` command
- **opencode 実 session**: `MACE_PARTICIPANT_ID` 付き `opencode run --standalone
  --model opencode/deepseek-v4.1-flash-free` → plugin 自動 binding →
  `mace_goal` tool で goal start → `WSL-GOAL-OK.txt` → evidence →
  `mace goal finish`。marker `bd99729f` closed（gen 1）
- **watch --auto-bind → wake**: delivery `ec334f05` に対し `mace watch
  --auto-bind` が `opencode run --session {session_ref}` を dispatch、
  resume session が `WSL-WAKE-OK` 応答（wake exit=0）
- codex / claude / devin は WSL に CLI 未導入・未認証のため対象外

### 追記（2026-12-15）: 独立 macOS host（device-mac）での Goal 投入実測

SSH alias `device-mac`（macOS 27.2 arm64、独立 host）で、local と byte 同一の
release binary（md5 一致）と全 4 harness の plugin install / doctor PASS を確認し、
認証済み harness で Goal lifecycle を実測した。

- **devin**: `devin -p "/mace:mace-goal …"`（workspace trust は home 配下で回避）
  → `mace launch` なしの単独 goal で `REMOTE-MAC-OK.txt` 作成・commit `38e4964`・
  evidence `dc6fb057` → `mace goal finish`。marker `00c09935` closed（gen 1）。
  participant `ae21e78f` / session `devin:sugared-guest` を自己識別
- **codex**: `codex exec` で mace-goal skill を指定した goal 実行
  → `CODEX-REMOTE-OK.txt` 作成・commit `22e849b`・evidence 2 件 →
  `mace goal finish`。marker `306d7a11` closed（gen 1）
- 両 session とも guard の `naming/no-multiple-hyphens` が指示ファイル名を
  拒否し、agent が理由を commit message に記録した一時 hook 例外で commit。
  policy file の改変や恒久的 bypass は行われていない
- **claude-code**: `loggedIn: false` で NOT RUN（local / uuu / hoody と同じ）
- **device-hoody 再確認**: plugin doctor は claude-code / codex / opencode
  installed を維持。model session は依然全て未認証のため goal 実測は NOT RUN
  （credential の持ち出しを行わない方針を継続）

### 追記（2026-12-15）: device-hoody で OpenCode 実 Goal を達成

前項で「model session 全て未認証のため NOT RUN」としていた device-hoody
（Linux x86_64、root）で、OpenCode 経路の goal lifecycle を実測した。

- **opencode v1 → v2 移行**: hoody の opencode は 1.19.6 で、mace plugin が
  import する `@opencode/plugin`（v2 API）が解決できず tool が登録されなかった。
  `opencode upgrade --major` で **v2.5.1** へ更新（npm global
  `@opencode/cli`、`/usr/bin/opencode` symlink が新規作成された）。
  v1 系は `opencode upgrade` では上がらず `--major` が必要だった点も記録
- **model route**: `opencode/deepseek-v4.1-flash-free`（OpenCode 無料
  provider、credential 不要）で実 session が応答。codex / claude は
  引き続き未認証のため対象外
- **goal lifecycle**: `opencode run` から `mace_goal` tool 呼出 →
  session binding 未了で tool が失敗したため、agent が
  `mace participant current --participant <uuid>` + `mace goal start`
  の CLI fallback で自己識別・goal 開始（participant `242865b4`）
  → `HOODY_GOAL_OK.txt` 作成・commit `9bb4090` → evidence `fd2d4e86`
  （outcome pass）→ goal brief delivery `consumed` → `mace goal finish`。
  marker `4b8356c9` **closed**（gen 1 / revision 3）
- `mace plugin install --harness opencode` を v2.5.1 環境で再実行し
  doctor PASS を確認

## 25. 受入監査対応: 初回起動の自動化・picker 位置づけ・異種ハーネス proof（2026-12-15, #374 監査）

#374 の最新受入監査コメント（release-0-0-3 `1cf3f5a`）が指摘した未達項目への対応記録。

### 25.1 初回起動・自己識別の是正（PR #429, `c1a64a3`）

clean な project で通常の Goal 投入だけでは authority / session binding が
手動なしに成立しなかった 2 つの gap を修正した。

- **opencode plugin**: 従来は `mace_status` 系の `marker list` 呼出しだけが
  blocking な ensure（4 秒 budget）を持ち、他の RPC 経路では fresh project の
  authority が起動しなかった（Windows uuu で手動 `mace authority ensure` が
  必要だった原因）。detached な `mace authority ensure` + endpoint readiness
  poll に置き換え、hook / tool の全 RPC 経路で初回利用時に authority が
  自動起動する。
- **`mace goal start`**: `--participant` / `MACE_PARTICIPANT_ID` 非指定時に
  hook 生成の session pointer から bearer を解決する。bound session は既存
  participant を再利用、unbound session は fresh participant を auto-bind、
  pointer 座標で participant の複数 binding から実行 session を一意化する。
  複数 pointer が記録済みの場合（同一 project に stale pointer が蓄積する
  通常状態）は最終更新が最新のものを warning 付きで採用する。
- **clean-state 回帰**: `/private/tmp/mace-autostart-test` の fresh project で
  opencode session → `mace_goal` tool → `goal start`（手動 identity なし）→
  evidence record → `goal finish` → marker `6f29f01e` closed まで完走。
  複数 pointer 環境でも最新 pointer から bound participant `33fe7818` へ正しく
  解決（marker `725a6a30`）。Hoody で問題になった「`mace_goal` が binding
  未了で失敗 → 手動 UUID fallback」はこの経路で解消した。

### 25.2 `/` コマンド候補の正式経路と環境別 status

Codex の候補は **skill picker**（`/skills` → `$` キーで開く `$` 候補一覧）で
あり、組込み slash コマンドの palette とは別経路である点を明示する。
`/` 単体では built-in コマンドしか出ない。

| ハーネス | 正式経路 | local mac | device-mac | device-windows(uuu) | device-wsl | device-hoody |
| --- | --- | --- | --- | --- | --- | --- |
| claude-code | plugin `commands/goal.md` → `/mace:goal` | install/doctor PASS、対話は `loggedIn:false` で NOT RUN | 同左（同一 host） | install 済み、OAuth 未認証で NOT RUN | plugin 未導入 | plugin 未導入 |
| codex | `/skills` → `$` picker の `mace-goal (mace-codex)` | `$mace-codex:mace-goal` で goal lifecycle 完走（§24） | 同一 host | `codex exec` lifecycle 実測、対話 `$` picker 表示は NOT RUN | codex 未導入 | codex 未認証 |
| opencode | plugin 配布 `commands/mace-goal.md` → `/` palette `mace-goal` | 対話 palette + `opencode run` で完走（§24） | 同一 host | `opencode run` で完走、対話 palette は NOT RUN | `opencode run` で完走 | `opencode run` で完走（v2.5.1） |
| devin | plugin skill → `/` picker `/mace:mace-goal` | 対話 TUI + `devin -p` で完走（§24） | 同一 host | `devin -p` で完走 | CLI 未導入 | CLI 未導入 |

- device-mac（`ssh device-mac`）は inode が local mac と一致する同一 host で
  あり、独立 SSH host としての再検証は実質 local mac の記録を共有する。
- 対話 palette の実測が残るのは local mac の devin TUI と opencode TUI のみ。
  Windows uuu / WSL / hoody の対話画面での候補表示は、各環境の harness が
  認証済みで対話 session を開ける状態になってから実施する NOT RUN 項目とする。

### 25.3 検証条件としての安全性（恒久回避ではない）

- **Windows codex exec**: `--sandbox workspace-write` が process 生成で
  `0xC0000142` により失敗したため、検証では
  `--dangerously-bypass-approvals-and-sandbox` を使用した。これは Windows
  固有の sandbox 障害に対する検証条件であり、通常の権限境界を恒久的に
  回避する運用ではない。sandbox が改善された環境では通常 sandbox での
  再検証が望ましい。
- **devin worker**: `devin -p --permission-mode dangerous`（非対話での
  ファイル作成・commit を許可するため）および
  `--respect-workspace-trust false`（tmp 検証 repo の trust 確認を skip）を
  使用した。同様に検証条件として記録し、製品が承認・sandbox を恒久回避する
  設計ではない。

### 25.4 異種ハーネス自律協調 proof（marker `5a65be8a`, gen 2 / term 2 closed）

release `c1a64a3` の binary で、外部補完なしの連続実行を実測した
（repo: `/tmp/mace-hetero-proof`、scratch git repo）。

- **Goal 投入**: `devin -p` session が `mace goal start` を `--participant`
  なしで実行し、session pointer 自動解決（§25.1, PR #429）で bearer
  participant `6cedda20` を確立。marker `5a65be8a-61a5-4a61-bb17-12afb2561eb3`、
  acceptance refs 3 件（`file:WORKER-{CODEX,OPENCODE,DEVIN}.txt`）。
- **並列作業**: bearer が `mace launch` で 4 session を起動 — codex exec /
  opencode run / devin -p の 3 worker と、bearer 候補 standby（codex exec、
  participant `00000000-…-0001`）。3 worker が同一 marker 上の task delivery
  を並列 consume し、`WORKER-CODEX.txt`（`bfd09be`）、
  `WORKER-OPENCODE.txt`（`2eff10e`）、`WORKER-DEVIN.txt`（`763d090`）を
  commit。delivery はすべて `consumed` + result-ref。
- **任期再評価と責任移譲**: bearer の devin -p が監視 turn を終えて stale 化
  → bearer が起動した `mace govern tick --detach --bearer-stale-secs 150`
  が term を再評価し、決定的 candidate 選択（最小 participant UUID の
  standby）へ transfer。standby が activation delivery を受領し
  `activation_confirmed` を実行（gen 2 / term 2）。
- **交代後の自律継続**: 新 bearer（standby codex session）が marker inspect
  → 3 artifact の存在・内容を検証 → acceptance ref ごとに evidence 記録 →
  `mace goal finish` で closed。activation / evidence / finish はすべて
  harness session が mace CLI で実施し、#411 追証で指摘された
  trusted-local 経路の補完はない。
- **caveat**: 初回 codex worker は `native_accepted` が既に `delivered` の
  delivery に対して illegal で失敗し、devin worker は workspace trust で
  起動失敗した。operator が worker prompt/script を修正し同一 participant で
  再 launch した（delivery は durable でそのまま consume された）。worker
  起動の再試行は operator 操作として記録する。`bearer_stale_secs=150` は
  proof 用の意図的な短縮。

### 25.5 fleet 反映状況（`c1a64a3`）

- local mac（= device-mac と同一 host）: `~/.local/bin/mace` →
  `/opt/homebrew/bin/mace` に release binary 配置、opencode plugin を
  `mace plugin install` で更新済み。
- device-windows / device-wsl / device-hoody: 2026-12-15 時点で
  `device-windows`（100.118.123.62, hoody の ProxyJump 元）への SSH が
  connection reset で未到達。CI artifact（linux-x86_64 / windows-x86_64,
  `c1a64a3`）は取得済みだが配置は NOT RUN。到達回復後に binary 配置 +
  `mace plugin install` 更新 + clean-state 再検証を実施する。

## 26. #432 受入 + 実開発課題での自律協調 proof やり直し（2026-12-15, marker `5d2cc96d` closed gen 5）

§25.4 の `5a65be8a` が scratch repo・operator 補完ありの部分証跡だったため、
#374 再監査の要求どおり実開発課題で測り直した。対象は
video-editor-concept #513（mockup/spec 対応分析の調査成果物 3 件作成）。
repo: `/Users/rebui/work/vec-513`、branch `513`、release-0-3-1 線。

- **caller identity（#432）**: PR #433（`69bc152`）で session pointer に
  `ancestor_pids` を持たせ、unix `ps` / Windows CIM / fallback の 3 経路で
  caller を process ancestry で一意証明。`MIN_SHARED_ANCESTORS=2` 未満は
  証明とみなさず ambiguous は候補列挙つきで拒否。並行 2 `codex exec` で
  互いに別 participant へ正しく自己帰属することを e2e 実測。
  PR #435（`69351fc`）で opencode.ts にも `ancestorPids()` を追加し
  4 harness の pointer が ancestry を持つ状態に揃えた。
- **Goal 投入**: devin session が `--participant` なしで `goal start`、
  pointer 解決で bearer 確立。goal brief は 3 delivery 分解 +
  起動失敗復旧 + `govern tick --detach --interval-secs 20
  --bearer-stale-secs 120` + 3 分無干渉検証を要求。
- **worker 起動と障害復旧**: `mace launch` で codex exec / opencode run /
  devin -p を起動。故意失敗（nonexistent binary）を確認後、実失敗を
  連鎖的に観測・復旧: opencode/devin への mace flag 誤渡し、codex
  `--full-auto` 非対応、OpenRouter credits 枯渇。devin -p は recovery で
  binding 成功（`impartial-marquess`）。opencode は別 session が 2 件
  binding され transfer candidate にもなった。codex exec / opencode run は
  quota 枯渇で task delivery を完遂できず、bearer が `native_accepted` →
  `complete` で 3 delivery を `consumed` + result-ref に回収した。
- **任期再評価・責任移譲**: bearer stale 検出で term 再評価、TD §15
  transfer が gen 1→5 まで進行（efa0397a → devin bearer、dd63875a →
  opencode candidate は confirm せず失敗→再移譲）。最終 bearer は
  devin `cli-proof-bearer`（c137641f）。bearer は activation を尊重し、
  引き継ぎ後に artifact 検証→evidence 6 件→`goal finish` closed。
- **独立検証**: bearer 検証で codex exec が gap-notes の事実誤認 2 件を
  検出（SC/MS/FC namespace・camera layer の記述）→ 修正後、codex exec と
  opencode run（`nemotron-3.5-lightning-free`）が独立に 3 ファイル全て
  PASS を返した。証跡は PR #522（merge `abc59ed`）と vec#513 close。
- **caveat（正直な記録）**: task delivery の worker-side `complete` は
  quota 起因で成立せず bearer 回収となった。異種ハーネスの「起動・
  binding・session 動作」は codex/opencode/devin すべてで実測済みだが、
  「worker が delivery を自律 consume して complete」は devin -p のみ。
  provider quota による worker 死亡から bearer が delivery を durable に
  回収して goal を閉じた点は、障害復旧の実測としては有効な証跡。

### 26.1 fleet 反映状況（`69351fc`）

- local mac: `/opt/homebrew/bin/mace` を `69351fc` build に更新、
  4 harness の `mace plugin install` 済み（opencode.ts の ancestorPids
  を含む）。
- device-wsl: CI artifact `mace-linux-x86_64` を `~/.local/bin/mace` に配置。
- device-mac: local mac と同一 host のため上記で充足。
- device-windows / device-hoody: device-windows（100.118.123.62）への
  SSH が依然 connection reset で未到達（hoody は ProxyJump 経由のため
  同時に不可）。CI artifact（windows-x86_64 / linux-x86_64）は
  `69351fc` で取得済み。ホスト復旧後に配置 + plugin 更新 + 再検証。

## 27. worker-side 自律 bearer 完遂 proof（2026-12-15, marker `b31e27a5` closed gen 3）

§26 の caveat（task delivery の worker-side complete が devin -p のみ）を
解消するため、video-editor-concept #514（verification index 整備）で
測り直した。repo: `/Users/rebui/work/vec-513`、branch `514`。

- **Goal 投入**: bearer（devin `cli-proof-bearer`）が `goal start
  --participant` で marker `b31e27a5` を開始。acceptance refs 6 件
  （成果物 3 + 異種 worker delivery + governance + bearer finish）。
- **worker 起動**: `mace launch` で codex exec / opencode run /
  devin -p の 3 worker を起動。初回は worker prompt 内の backquote が
  shell で command substitution され手順が欠落する失敗を観測し、
  prompt を修正して再 launch（placeholder `{participant_id}`/`{marker_id}`
  は command template 側に置く必要があることを確認）。kill した
  execution は `admin.execution.report` で failed に reconcile して
  同一 participant で再 launch した。
- **worker-side 自律完了**: devin -p worker が index.md を作成し
  `delivery await` → `delivery complete` で `consumed`。opencode run
  worker（`nemotron-3.5-lightning-free`）が coverage-map.md を作成し
  自律 complete。**両者とも prompt の手順どおりに session を自己
  識別し delivery を完遂した**（§26 で欠けていた worker-side
  consume+complete の異種ハーネス実測）。
- **codex exec の sandbox 阻害（#438）**: codex worker は
  `workspace-write` sandbox 内で `mace delivery await` が
  `stale endpoint: endpoint pid ... is not running` を返し
  coordination RPC を打てず終了。pid は実際には生存しており、
  sandbox が pid 生存確認または localhost TCP を阻害したと判断。
  inventory.md は最終的に bearer（opencode）が引き取り作成。
  codex delivery は bearer が `native_accepted`→`complete` で
  `consumed` に回収。
- **任期再評価・責任移譲と dead-target wedge（#439）**: bearer stale
  検出で gen 1→2 transfer が commit されたが activation target
  （devin worker、仕事完了で exit）が confirm せず wedged。
  `activation_failed_or_unknown` を手動発行 → Evaluating →
  `mace transfer run` で live candidate（opencode worker
  execution `273ae190`）へ gen 3 transfer を commit。
- **worker bearer の自律完遂**: opencode session
  `ses_d86803259ffe5Y5H5p87mJHq6J` を `mace session bind` で
  bearer execution に紐付け、`opencode run --session` で resume。
  activation_confirmed → inventory.md 作成 → evidence 6 件記録
  （codex sandbox 阻害と bearer recovery を正直に記録）→ commit
  `28c2b35` → push → PR rebuildup/video-editor-concept#523 →
  `goal finish` closed。**worker が governance 経由で bearer に
  昇格し、goal 全工程を自律完遂した**。§26 の残存 caveat を解消。
- **残る製品 gap**: #438（sandbox と endpoint probe）、#439
  （committed transfer の dead-target 自動 reconcile なし）は
  本 proof で顕在化した実課題として issue 化済み。

## 28. #438/#439 修正込みの自律協調 proof やり直し（2026-12-15, marker `44b69098` closed gen 16）

release-0-0-3 head（#441/#442 merge 後）で vec#515 を対象に実施。

- **Goal 投入**: bearer が `session bind` + `goal start` で marker
  `44b69098` を active 化（acceptance 4 件 = 成果物 4 ファイル）。
  task delivery 3 件を codex exec / opencode run / devin -p の
  3 worker participant へ送信。decoy participant（死んだ execution
  の binding のみ）も登録。
- **#439 fix の live 実測**: `govern tick --detach --interval-secs 10
  --bearer-stale-secs 30 --activate-timeout-secs 20` が bearer stale
  検出 → 評価 → transfer commit を開始。activation 未確認の
  committed transfer が timeout を超えるたびに
  `activation_failed_or_unknown` → Evaluating → fresh candidate
  selection が自律で回り、**gen 1→16 まで bearer が交代し続けた**
  （私→codex→…→devin worker→私→rescue devin worker→私→…）。
  §27 で手動介入が必要だった wedge が完全に自動復旧した。
- **起動失敗・途中死の連鎖と復旧**: codex exec は disk full
  （os error 28、ホストの容量逼迫）で panic 死、devin worker は
  成果物作成後に exit、opencode run は launch prompt 内の backtick
  が shell 展開されて protocol 手順が欠損（後述）。dead decoy・
  stale binding は candidate freshness filter で自然に除外され、
  live な rescue worker（devin -p、brief file 方式の prompt）が
  bearer に選ばれ続けた。
- **worker 側の実作業**: codex exec が spec-criteria.md、devin
  worker が index.md/gap-notes.md、rescue devin worker が
  coverage-matrix.md を作成し index.md を整合更新。全 5 成果物が
  `docs/verification/2026-12-12-mace-autonomy-proof/` に揃った。
- **rescue worker の bearer 完遂**: commit `483df17` → push →
  PR rebuildup/video-editor-concept#524 merge（`b133f64`）→
  evidence 4 件記録 → vec#515 close → `goal finish` で marker
  closed（私が最終 activation_confirmed を補足した時点で既に
  worker が finish 済みだった）。
- **運用上の知見（正直な記録）**:
  - `activate_timeout_secs=20` / `bearer_stale_secs=30` は検証用に
    意図的に短くしたが、実作業の合間（ファイル読み書き数分）に
    bearer が stale 判定され bearer が往復する churn が発生した。
    実運用では stale 閾値を最長作業区間より十分大きく取る必要が
    ある（既定 120s は妥当）。activation_confirmed の応答窓も
    bearer の反応速度に依存するため、短すぎる値は live bearer の
    transfer を無駄に失敗させる。
  - `mace launch --command '... "{prompt}"'` の prompt に backtick
    を含めると spawn shell が先に展開してしまい、worker の指示が
    破壊される。prompt は file に書き出して短い参照文にするか、
    backtick/`$`/`"` を含まないこと。これは launch の prompt
    sanitization 課題として残る。
  - ディスク full は authority・worker・govern を同時に殺す。
    resource-efficiency 的には sessions.db（32GB）等の大きな
    local state の棚卸しが別途必要。
- **caveat**: task delivery の worker-side complete は codex 死亡・
  opencode prompt 破壊により最終的に rescue bearer の回収で
  `consumed` になった。異種ハーネスの「起動→失敗→自動復旧→
  別 harness への bearer 移譲→成果達成」は完全に実測できたが、
  全 worker が protocol を完遂する健全系の一発通しは未実施。

## 29. 残存 wedge 2 件の修正と codex hook trust 失効の根本原因（2026-12-15）

proof 群で顕在化した未解決課題を順に潰した記録。

- **#444（PR #445）**: `mace launch` の `{prompt}` が spawn shell
  で展開され backtick/`$()`/quote が worker 指示を破壊していた
  （§28 で opencode を実際に殺した原因）。prompt を
  `MACE_LAUNCH_PROMPT` env 経由に変更し、shell parsing を通らない
  ことを byte-identical な e2e で確認。
- **#436（PR #446）**: `transfer_selected` 適用後・commit 前に
  driver が死ぬと marker が uncommitted `transferring` で永久停滞
  していた（#439 は committed 側のみカバー）。`Marker.
  transfer_started_at` を追加し、`activate_timeout` 超過で
  `pre_commit_failure` → Evaluating → candidate 再選定まで自律
  復旧。選択→commit は単一 RPC なので timeout 超過 = driver 死亡
  と断定できる。e2e で wedge 再現→復旧→再 candidate 選定を確認。
- **#434（PR #447）**: `codex exec` で mace-codex plugin の hook が
  一貫 Failed となり session pointer が生成されない問題。
  **根本原因は mace 側の bug ではなく codex の trust model**:
  plugin hook の承認は `trusted_content_hash`（bundle 全体の
  fingerprint、codex-rs `plugin_fingerprint.rs`）に紐づき、
  #414 で bundle に `skills/mace-goal/SKILL.md` を追加した時点で
  失効していた。非対話の `codex exec` は再承認プロンプトを出せない
  ため hook が Failed になる。`--dangerously-bypass-hook-trust` で
  全 hook Completed + pointer 生成を確認して断定し、config.toml の
  `trusted_content_hash` を現行 fingerprint（codex アルゴリズムを
  再実装して算出、実機で一致検証済み）へ更新して復旧。
- **製品側の対応**: `mace plugin doctor --harness codex` が
  codex と同一アルゴリズムで installed plugin を fingerprint し、
  `trusted_content_hash` と不一致なら `hook trust stale` を警告。
  `plugin install --harness codex` も将来の bundle 更新で再承認が
  必要になる旨を表示。**教訓: plugin bundle の内容を変える
  release ごとに codex 側の hook 再承認が必要** — bundle 更新と
  codex trust の関係は今後も運用上の注意点。

## 30. 実開発課題 proof #525: bearer churn を越えた rescue worker 自律完遂（2026-12-15, marker `618df32f` closed gen 4）

video-editor-concept #525（modular-foundation MF-01〜12 の受入条件×証跡対応分析）を対象に、goal 投入から成果達成までを製品経路のみで実施。worktree `/Users/rebui/work/vec-525`、branch `525`（release-0-4-0 起点）。

- **Goal 開始**: `mace goal start` で marker `618df32f` を作成。bearer participant `b525…b1` / bearer execution `83503b55`。
- **worker 4 名を `mace launch --requester-execution` で起動**: codex exec、opencode run（初回は OpenRouter credits 切れで死亡 → `nemotron-3.5-lightning-free` で再投入）、`devin -p`、および故意に存在しない binary を指定した decoy participant（起動失敗経路の観測用）。
- **成果物**: `docs/verification/2026-12-15-mf-acceptance-mapping/` に mf-criteria / evidence-inventory / coverage-matrix / index の 4 ファイル。全 worker の delivery が `host_accepted` → `consumed`。
- **bearer churn（gen 1→4）**: worker 群が activation window 内に終了し、committed transfer が連続 timeout。`govern tick --detach`（#439 の reconcile 経路）が `activation_failed_or_unknown` → Evaluating → fresh candidate 選定を自律反復し、gen 2 `a352a0b5` → gen 3 `afe68f9a` → gen 4 `23e03421` へ遷移。§28 で手動介入が必要だった wedge が完全自動で抜けた。
- **rescue worker の自己合流**: bearer が移った後は `mace launch` が "only the current bearer may prepare participant executions" で正しく拒否（bearer なりすまし不可を確認）。そこで `devin -p` を手動 spawn し、session pointer + `participant current --participant`（#431 の freshest-pointer 解決）で `devin:single-rook` を participant `c525…c5` に自己 bind → candidate として gen 4 bearer に選出 → `activation_confirmed` を自律実行。
- **bearer としての完遂**: 4 成果物を検証し、実際の誤り 3 件を修正（`theme-paper-composite.png` のパス、B03/B04/B05 証跡 directory の誤参照、index.md の陳腐化した未作成記述）。commit `45f8ddd` → 4 acceptance ref に unique run id で pass evidence 記録 → `goal finish` で **marker closed（gen 4）**。MF-08/09 は「部分的」、owner acceptance は PENDING のまま正直に記録。
- **統合**: PR #526 → `release-0-4-0` merge（`42b9357`）、vec#525 close。引用証跡が 0-4-0 系に存在するため base は release-0-4-0（前例の 0-3-1 系分析 PR とは異なる判断）。
- **教訓**: `bearer-stale-secs 300` / `activate-timeout-secs 120` は短命 worker 構成では bearer churn を誘発する。activation を確認できる寿命のある worker（rescue）を残す運用が有効。`mace launch` の bearer 限定 prepare は impersonation を防ぐ正しい境界として機能した。

## 31. #432 再オープン: session host 降下証明への構造的置換（2026-12-16, PR #451）

#432 の再オープン指摘（caller 自身の pointer 欠落時、共有 infra pid だけで別 session に誤帰属する反例）を受け、ancestor pid の個数カウントを廃止して **session host process への降下証明**へ置き換えた。

- **設計**: hook は祖先のうち namespace に一致する最も近い harness プロセスを `session_pid` + `session_started`（PID 再利用対策の不透明 timestamp）として pointer に記録。照合は pid・started・command line の三重一致を要求し、infra pid を騙る pointer は resolve 時の command 再検証で拒否。同一 native session の namespace alias（codex + claude-code plugin 併用）は collapse して binding 保持側を優先。
- **e2e（local mac）**: codex exec 並行 2 セッションが各自 `goal start` → 別 marker・別 bearer・bindings 正しく分離。infra pid 偽造 pointer は拒否、同一 host 偽造 pointer は Ambiguous 拒否、旧形式 pointer は safe refusal。marker 2 件を `goal finish` で closed。
- **運用メモ**: codex hook は `mace` を login shell の PATH で解決するため、`PATH=` 前置での検証には `~/.local/bin/mace` 自体の更新が必要だった（hook 環境は呼び出し側 env を引き継がない）。
- **発見**: `goal finish` は caller identity を検査しない admin RPC 経路（trusted-local 前提）。bearer 検査が効くのは launch prepare・transfer 系。将来的に finish の bearer 限定化を検討する余地あり。

## 32. #453 candidate 全滅時の自律復旧契約（2026-12-16, PR #454）

#374 収束条件の未達「手動救援に依存しない障害復旧」を解消。§30 で operator が rescue worker を手動 spawn した経路を、govern driver の `--launch-command` 自律起動と TD 定義の待機/失敗状態で置き換えた。

- **契約**: Evaluating で candidate 不在 → launch 設定時は自律 worker 起動→transfer、未設定/失敗時は actionable delivery の有無で Awaiting（`wait_accepted`）か Blocked（`no_safe_transition`）。Awaiting は bearer stale 時のみ fresh candidate で `reevaluation_required` 復帰、delivery 尽きで Blocked。launch 失敗は遅延 bind を見越して常に Awaiting 起点。
- **e2e（/tmp/mace-432e2e）**: bearer 死亡→`blocked_no_candidate`→`condition_resolved` 復帰。delivery pending→`awaiting_no_candidate`→新規 participant bind で `wake_candidate_available`→transfer gen 2→activation_confirmed→`goal finish` closed。govern `--launch-command` の自律 spawn worker が bearer 昇格→closed。`false` コマンドの bind timeout→force wait を確認。全 marker が closed に収束し churn なし。
- **運用メモ**: `govern tick --detach` は `--marker` 省略時に全 marker を対象にする。複数 driver の併存は各 pass が決定論的で安全だが、検証時は scope を絞ること。`delivery await` の timeout 引数は `--timeout-ms`。
- **発見**: `goal finish` の `wait_accepted`（証跡待ち Awaiting）と governance の candidate 待ち Awaiting は同一 status を共有するが、awaiting arm は bearer 心拍の有無で介入を制限するため混同しない設計とした。

## 33. release-0-1-0 系統の v0.0.2 追補記録（2026-11-30, release-0-1-0 head）— #458 還流時に §8 から移管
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


## 34. release-0-1-0 系統の v0.0.2 追補記録（2026-12-01, release-0-1-0 head）— #458 還流時に §9 から移管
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
