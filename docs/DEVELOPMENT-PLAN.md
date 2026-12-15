# Mace 開発計画

## 現行ゴール（2026-12-12、#374）

**Concept v1.0 の製品、すなわち人間が通常の開発セッションから Goal を与えるだけで、複数エージェントが自律的に起動・参加・協調・相互監視・任期再評価・責任移譲・障害復旧を行い共通の Goal を達成する状態を成立させる。** #319（v0.0.3 実用化）の配布・導入面は継続するが、優先順位の正本は #374 とその子 Issue（#375 Goal 入口、#376 session 自動起動、#377 ガバナンス driver、#378 所有権移動）へ移す。v0.0.x の個別機能成功を製品成立と混同せず、Proof は実プロジェクト課題への Goal 投入から達成までの連続証跡とする。#8/#22/M2/M3 の受入条件・Sign-off 要件は維持し、縮小しない。

## 前ゴール（2026-12-08、#319）

**Maceを日常の開発に組み込み、エージェントが共通の目的を保持したまま、ハーネスやデバイスを越えて自律的に仕事を継続できる製品にする。** v0.0.1 は公開済み（PR #91、main 56da35f、#99 還流済み）。v0.0.2 は release PR #141 で公開承認待ち。以下は開発順序と公開単位の決定であり、Concept v1.0・Technical Design Final の要求変更ではない。

### G1 — v0.0.2: 自動協調を実用にする

- #110 と #98 を優先する。PR #118 の配送契約・永続化・CLI・plugin を再利用し、Host/Binding が配送、結果照合、通知、再開を自動で進める。手動 transition、モデルの自主的な CLI / mace_await 選択を正常経路の前提としない。
- Claude Code と OpenCode を優先候補とし、Codex の正式拡張点も活用する。ACP/MCP は選択可能な手段であり統一要件ではない。正式 plugin の導入・更新・解除を維持する。候補変更は実測根拠に従う。
- XH-03 相当の異種協調を実タスクで実証する。同一 Marker と Git の ObjectiveAnchor を保持し、委譲・待機・結果返却・再開・任期境界での所有権移動まで確認する。実現できないネイティブ境界は明示し、部分実証と #8 の成立を混同しない。
- 既存の状態機械、権限、世代 fencing、Unknown/再照合、冪等性、スコープ分離を保持する。複数プロジェクトと Marker を混同せず、切断・重複・タイムアウト・再起動の対象契約を検証する。
- 実装成果を release-0-0-2 に統合し、公開候補を freeze。各 crate・plugin の配布契約と実環境からの導入を検証し、対象 release PR の承認後に公開する。配布版を Mace 自身と実際の別プロジェクトで利用し、手動介入・失敗・復旧・未対応能力を記録する。公開前に不可能な検証は公開直後に実施し、未実施を PASS としない。

### G1.5 — v0.0.3: 実用化（通常開発環境での日常利用）

- #319 を追跡単位とし、#313〜#318・#343・#346 の work unit で配布・導入・常駐・更新・各ハーネス正式接続・自動セッション帰属を完成させる。対象環境は Windows・WSL/Linux・macOS・SSH 先の通常開発環境。#317 は明示 session bind 後の自動解決を実証し、native session ID の hook 起点登録は #346 が所有する。
- release-0-0-3 を統合系統とする。release-0-0-2 head から分岐した stacked release line であり、v0.0.2 の main merge 後に v0.0.3 固有差分のみを持つ。
- 完了の Proof は、全実環境で配布物からの導入と通常開発経路（harness 起動→hook/MCP→delivery→wake/notify→session 帰属）からの動作証跡とする。未実施環境は NOT RUN とし PASS にしない。
- 比較実験・評価の反復（#22 系）より本ゴールの利用環境完成を優先する。ただし #8・#22 の認定条件・Sign-off 要件と、M2/M3 各 Issue の受入条件は維持し、縮小しない。SSH 先の transport/host 常駐は #23・#24・#33、三 OS 配布の RC 検証は #40 が所有し、本ゴールはそれらの最小経路の切り分けと実用化 Proof を担当する。
- 2026-12-08 follow-up: #346 の native ID 実装は PR #347 の merge commit `71d846a` で、wake 子プロセスに stdin EOF を渡す修正は PR #356 の merge commit `bce3f6634feb9ed6818d664ede78bfcc0ebbf048` で release-0-0-3 に統合済み。#346 は全 harness / OS の受入と公開後検証が残るため OPEN を維持する。Windows native Codex、WSL2 Ubuntu OpenCode、macOS native Codex に加え、Mac global `~/.dotfiles` agent-router / `agent` shim の既存通常 OpenCode session で実タスク、自動 participant/session 解決、wake、result 回収を確認した（詳細: `docs/dogfooding.md` §22）。global shim の初回停止は wake child が watcher stdin を継承する Mace 実装欠陥で、修正前回帰 test は失敗、修正後は pass。HTTP 401 / 429 はなく、認証障害ではなかった。
  Windows の Codex task pair は 9 tests、WSL/OpenCode は CSV task 6 tests と summary task 7 tests、macOS/Codex は word-count task 4 tests と JSON CLI task 5 tests が PASS。各 wake delivery は `consumed` と result-ref を確認した。これらは空 TUI probe を置き換える実タスク証跡である。
  SSH alias `wsl-ubuntu` と `device-wsl` は hostname `UUU` の同一 WSL2 Ubuntu を指し、独立した SSH host の証跡には数えない。SSH 経由の OpenCode task は Infisical secret 注入後に約243秒応答せず、session binding がなく exit 124。401 / 429 は記録されず、実装欠陥とは断定しない。2026-12-08 時点で利用可能な独立 SSH alias はないとの回答を得た。独立 SSH target は NOT RUN のまま扱う。
  Mac の global `~/.dotfiles` checkout は PR #330 branch `329` / commit `5384fcd2a429b66e8074a12697fb7b43413c036e` であり、`~/.local/bin/agent` の通常起動 shim から OpenCode 実タスクと Mace wake/result 回収まで成功した。当時、Dotfiles PR #330 は main-base の Draft だった。現在は branch 329 の公開履歴を保持したまま PR #330 を closed とし、実装を release-line PR #334（merge f3f22aa）へ積み直した。Mac global checkout の home/.gitconfig 差分は未反映のまま保持。最初の wake は Mace watcher stdin 継承のため停止したが、PR #356 の修正後、同 session / participant / delivery を照合して再試行し、`consumed` / `file:.tmp/mace-global-wake-result.md` を確認。修正済み binary SHA-256 は `1791e06415b05fd60086aedd069457b7222bd10e2266d862c7ead8381c501d45`。独立 SSH host は未確認。Windows global `mace` は release-source build `f8298c2` を `%LOCALAPPDATA%\Mace\versions\f8298c2` に導入し、User PATH と Startup launcher を更新した（SHA-256 `04C178F179D6127E58473DC2864E15314F0B843A883302BE69DF1B4D1A976006`）。Codex CLI 0.174.0 の実タスクで SessionStart 自動 binding、同 session への watch wake、report 作成、delivery `consumed` / result-ref を確認した。binding `c15dc159-b603-472b-880c-272cfb60d2d2`、delivery `0c7a9548-ddaa-4138-b40f-8016a280e7da`、report SHA-256 `3E1CA0CEC2DA948744158887AFC7E1A46D4B612C80E70E8C535DA0A7583B19F0`。隔離 endpoint を利用し、tool shell の `MACE_STATE_DIR` 伝播は未証明。Windows OpenCode plugin は live server を保護するため未更新。共有 authority PID `23656` / OpenCode PID `34200` は維持した。
  Windows literal reboot と macOS LaunchAgent login / reboot cycle は利用者の再起動禁止に従い NOT RUN。crates.io / GitHub Release asset smoke は #342 の承認後。#8 / #22 の acceptance / Sign-off 条件は変更しない。

- 2026-12-08 Mac global `agent opencode requesty -- run ...` の既定 model `nvidia/nemotron-3-ultra-550b-a55b` は、Infisical 17 secrets 注入後に専用 server `127.0.0.1:62723` へ接続し、OpenCode log で Requesty `status=503` を記録した（401 / 403 は未観測）。隔離 authority の `session.find` は空で、response / wake / result は未達だった。後続の通常 global route では明示 model `nvidia/nemotron-3.5-lightning-30b-a3b` を指定し、実コードレビュー、participant/session 自動帰属、同じ session への wake、delivery `consumed` と結果回収まで成功した。default model の503と初回隔離 authority の未帰属は別の問題として残す。#319 / #346 / Dotfiles #329 は未完了のまま追跡する。詳細と result digest: `docs/dogfooding.md` §22。

  Windows global `agent opencode requesty` route では、Dotfiles branch `329` の通常 `agent.cmd` shim から既存 `.dotfiles` checkout のコード task を実行し、participant/session の自動帰属と同 session wake exit 0 を確認した。host 上で結果 artifact / SHA-256 を照合して `mace delivery complete` を手動実行したため、OpenCode の自動結果 handoff は未確認。HTTP 401 / 403 / 429 はなく、Dotfiles 修正の `bun run typecheck` / `git diff --check` は PASS、tests は未実行。現在の `.dotfiles` checkout は `main` / `3cb879a`。Dotfiles #333 / PR #334 は Windows・macOS・Ubuntu CI PASS 後に merge commit f3f22aa として release-sot-reconciliation に統合した。CodeRabbit は rate limit で再 review されなかったため、既出2 findings を commit fcbc85e で手動確認・修正し、review threads は resolved。main-base PR #330 は superseded として closed、branch 329 は保持。global checkout は main / 3cb879a のまま。既存 OpenCode PID `34200` を維持し、reboot はしていない。詳細・digest: `docs/dogfooding.md` §22。
  Windows global Dotfiles checkout はその後 `main` / `64c93757b8f35fd13099f1213b25c3f6dc68d3d2` まで fast-forward した。これは source checkout の更新のみで、`script/link` や稼働中 OpenCode / authority の再起動は行っていない。現行 main に `script/agent/mace-participant.ts` と `MACE_PARTICIPANT_ID` の agent-router 注入はなく、Mace OpenCode plugin の native session 自動帰属は通常起動経路で成立しない。更新前の Windows route 再確認は HTTP 429 と binding なしで終了し、更新後は route を再試行していない。Dotfiles PR #274 は release branch 側に PR #334 の bridge を含むが未 merge であり、Windows global route の現行 main Proof とは扱わない。429 は provider 側の応答、binding なしは別の Dotfiles integration gap として分離する。
  Dotfiles PR #274 は head `9df5ea2a8a69ebe44c0d388bb35ac01e6362febf` / base `main` / OPEN / CLEAN。Ubuntu・macOS・Windows CI は各2 runとも PASS、Windows focused test は 14 pass / 84 POSIX-only skip、typecheck と diff check は PASS。旧 review finding 7件は解消・全thread resolved。CodeRabbit の新規 review は rate limit で実施されていない。PR は未 merge で、Windows global main の通常 route Proof ではない。

  Dotfiles PR #274 の候補 launcher を Windows で起動し、新 OpenCode session の自動帰属を確認した。Zen route は free 利用上限の HTTP 429、同じ session の Kilo route は invalid token の HTTP 401 で終了した。モデル応答はなく、delivery / wake / result handoff も未実施である。この候補 branch の実測は Windows global `agent` shim の通常 route Proof に含めない（詳細: `docs/dogfooding.md` §22）。

### G2 — v0.1.0: 本来の製品成立

release-0-1-0 では基盤改善を還流し、#98 Stage 1 の実証と #8 の Evidence Gate を収束させる。外部実行、個別 Probe、CLI 協調はネイティブ異種委譲の代替証跡にしない。#8 の承認前でも独立した基盤改善・成立性実証・契約準備を進める。正式 Binding の成立判定は既存 Gate を維持する。M1〜M3、AC-01〜15 を既存契約のまま満たし、異種・複数デバイス・複数 Marker・安全な復旧・実タスク比較による価値を確認する。v0.0.x は完成条件を縮小しない段階公開とする。

### 実行と停止の規則

1. 起動・再開時に Git の正本、現在の release head、関連 Issue/PR、依存・証跡を照合し、現在のゴールを妨げる最重要の未達を選ぶ。
2. 必要な作業は既存 Issue を更新するか、新しい実装単位だけを Issue 化する。担当範囲を分離して並列化し、局所検証・レビュー・通常 ticket の自律統合まで進める。計画や報告を作っただけで完了しない。
3. 統合版または配布版で実タスクを回し、発見した問題を修正・回帰検証する。Probe の数ではなく自動協調の完遂、介入、時間・コスト、復旧、ネイティブ能力の維持を既存 TD の評価契約に沿って記録する。
4. 候補の品質保証・公開・後続還流を反復する。通常 ticket の重い検証は候補 freeze 後に集約する。承認待ち、利用枠、外部障害で一部が止まっても、独立した作業に移る。停止は全ゴール達成、独立した作業が尽きた実ブロッカー、明示停止、または安全・権限上の必要時のみ。実行環境の終了時は Git/Issue/PR に再開点を保存する。
5. M0-07/M1-14/M3-07 の Sign-off と各 release→main の明示承認は維持する。環境変数や CLI ガードのみを人間の承認の代替としない。v0.0.1 の承認を後続 release へ流用しない。実費・認証・不可逆操作は既存権限を越えない。

この節が現行の優先順位と進行方針の正本。以下の初期計画・検査は履歴を含み、現況は GitHub の Issue/PR/traceability と照合する。各 Issue が詳細な実装範囲・受入条件を所有する。

Concept v1.0 / Technical Design v1.0 Finalを参照する。v0.0.1 基盤リリース（`release-0-0-1`、ADR-0007）を v0.1.0 に先行させ、M0 の未確定事項に依存しない Core・wire 契約・SQLite・管理 CLI・provisional ACP binding を crates.io 公開可能な状態で提供する。v0.1.0 の製品成立条件（M0〜M3、AC-01〜15）は変更しない。M0-01完了（d3bf32e、Windows setup/test/lint/buildは初期化報告）。M0-02は正本とIssue/traceabilityの整備。RC1のM0-02 fixtureはM0-02aとして分離し、それ以外のIDを変更しない。全M0〜M3をrelease-0-1-0に統合する。

| Gate | Scope | Exit |
|---|---|---|
| M0 | fixture, Claude/Codex/ACP, Advisory, Capability Matrix | A-01〜14/EG-01〜05。重要Probeが未成立ならBLOCKED。M0-07の明示Sign-off |
| M1 | local multi-scope, domain/wire, SQLite/ownership/policy/mailbox, two bindings, transfer, CLI | M1-01→M1-06を契約先行固定して依存実装を開始。M1-13統合、M1-14価値実証・Sign-off |
| M2 | SSH/user-space/attach/outbox/ACK/two-hop/grants/Git/transfer/recovery/Windows | 異Targetの成果物を伴う実協調、断線復旧、多重Marker、三OSの実測 |
| M3 | traceability/evaluation/long-run/native regression/security/package/docs/RC | 同一候補SHAのT0〜T5/AC-01〜15、M3-07 Sign-off、release→mainは別途明示承認 |

通常ticketは局所T0〜T3、必要なProbeのみ実機、重いT4/T5・配布はマイルストーン/RCに集約。計画の作業単位・依存・受入はGitHub Issuesがdurable SoT。traceability.yamlで契約と証跡を追う。公開日・実装完了・実測PASSは未確定。

## GitHub work units

実装・実証の具体的な受入条件は各Issueが所有する。設計と重複する独立仕様は作らない。

| Phase | Issues | 先行条件・Gate |
|---|---|---|
| M0-02 | [#1](https://github.com/rebuildup/mace/issues/1), [PR #2](https://github.com/rebuildup/mace/pull/2) | 正本と計画の統合 |
| M0 | [#3–#8](https://github.com/rebuildup/mace/issues?q=is%3Aissue+M0-), [#44](https://github.com/rebuildup/mace/issues/44) | fixture #3 → probes #4–#6 → Advisory #7 → Gate #8; #44で初期機械検証 |
| M1 | [#9–#22](https://github.com/rebuildup/mace/issues?q=is%3Aissue+M1-) | #8 → #9 Domain → #10 Wire → 依存実装 → #21統合 → #22比較ゲート |
| M2 | [#23–#34](https://github.com/rebuildup/mace/issues?q=is%3Aissue+M2-) | #22 → SSH/Host/Outbox/Grant/Git/Transfer → #34実証 |
| M3 | [#35–#42](https://github.com/rebuildup/mace/issues?q=is%3Aissue+M3-) | #34 → 評価・検証・配布・文書 → #42 RC freeze |
| Operations | [#43](https://github.com/rebuildup/mace/issues/43) | main保護・merge method・native dependency metadata・Linearのreconcile |
| v0.0.1 | [#68–#75](https://github.com/rebuildup/mace/issues?q=is%3Aissue+v0.0.1-) | `release-0-0-1`（ADR-0007）。#68 workspace/配布基盤 → #69/#70 Core・wire 契約 → #71 runtime → #72 binding/#73 CLI → #74 協調ループ実証 → #75 RC/release PR。M0 sign-off に非依存 |

M0-02b (#44) は最終レビューの機械検証要件を早期に実装するための追加単位。M3-01 (#35) は初期validatorの資格確認モードと証跡収束を扱う。OPS-01 (#43) は製品機能ではなく運用基盤の残件。#8は両Issueに依存する。ネイティブIssue dependency metadataは接続制約で未設定。Issue本文のblocked-byチェックリストとtraceabilityを暫定的に整合させ、#43で正規化する。

## 依存・要求の初期検査

- GitHub readback: 43 Issues（M0-02 1、M0 probes 6、M1 14、M2 12、M3 8、運用/初期validator 2）。
- 103設計・検証ID（FR15/NFR8/INV15/F27/AC15/A14/EG9）を全て直接担当Issueへ割り当てた。全体ゲートだけに依存したIDなし。
- Issue間の依存リンク122本、循環なし、参照先欠落なし。
- この検査は計画の整合確認のみ。実装・実機・製品品質はNOT RUN。GitHub native dependency metadata、管理設定、CI内validatorは未反映。
