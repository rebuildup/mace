# Mace 開発計画

## 現行ゴール（2026-12-07、#319）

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
- 2026-12-07 現況: #313〜#318 と #343 の配布・導入・hook・手動 bind→wake smoke、および OpenCode on-demand bootstrap の証跡は `docs/release/v0.0.3-verification.md` に記録済み。#346 の実装は PR #347 で release-0-0-3 の merge commit `71d846a` に統合され、その commit の CI gate / traceability / OS smoke / artifact smoke / macOS OpenCode native-session smoke は PASS。
  Windows では Codex の実 SessionStart→自動binding→`session.find`→`watch --auto-bind`→resume が動作し、Claude Code / OpenCode も実 hook から binding を確認した。WSL/Linux と SSH 先でも OpenCode v2.4.5 の実 session ID 自動登録と `session.find` を確認し、`watch --auto-bind` は同じ ID への resume を起動したが free provider HTTP 429 で model response は未完了。
  GitHub-hosted macOS 26 arm64 runner では source-built Mace CLI と OpenCode v2.4.5 で plugin doctor、自動帰属、`session.find`、同一 session への wake（exit 0）を確認した。local Mac では OpenCode server API の `session.create` 後に `session.created` event から native ID が自動帰属し、`session.find` で解決した。これは OpenCode TUI の通常 session start による自動帰属・delivery wake・provider response を検証していない。ログイン後の復帰も未確認。local artifact の install / hook smoke と LaunchAgent 登録・稼働状態は後段の実測を参照。Claude Code 認証復旧、crates.io publish は外部依存・承認待ち。
  local Mac の Claude Code 2.1.337 と Codex CLI 0.174.0 では、3 harness の plugin doctor が `cli:true` / `version_skew:false`。Claude Code の実 TUI SessionStart hook と Codex の最初の user turn で native ID を自動登録し、`session.find` で一致する binding を確認した。Codex は native CLI route の最小 prompt に `OK` と応答した。OpenCode v2.4.5 の no-prompt TUI で `/new` と `--session` を試したが、OpenCode `session list` は `[]`、Mace `session.find` は空だった。native ID 帰属を確認できず、Mace delivery wake は未実施（詳細: `docs/dogfooding.md` §21）。
  PR #349 では release mode で作成し Actions artifact として受け渡した macOS ARM64 CLI を一時 PATH に導入し、artifact smoke と OpenCode の native ID 帰属→`session.find`→同一 session への wake（exit 0）を確認した。この CI artifact は公開済み GitHub Release asset ではない。
  同じ merge head `c695936` の release-mode Windows / Linux artifact も Windows 実機、WSL2 Ubuntu、SSH 先へ導入した。run #47653447434 から取得した binary で `mace 0.0.3`、plugin doctor、authority、hook context smoke が PASS。これは初回 artifact install の証跡で、公開後の package / Release asset と native session wake の代替にはしない。
  artifact install の詳細は `docs/dogfooding.md` §17、native session の詳細は §19 に記録した。#317 の手動 bind 証跡は自動帰属の Proof に読み替えない。release PR #320 は草案で、v0.0.2（#141）の main merge と本 release の明示承認を待つ。
  Windows native workstation の状態記録では `mace authority status --json` が `running:true`、`service.installed:true`、`kind:startup-folder` を報告した。Startup folder の launcher はインストール済み `mace 0.0.3` binary を実行し、`authority serve` を引数に渡す。これは現在の登録・稼働状態の確認で、literal reboot 後の復帰は NOT RUN（詳細: `docs/dogfooding.md` §20）。
  local macOS workstation では Actions run [#47661700198](https://github.com/rebuildup/mace/actions/runs/47661700198) の ARM64 artifact を `~/.local/bin/mace` に導入し、`mace 0.0.3`、OpenCode plugin install / doctor、authority on-demand 起動、SessionStart hook を含む artifact smoke が PASS。隔離した state の LaunchAgent install / status / uninstall と、authority process 終了後に `KeepAlive` が別 PID で再起動することも確認した。ログイン・再起動後の復帰は NOT RUN。artifact の実体は公開済み GitHub Release asset ではない（詳細: `docs/dogfooding.md` §21）。
  Mac と Windows の選択中 `agent opencode requesty` は Infisical login 確認で停止し、OpenCode session / delivery wake は未完了。Mac の Codex TUI 応答は Codex CLI native route の harness smoke であり、agent-router の Proof には含めない。Windows workstation の OpenCode plugin doctor は再 install 後 `version_skew:false`、WSL/Linux・SSH の wake response は free provider HTTP 429 で未完了。詳細は `docs/release/v0.0.3-verification.md`。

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
