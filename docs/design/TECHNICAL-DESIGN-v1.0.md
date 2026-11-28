# Mace — Technical Design Specification v1.0 Final

**The marker remains. The bearer changes.**

- Status: canonical technical design for implementation; native feasibility, product evaluation and release gates remain unverified.
- Concept: [v1.0 Frozen](../concept/CONCEPT-v1.0.md).
- Initial release: v0.1.0; Linux / macOS / Windows.
- This single document is the technical design SoT. RC1 and review are historical input, not parallel specifications. Changes require revision of this document and appropriate ADR; machine schemas, tests and Issues implement/trace this contract rather than redefine it.
- Source: conversation RC1 and final review seven findings, integrated without reducing concept scope. Source snapshots in this repository are labeled according to provenance.

## 1. Product requirements

優先順位は Concept → 安全性・不変条件 → native能力 → 自走・相互運用 → 実用性・効率・保守性 → 依存削減。独立した実行主体がMarkerを引き継ぐことが製品の核。中央LLM・固定Supervisor・独自タスク台帳・全ハーネスラッパーを構築しない。既存標準・Git・OS機構を活用する。

| ID | 要求 |
|---|---|
| FR-01 | Markerは所有者・実行場所から独立して存続する。 |
| FR-02 | Markerごとに最大一つの有効な所有者を保証する。 |
| FR-03 | 異なる実行主体・ハーネス・デバイス間で所有権を移動できる。 |
| FR-04 | 有限の任期と再評価で無制限の所有継続を防ぐ。 |
| FR-05 | 所有者変更後もMarker宛て通信を維持する。 |
| FR-06 | 所有者変更後も独立Participantの実行を維持する。 |
| FR-07 | ネイティブの呼び出し、通信、待機、通知、再開を活用する。 |
| FR-08 | Mace専用ツールの自発的利用を正常動作の前提にしない。 |
| FR-09 | 複数プロジェクト・Markerを同時実行できる。 |
| FR-10 | ローカル・SSH・リモートエージェントで同じ協調契約を利用する。 |
| FR-11 | 切断・障害・利用不能から安全に復旧できる。 |
| FR-12 | 異なる実行環境で必要な成果物へ到達できる。 |
| FR-13 | 既存権限・サンドボックス制約を維持する。 |
| FR-14 | 人間・外部アプリから観測・停止・管理できる。 |
| FR-15 | 共通目的・要求を維持し、自律的に仕事を継続できる。 |

| ID | 要求 |
|---|---|
| NFR-01 | ハーネス固有依存をCoreへ持ち込まない。 |
| NFR-02 | 通常のネイティブ実行に不要な追加推論を発生させない。 |
| NFR-03 | Marker間の障害・実行状態を分離する。 |
| NFR-04 | 永続化・配送・排他・復旧の保証範囲を明示する。 |
| NFR-05 | 認証情報・実行内容を安全に扱う。 |
| NFR-06 | ハーネス更新の影響を接続境界へ限定する。 |
| NFR-07 | 再現可能なビルド・テスト・実証。 |
| NFR-08 | 実タスク完遂率と介入削減によって自走能力を評価する。 |

## 2. 決定の確定範囲

Normative: 要求、状態機械、所有権、任期、通信帰属、スコープ・権限境界、外部契約。
Provisional: Rust、SQLite、JSON-RPC 2.0/JSONL、OpenSSH、単一バイナリ、数値初期値、crate候補。変更は根拠と契約維持をADRに記録。
Evidence Gate: Native Bindingの公開境界、入力・停止・待機・排他・権限の実効性、OS・リモート実証、製品価値。未検証を対応済みとせず、実測に依存する上位実装を先行確定しない。

## 3. Architecture

AuthorityはMarkerの唯一の書き込み正本。決定論的な状態遷移と規則を処理し、LLMを内蔵しない。Execution HostはNative Bindingを保持し、実行の生存を通信から分離、実行許可・Outbox・配送記録・照合を担当する。Native Bindingは正式なネイティブ境界を深く利用し、ハーネスの固有仕様を閉じ込める。Transportは構造化通信のみ担当する。
AuthorityとBearerは別。単一Authorityが複数Markerを扱い、同じMarkerを複数Authorityの独立正本にしない。Authorityの配置は任意、常時稼働環境を推奨。初期実装で分散合意・自動フェイルオーバー・共有SQLite・独自SSH/VPN/ファイル同期を作らない。

```text
Management CLI -> Runtime (Authority/Host, SQLite, Transport)
                 -> Core (pure domain/state/policy)
                 -> Protocol (wire schemas)
                 -> Bindings -> Native Harness
Authority <-> Transport <-> Execution Host
```

CoreはSQLite、OS、SSH、ACP、固有SDK、ネットワーク、実時間に直接依存しない。境界を通じて時刻・ID・I/Oを供給する。Coreの状態機械は外部LLMなしで決定論的に検証できること。

## 4. Scope & objective

Authority / Project / Marker / Participant / Target / Execution / Native Sessionを分離する。Projectは参照・グループ、Targetは実行環境、Executionは外部実体との対応。所有権・Mailbox・任期・予算・停止の単位はMarker。単一デバイスの複数Project、同一Projectの複数Marker、異デバイス上のParticipantを同時に扱う。共有FSや利用枠の競合は別の制約。

```text
ObjectiveAnchor { source_kind, source_ref, revision, content_digest, acceptance_refs }
```

正本の版と内容ダイジェスト、受入参照を固定する。外部の変更を暗黙採用せず、承認された変更イベントで更新。全Participantは共通目的・制約を保持し、担当範囲のみ異なる。移譲時も正本、制約、必要成果物、ネイティブ委譲・報告、未処理Mailbox、Active Participants、予算・権限を維持する。意味理解の正しさは外部受入で評価する。

## 5. Native Binding

Mace専用ツールを覚えさせず、既存のエージェント呼び出し・参加者選択・通信・待機・通知・再開の同一経路を拡張する。モデルは相手の能力・役割を選べるが、その後の実行制御は仕組みで成立する。ローカルネイティブ呼び出しは従来どおり。ネイティブの最小公約数に機能を落とさない。直接Participant宛て、Marker宛て、元Invocationへの応答を区別する。Marker宛てはBindingが解決し、固有IDをモデルに生成させない。

| Contract | 意味論 |
|---|---|
| Invocation | ネイティブ呼び出しと外部Executionの対応 |
| Identity | セッション・実行・参加者の識別 |
| Observation | 結果・自然な実行境界・状態の観測 |
| Delivery | 既存ネイティブ経路での通信 |
| Wake | 安全な既存セッション再開 |
| Quiescence | 移譲に必要な安全境界 |
| Authority | 権限制約の強制 |
| Recovery | 再接続・照合・継続 |

CapabilityEvidence { capability, status, native_mechanism, preconditions, limitations, evidence_ref, harness_version }; status=verified/conditional/unsupported/unverified。conditionalは条件を機械判定できる場合のみ適格。外部実行の追加入力・取消・進捗通知等の関連ネイティブ機能も維持を検証する。少なくとも2独立ハーネスで深い接続を実証する。

### 5.5 Invocation routing（レビュー3）

Bindingは正式なネイティブ拡張境界から呼び出しを取得。Hostは invocation_id と親Execution、対象・委譲内容を永続化し、双方向JSON-RPCの `invocation.request`（Host→Authority）を送信。AuthorityはMarker・現世代の権限（Bearer操作の場合）・Participant Grant・予算・候補を検証し、許可と外部Execution ID・対応関係を同一トランザクションで記録して結果を返す。拒否はネイティブ呼び出しへ明示的エラーを返す。承認後にAuthorityが対象Hostへprepare/startを指示し、Bindingはネイティブな待機/通知契約を保つ。起動結果不明の場合は既存IDで照合し再起動しない。Invocation要求はoperation_idで冪等、Authorityからの返答喪失時は同ID再照合。結果はHost Outbox → Authority → 元のNative Invocation Addressへのdelivery.submit、および必要な情報をMarker Mailboxへ帰属。親Aが待つ結果は所有者がBになってもAへ返す。Aは旧Bearer権限を再取得せず、許可されたParticipantとして活動できる。同一結果の参照共有と配送は二重の外部実行を意味しない。

優先: 正式なネイティブ拡張点 → 適合する標準（ACP等）→ 固有公開API → 正式な上流拡張。MCP/CLIによる別経路は比較・限定用途のみ。偽装、非公開内部ファイルの書き換え、システムプロンプトによる専用ツール誘導、文字列横取りによる擬似ネイティブ状態、単なるCLI起動をA-02の合格としない。

## 6. Experiment A / M0 evidence gate

Claude Code（Hooks/Mods/Agent Teams/サブエージェント/SDK）、Codex（app-server/Hooks/ネイティブ協調）、ACP（session/prompt lifecycle/subagent sessions）を優先、Devin等は追加候補。公開仕様だけで合格としない。fixture repoのSHA、ハーネス・SDK・OS・モデル・設定・機能フラグ・権限・認証方式（秘密なし）、再現コマンド、公開境界、raw evidenceを固定。正常系最低3回、異常系を別途。ProbeResult {probe_id,harness,harness_version,environment_ref,capability,result,observations,evidence_refs,reproduction,limitations}。

| ID | 成功条件 |
|---|---|
| A-01 | セッションと実行IDの構造化取得 |
| A-02 | 通常のネイティブ操作から外部実行先へ接続（§5の禁止例を除外） |
| A-03 | 委譲と結果の双方向・対応付き交換 |
| A-04 | 親・外部実行のネイティブ待機/通知関係維持 |
| A-05 | 応答完了・実行中・待機・終了を必要範囲で識別 |
| A-06 | 外部入力で同一セッションを安全に継続 |
| A-07 | 入力受付と対応する処理境界の識別 |
| A-08 | 安全な移譲のための停止境界 |
| A-09 | 管理対象の取消要求と結果確認 |
| A-10 | 委譲後の権限制約の実効性 |
| A-11 | ネイティブ入力から構造化助言を取得・検証 |
| A-12 | 切断後の既存実行照合 |
| A-13 | セッション入力の排他 |
| A-14 | Mace解除後も元のハーネスを独立利用 |

A-02/03/04/06/08/10は重要。必要な能力を満たす2ハーネスを確保できなければM0 BLOCKED。別の正式な拡張・拡張可能なハーネス・上流拡張を調べる。浅い代替で通過させない。M0-07でCapability Matrix、Binding Contract Mapping、Native Integration Evidence、Supported Harness Manifest、ADRを確定。EG-01〜05を満たす証跡と独立レビューを提示し、明示的な人間Sign-offを受ける。Agent単独でPASS確定しない。これはマイルストーン判定であり通常ticket PRへの追加承認ではない。

## 7. Domain model

正本の4領域はMarker/目的参照、Ownership/Term/Lease、Durable Mailbox、Active Participants/Execution。排他・配送・監査・復旧の付随情報のみ追加。

```text
Marker { marker_id, objective_anchor, policy_ref, status, current_generation,
 bearer_execution_id?, current_term_id?, term_seq, consecutive_terms,
 lease_state, term_budget, active_transfer_id?, revision }
Target { target_id, identity_fingerprint, transport_config, capability_profile_ref }
NativeRef { binding_kind, session_namespace, session_ref, run_ref?, process_identity? }
ProcessIdentity { runtime_instance_id, boot_identity?, pid, process_start_identity }
Execution { execution_id, marker_id, participant_id, target_id, native_ref?,
 native_invocation_ref?, initiated_generation, execution_state, connectivity_state, current_grant_id? }
MailboxEntry { message_id, marker_id, sender_participant_id, source_event_id,
 kind, native_payload_ref, reply_to?, mailbox_sequence, created_at }
```

Targetは物理マシンと同一ではない（OSユーザー、コンテナ、WSL等）。UUIDと同一性の照合を用い、可変なIP/SSH aliasをIDにしない。session_namespaceはネイティブIDの真の一意性範囲（ユーザー/ストア/テナント等）で、同一実体への別経路も同一に解決する。PIDだけで識別・停止しない。Participantは論理主体、Executionは外部実行の結合。所有権が変わってもIDを変更しない。

### 7.7 Verification Evidence（レビュー4）

```text
VerificationResult {
 evidence_id, marker_id, objective_revision, acceptance_ref,
 artifact_ref?, commit_oid?, verification_run_id, verifier_id,
 outcome: pass | fail | error, summary_ref, verified_at
}
```

受入参照ごとに事前登録された検証主体（検証Participant、外部CI、承認済みコマンド、権威ある評価者）と実行条件・対象リビジョン・成果物を定義する。実行主体が既存の検証経路で実行し、Bindingの verification.completed イベントまたは認可済み管理CLI `mace marker record-evidence --file ...` から同一の evidence.record 契約で投入。Authorityは主体・Marker・正本版・対象成果物/コミット・受入参照・一意なrun/evidence IDを検証し監査記録へ永続化する。重複投入は同一内容に限り冪等。自己申告のpass、未登録の参照、stale証跡を受理しない。連続失敗は同じ受入参照・適用対象の独立した有効runに対して数える。errorは未検証として扱いpassにしない。Finishは全必須受入条件の現行証跡でのみ成立し、未到着はAwaiting（期限・待機条件付き）、失敗は規則による継続/再評価。LLMは検証の意味的正しさをAuthorityに代替しない。

## 8. State machines

### 8.2 Marker（レビュー1）

| 現在 | イベント | 次 |
|---|---|---|
| Unowned | ownership acquired and active confirmed | Active |
| Unowned | no eligible candidate | Blocked |
| Active | ordinary boundary / renew allowed | Active |
| Active | verified external wait | Awaiting |
| Active / Awaiting | reevaluation required | Evaluating |
| Awaiting | eligible wake event | Active |
| Evaluating | renew accepted | Active |
| Evaluating | transfer selected | Transferring |
| Evaluating | wait accepted / finish verification pending | Awaiting |
| Evaluating | finish verified | Closed |
| Transferring | commit / activation pending | Transferring |
| Transferring | activation confirmed | Active |
| Transferring | pre-commit failure / activation failed or unknown | Evaluating or Blocked (safe reconciliation prerequisite) |
| non-terminal | no safe transition | Blocked |
| Blocked | recoverable condition resolved | Evaluating |
| non-terminal | authorized closure | Closed |

Closedは終端。所有権取得を伴う未起動の場合もActivation確認まで通常配送禁止（Transferringに準じる）。Commit後に新世代だけが有効、通常Mailbox配送・再任/継続はActivation確認まで保留し、Activation専用配送と期限監視のみ許す。ActivationUnknownから無条件に他を起動しない。

### 8.3 Execution

| 現在 | イベント | 次 |
|---|---|---|
| Preparing | start accepted / rejected | Starting / Failed |
| Starting | native start observed / uncertain | Running / Unknown |
| Running | safe idle | Idle |
| Idle | native continuation accepted | Running |
| Running / Idle | cancel request | Cancelling |
| Running / Idle | completion / failure | Completed / Failed |
| Cancelling | cancel confirmed | Cancelled |
| non-terminal | cannot establish state | Unknown |
| Unknown | authoritative observation | verified state |

Completed/Failed/Cancelledは終端、新たな実行は新ID。Unknown→Starting直接遷移禁止。Connectivity=connected/disconnected/unreachableと実行状態・最後の観測を分離。

### 8.5 Delivery

| 現在 | イベント | 次 |
|---|---|---|
| Pending | dispatch persisted | Dispatching |
| Dispatching | Host durable receipt | HostAccepted |
| HostAccepted | native accepted / rejected / uncertain | Delivered / Failed / Unknown |
| Delivered | matching completion | Consumed |
| Dispatching / HostAccepted | connection loss | Unknown |
| Unknown | durable reconciliation | verified state |
| Failed | retry permitted | new attempt |

Consumedは対応する処理境界を確認しただけで、理解・目的達成ではない。

### 8.6 Invariants

| ID | 不変条件 |
|---|---|
| INV-01 | 有効BearerはMarkerごとに最大一つ |
| INV-02 | ownership generationは単調増加（同一所有継続では不変） |
| INV-03 | 旧世代による所有者操作を拒否 |
| INV-04 | 移譲で未処理通信を失わない |
| INV-05 | 所有権移動だけで独立Participantを停止しない |
| INV-06 | Marker間で通信・任期・所有権を混在させない |
| INV-07 | 不明な外部操作を無条件再実行しない |
| INV-08 | 必須権限制約を強制できない実行を拒否 |
| INV-09 | 必須成果物の到達性未確認の移譲を確定しない |
| INV-10 | Closedから新規自動実行を開始しない |
| INV-11 | 有効操作・状態変更を監査可能にする |
| INV-12 | 接続不能なHostが独自に所有権を発生させない |
| INV-13 | 同一セッションの競合制御を許さない |
| INV-14 | ObjectiveAnchorを暗黙に更新しない |
| INV-15 | 自走制御をMace専用操作の自発的利用に依存させない |

不正遷移は明示拒否。推測による修復は禁止。

## 9. Term / Lease / Execution Grant

Term=制度的再評価期間。Lease=技術的排他。Execution Grant=個別実行の有限許可。通常の制御返却/安全Idle、soft deadline、予算、重要イベント、利用不能等を境界にする。ツール呼び出し/内部推論ごとのGovernance推論は禁止。Softでは次の安全境界で評価、Hardでは新規所有者操作を禁止し、必要に応じ安全取消、確認できなければUnknown。独立Participantは有効Grant内で継続。

### 9.4 Ownership epoch（レビュー2）

generationは所有権の取得・移譲・失効/回収後の再取得で増加する（同一主体への再割当も新epoch）。同一の有効Bearerの通常Renewはterm_idとterm_seq、連続任期、予算・期限のみを更新し、generationを変えない。Lease更新もgenerationを変えない。Termの期限・再評価とfencingを区別する。旧任期のAdvisoryはrequest/term IDでも拒否する。Authority再起動ではLeaseを再検証し、古いDB復元で世代を巻き戻して実行しない（旧Hostと実行の無効化・照合を伴う明示復旧）。

```text
ExecutionGrant { grant_id, execution_id, grant_seq, permission_profile_ref,
 workspace_scope_ref, max_duration, disconnect_policy, resource_budget }
```

更新ごとに新grant_idと単調なgrant_seq、旧grant失効を記録する。AuthorityとHost双方が記録し照合。期限はHost要求時の単調時計を起点とし遅延応答で延長しない。壁時計の同期を仮定しない。再起動・サスペンド・時計連続性不明なら再検証。推論でLeaseを更新しない。

初期実証値（製品既定ではない）: soft 600s、hard 1800s、連続任期3、連続検証失敗2、Advisory timeout120s/再要求1、lease60s/更新15s、transfer prep300s、activation120s、同時participant4、Marker全体7200s/総任期12。Marker作成時に総期限・総任期・grant・再試行・委譲予算を有限に固定。同じ評価実験では値を固定。

## 10. Governance

Mandatory Policy（決定論的強制規則）＋Advisory Proposal（助言）のみ。通常は追加推論なし。
評価順:
1. 停止/終了確定→Stop/Close
2. 権限違反/総予算超過→Revoke/Block
3. 旧副作用不明→Reconcile/Block
4. 所有者利用不能→決定論的選出
5. 強制再評価条件→Evaluate
6. 有効外部待機→Await
7. 実行可能な未処理入力→Deliver/Continue
8. 通常境界かつ再任可能→Renew
9. 根拠不足→Evaluate

同一イベントから評価を重複起動しない。Advisory発火は連続上限、外部検証連続失敗、信頼できる重要通知、終了申請、機械的に決定不能の例外のみ。自由文の「重要」だけで強制発火しない。

```text
AdvisoryRequest { request_id, marker_id, generation, term_id, objective_anchor_ref,
 trigger_reason, allowed_decisions, eligible_candidates, evidence_refs, constraints, deadline }
```

```json
{"decision":"transfer","candidate":"candidate-2","reason":"独立した検証結果の再評価","handoff":"既存実装と検証結果を参照","evidence_refs":["evidence-1"]}
```

decision=renew/transfer/await/finish/blocked。transferのcandidateは提示した候補のみ、awaitは登録済みwait_ref、finishは現行受入証跡。reason/handoffは非信頼助言で権限や規則を変更しない。BindingがIDを対応付け、モデルに生成させない。正式な構造化出力→正式結果返却→応答全体の厳格JSON Schema検証を優先。自由文から部分抽出・追加LLMパーサー禁止。不適合、旧世代/任期/要求ID、無許可候補/条件、禁止再任、証跡欠落、期限超過は拒否。最大1再要求の後ルールへfallback。

### 10.9 Advisory isolation（レビュー6）

既存文脈を利用し、判断専用で新規書き込み・委譲・権限変更を強制禁止する。既存セッションの動的制限が不可能な場合は、read-only独立判断セッションまたは正式フォークへ必要な引き継ぎ文脈と証跡参照を渡す。通常会話に統治用のメタ会話を増やさない。両手段とも強制できなければAdvisoryを使わず決定論的規則で処理。助言が無効/現所有者利用不能でも選出を成立させる。

候補はverifiedまたは条件を満たすconditional、権限、実行環境、予算・任期、セッション排他、安全な共存を満たす登録済み集合。設定された優先順位、現責任主体からの独立性、安定候補ID順に決定論的選択。同じ選出で失敗候補を反復しない。連続再任上限では現所有者を除外、適格他候補へ移譲。候補なしなら有効な待機条件があればAwaiting、それ以外Blocked。条件変化で自動再評価。総予算超過は停止。外部検証未達のFinishを拒否。人間待ちをデフォルト復旧にしない。Finishの受入は§7.7に従う。

## 11. Process architecture / management

Rust単一バイナリ（暫定CLI）: `mace authority serve`, `mace host serve`, `mace host attach`, `mace target add/inspect`, `mace marker create/inspect/stop/record-evidence`, `mace participant inspect`, `mace doctor`。管理・診断・外部連携向け、JSON出力と人間向け表示。ローカルUnix Socket/Windows Named Pipe、テストのみin-process可。同一wire契約。SSHは `ssh -T dev-machine mace host attach`。attachは中継のみ、Hostは独立したユーザー空間常駐（Linux systemd --userまたは検証済みdetached、macOS LaunchAgent等、Windowsログオンユーザー常駐）。Ephemeral SSHはProbe限定。同等の既存ハーネス機構を証明できれば再利用可。逆接続不要。PATH/設定/資格情報利用を実測し、秘密コピー・権限昇格なし。Linux/macOS先行、Windows IPC・OpenSSH・ユーザー常駐・資格情報・プロセス制御は独立検証、三OSを初期製品対象として維持。

## 12. Wire protocol

JSON-RPC 2.0、UTF-8 JSONL（LF標準、CRLF受理、文字列改行escape）、1行1メッセージ、batchなし、最大1 MiB、stdoutプロトコル専用/stderr診断。大きなpayloadは参照。IDはcanonical小文字UUID v4文字列（native IDは不透明文字列）、generation/seq/revision等は非負i64（checked overflow、wrap禁止）、時刻UTC RFC3339、durationは明示単位の非負整数、digestは sha256: + 64小文字hex、enumはsnake_case、必須フィールド・型を検証。不明必須能力/版は明示拒否。ダイジェストは合意済みcanonical bytesに対して計算（M1-06で具体的エンコードを固定）。秘密をwire診断へ記録しない。

ConnectionIdentity {authority_id,target_id,host_instance_id,connection_generation,protocol_version}。Hostが認証済み同一Authority/Targetの新接続ごとにconnection_generationを更新して旧attachをfence、可能なら閉じる。別Authorityの後着で制御権を奪わない。所有権generationとは別。

### 12.3 RPC surface（レビュー3・4）

全状態変更要求はJSON-RPC request idと別に永続operation_idを持つ。同ID同内容の再送は記録済み状態を返し、異内容は拒否。以下の必須入力・結果をM1-06でwire型/Schemaとgolden fixturesへ固定。共通の認可済み接続ID、対象ID、期待generation（所有者操作の場合）、操作IDを含む。

| Method | Direction | Input / result |
|---|---|---|
| host.hello | A→H | expected identity, versions / identity, capabilities |
| host.attach | A→H | authenticated authority,target / connection_generation |
| host.status | A→H | identity / host, resource state |
| invocation.request | H→A | invocation_id,parent_execution_id,target selector,native payload / accepted execution_id and grant or refusal |
| execution.prepare | A→H | execution_id,target,permission profile,workspace,required_artifacts / readiness and proof refs |
| execution.start | A→H | prepared execution_id,grant / start state, native_ref if known |
| execution.inspect | A→H | execution_id,known NativeRef / verified or unknown state, identity |
| execution.quiesce | A→H | execution_id,transfer_id,deadline / safe boundary proof or pending/failed/unknown |
| execution.cancel | A→H | execution_id,reason / observed cancellation status |
| execution.grant | A→H | execution_id,grant_id,grant_seq,limits / durable grant acceptance |
| artifact.verify | A→H | target_id,required_artifacts,workspace / per-ref reachability and content proof |
| delivery.submit | A→H | delivery_id,execution_id,address,payload,expected generation,mode(normal/activation/native_reply) / durable acceptance |
| delivery.inspect | A→H | delivery_id / verified delivery state |
| advisory.request | A→H | AdvisoryRequest, read-only authority profile / request accepted or rejected; correlated structured response via event |
| evidence.record | H→A or authenticated management | VerificationResult / durable acceptance or rejection |
| events.available | H→A notification | stream_id, latest seq |
| events.read | A→H | stream_id, after_seq, limit / bounded events |
| events.ack | A→H | stream_id,last contiguous ack seq / durable cursor |
| streams.list | A→H | target/host scope / stream_id, retained/available bounds |

Quiesce要求は新規所有者操作を止め、安全境界を取得するだけでLLM実装を起動しない。Advisory専用RPCは通常配送と区別し、独立した権限制約を適用、request_idに対応する結果をイベントとして返す。Invocationは§5.5の双方向RPC。artifact.verifyは実行先で検証、execution.prepareは検証結果を含む。HostはAuthority応答待ちで他の通信処理をブロックしない。

エラー: INVALID_ARGUMENT, PROTOCOL_MISMATCH, IDENTITY_MISMATCH, STALE_CONNECTION, STALE_GENERATION, PERMISSION_DENIED, CAPABILITY_UNSUPPORTED, SESSION_CONFLICT, PRECONDITION_FAILED, BUDGET_EXHAUSTED, STATE_UNKNOWN, RESOURCE_EXHAUSTED, TRANSIENT_FAILURE。未知エラーを無条件再試行可能にしない。

Push-assisted Pull: Host永続化→events.available→Authority read→永続化→ack。通知喪失は再接続・軽量照合で回収。推論なし。接続単位のフレーム障害とストリーム単位のデータ障害を区別。

## 13. Durable events & mailbox

Execution単位の安定stream_id、Host管理イベントは専用ストリーム。各streamのseqは単調増加、障害は当該Execution/Markerに隔離。異streamの観測時刻で順序を推定しない。Mailbox sequenceはAuthority受領順。
EventEnvelope {stream_id,seq,event_id,execution_id?,kind,payload|payload_ref,payload_digest,observed_at}。本文は排他的なtagged union: inline構造化JSON、または内容ダイジェスト付き到達可能な参照。通常小イベントはinline、最大フレームを超える場合は参照。片方のみ必須、同一ID異内容は整合性違反。管理streamのみexecution_id省略可能。

Host→Authorityはat-least-once。受領・Mailbox反映・受領カーソルを同一SQLite transactionで確定後ACK。同一event_idと(stream_id,seq)で重複排除。連続ACKのみ（101/103受領・102欠落なら101）。順序依存の状態反映は欠落解消まで保留、他streamを止めない。ACK確認後のみOutbox整理。再接続はstreamごとのlast_acked_seq/latest_available_seqを交換、初期化時は新stream_id。Outbox容量・サイズ・保持上限を設け、未確認重要イベントを黙って捨てず新規受付制限・必要な安全停止・欠落明示。観測できなかったイベントは復元保証外。

## 14. Delivery & reconnection

Authority DB→Transport→Host DB→Native Harnessの2hop。AuthorityとHostは外部送信前にdelivery_id/対象epochを永続化し、同ID再受領は既存状態を返す。Nativeへのexactly-onceは保証しない。未送信/未受付が確認できるか正式な冪等性・履歴照合がある場合のみ再送。送信直後のクラッシュはUnknown。delivery.inspectでHostの記録を照合し、必要ならNative履歴・実行参照を照合。旧BearerへのUnknownを新Bearerへ無条件再注入しない。Native responseとMarker向けの配送責任は独立。

再接続順: host.hello→Target同一性→版/能力→host.attach→旧接続fence→streams.list→events.read/ack→delivery.inspect→execution.inspect→Ownership/Grant照合→安全な継続。未確定実行は他の安全なstreamを停止させない。Transport retryは指数backoff、初回1s・最大30s・jitter、Marker期限/停止まで。外部実行retryは副作用・権限・予算・native状態確認時のみ。

Authority停止中に所有権取得/再任/移譲禁止。Hostは有効Grant内で独立作業・永続Outboxを維持。再起動/再接続で照合。SSH切断のみ、Hostとストレージ正常なら永続済みイベント回収を保証。観測前クラッシュや記録不能の完全復元は保証外。接続切断を終了と扱わない。

## 15. Transfer

Preflight: 候補・権限・能力・環境の事前確認、未コミット準備不足は正式Transfer前に解消。必要なら通常native実行/事前許可済み外部コマンドで有限予算内に準備し、任期を無制限延長しない。
1. Quiesce & Freeze: 旧Bearerの新規所有者操作停止、安全境界確認、Objective/成果物固定参照・未処理Mailbox・Active Participantsを確定。以降Transfer本体はLLMを呼ばない。独立Participantは有効Grantで継続。共有成果物は固定参照または外部排他、不能なら停止。
2. Prepare Target: 確定成果物を移譲先で検証。同一性、権限、能力、排他、作業状態・commit、必須到達性、危険競合を確認。許可済み準備のみ。候補に所有者権限なし。
3. Commit: 単一Authority transactionで旧権限失効、generation更新、新Bearer・Term、Mailbox配送世代、transfer・監査を確定。Marker revisionとgenerationおよび移譲条件をCASで検証。通常配送はまだ開始しない。
4. Activate: 新Bearerへネイティブ入力/再開（正本、理由、native報告・委譲、成果物、未処理Mailbox、Active Participants、制約）。開始直前に条件再確認。外部起動はDBと非原子的、確認までMarker Transferring。

| Transfer state | Event | Next |
|---|---|---|
| Requested | preconditions met | Quiescing |
| Quiescing | boundary verified | Frozen |
| Frozen | prepare | PreparingTarget |
| PreparingTarget | verified | Ready |
| Ready | atomic commit | Committed |
| Committed | activation request | Activating |
| Activating | confirmed | Activated |
| Activating | uncertain | ActivationUnknown |
| pre-commit | failure | Aborted |
| post-commit | failed / unresolved | RecoveryRequired |

MarkerはActivated確認までTransferring、ActivationUnknown/失敗はEvaluatingまたはBlocked、再開には照合必須。Abortedで任期を延長しない、規則に従い再評価。Commit後に旧generationへ戻さない。同じBearerの再取得も新epoch。突然死時は最終報告を前提にせずMailbox/Objective/Active Participants/外部成果物を利用。旧停止または隔離確認。未コミット成果物が必要なら事前承認済み回収手段のみ（既存WIP ref等）、なければ同一Target、固定成果物、安全候補を検討、不可ならBlocked。成果物を捨てて移譲しない。

## 16. Git & artifact contract

Gitをソフトウェア開発の標準共有手段とする。Git参照・repository identity・commit・作業状態・到達性を確認する。独自ブランチ/Worktree/merge/隔離管理を行わない。既存の許可済み同期・準備コマンドは決定論的起動可。暗黙commit/push/force-push/branch変更/reset/clean/merge禁止。repo識別は設定、URLのみで普遍IDにしない。完全OID（Git object format考慮）、資格情報付きURLを保存しない。

ArtifactRef = host_local {target_id,path,digest} | git_ref {repository_id,remote_ref,commit_oid,relative_path} | shared_uri {uri,digest}; required/optionalを区別。Workspace参照にもTargetと固定参照を保持。

| Source | Destination / condition | Result |
|---|---|---|
| HostLocal | 同Target、アクセス/同一性/固定状態確認 | permit |
| HostLocal | 異Target、未同期 | reject |
| HostLocal | 異Target、許可済み同期・内容確認 | permit |
| GitRef | 実行先にobject・実作業状態が一致 | permit |
| GitRef | 参照不能/不一致 | reject |
| SharedUri | 実行先権限で取得・内容確認 | permit |
| SharedUri | 認証/内容/到達性不明 | reject |

Authorityではなく移譲先Targetで検証。異Target間は通常Git commitを共有し準備後にTransfer。同一Target/共有FSならcommit強制しない。必須未コミット変更を無視しない。未追跡、ログ、生成物、LFS、submodule、テストデータ・実行環境も必要に応じ検証。optionalの欠落で無条件停止しない。

## 17. Persistence

Authority: markers（現在の権威状態を単一行に集約）, participants, targets, executions（current_grant_id）, execution_grants（各grant ID/seq/有効期限/失効/履歴）, session_bindings, mailbox_entries, deliveries, event_receipts, transition_log。VerificationResultは一意ID・run・現行証跡を参照可能な永続記録として保持（論理evidence領域、物理schemaをM1-02で固定）。進行中transferはMarkerから参照し、必要なら専用record。テーブル数を目的にしない。Host DB: Target/Execution/Grant/session control/Outbox/delivery/operation receipts。Markerの正本を複製しない。SQLiteはローカルFS、foreign_keys=ON、WAL、synchronous=FULLを初期値。transaction後ACK、migration版管理、非互換DBを初期化しない。disk full/corruption/write rejectを検証。CASはexpected revision/generationに一致する1行のみ更新、audit同transaction。

Session exclusivity: NOT NULLの(session_namespace,session_ref)を用い、released_at IS NULLの部分unique index。既存Attach/Resumeは起動前に予約、新規生成はID確定時に登録（可能なら生成→登録→推論の順）。ID前のNULL予約に依存しない。起動とID取得が不可分なら衝突時の安全停止/照合をBindingで実証。Authority内とHost内を排他、外部人間/他clientは正式なharness lockを用い、不明な排他を保証済みとしない。

## 18. Security / failure

Transport接続、Marker操作、Participant実行、Bearer操作、native権限、OS/外部サービス権限を分離。必要な制約はnative profile/OS sandbox等で強制、read-onlyをprompt/cwdのみで保証しない。強制不能ならfail-closed。外部本文、agent output、advisory、成果物、リモートパス/IDを非信頼データとして扱いpolicy・正本・権限へ昇格しない。shell文字列を無条件実行しない。OS ACL、SSH host key、認証済みTarget/Authority、未認証公開RPC禁止、秘密鍵/API key/OAuth複製なし。

Marker予算、Host同時数、任期、再任、委譲、retry、Mailbox/Outbox/sizeを制限。取得/強制不能なトークン・金額は厳密上限と称しない。切断中の新規所有者操作・所有権移動・再任・権限拡張・無許可委譲を拒否。既存の独立作業はGrant期限内継続。期限後は管理対象新規入力/再開拒否、安全停止要求。OS killは同一性確認済み管理対象のみ最終手段。Host異常終了や既送信外部操作は完全停止を保証しない。旧副作用不明なら競合書き込み禁止、停止・安全境界・外部隔離/遮断の証拠を要する。

Emergency stop: Execution / Marker / Target内管理対象 / Authority全体を区別、新規受付停止→取消→照合。未停止をCancelledにしない。他Markerを暗黙停止しない。

## 19. Operational UX

管理CLIで開始・停止・Bearer/任期・Participant/Target・移譲理由・Mailbox・障害・予算・権限・成果物・診断・許可済み復旧を人間/JSON出力で提供。通常待機、背景活動、再評価、利用不能、不明副作用、権限不足、到達不能、予算超過、能力未対応を区別。Blocked理由と復旧条件を具体化。自動復旧可能な場合は人間操作を要求しない。

## 20. Repository / contracts

Rust workspaceの責務: mace-core（純粋domain/policy）、mace-protocol（wire types/schema）、mace-runtime（Authority/Host/SQLite/Transport）、mace-bindings（native接続）、mace-cli（CLI/entry）。不要なcrate分割を避ける。Core境界はClock、IdGenerator、AuthorityStore、HostTransport、NativeBindingの責務をM1-01で固定（I/O実装・固有型をCoreに持ち込まない）。M1-06で全RPC型/enum/エラー/serialization/golden fixturesを固定し、両契約を先行ロックした後に依存実装を並列化する。変更は正本・ADR・契約テストを先に更新し、利用側を整合させる。

候補依存: Tokio, rusqlite, serde/serde_json, uuid, sha2, tracing, clap。版はM0の実測・ライセンス・保守性・三OS・セキュリティ・配布負荷・再現性からADRで固定。ハーネス固有ランタイムを他Binding/Coreの必須依存にしない。toolchainは既存rust-toolchain.toml、mise、Cargo.lock。docs/designは本単一正本のみ（将来分割なら同時に本書をarchive化）。tests/{contract,scenarios,fixtures}, experiments/{native-binding,governance,remote}, scriptsは必要な段階で作る。

## 21. Development & traceability

開発運用はAGENTS.mdと固定されたproject-local Skills、quality/profile.yamlに従う。Concept→Requirements/Technical Spec→ADR→Issue→PR→Evidence→Release Acceptanceの対応。Issueは担当範囲、依存、FR/NFR/INV/F/AC、正本版、変更可能契約、具体的受入条件・最小検証・証跡を示す。独立した仕様書にしない。実装者は局所完了ではなく共通目的を満たす。要求縮小、非互換、権限緩和、受入条件の無断変更禁止。

docs/delivery/traceability.yaml（machine-readable）に各ID→work unit/Issue→test ID→evidence/statusを記述し、CI entry pointで欠損/未割当/不正参照を検出。未着手段階のNOT RUNは明示し、RCでは必須未検証を失敗扱い。自己申告でpassにしない。M0-07、M1-14、M3-07の人間による明示Sign-offを必須とする（レビュー7の採用）。独立証跡を先に揃え、通常ticketの品質・自律統合と区別。release→mainの明示承認も別のゲート。

## 22. Milestones

M0-01初期化済み、M0-02正本化（既存計画との整合）、M0-02a fixture/証跡、M0-03 Claude、M0-04 Codex、M0-05 ACP、M0-06 Advisory、M0-07 Capability Matrix/Binding ADR/gate。fixture後M0-03〜05並列可。重要Probe未成立なら製品Bindingを開始しない。
M1-01 domain/境界trait → M1-06 wire契約型を先行固定 → M1-02 SQLite、03 ownership、04 term/policy、05 mailbox/registry、07 local runtime、08/09 native bindings、10 advisory/fallback、11 transfer、12 CLI、13 multi-scope検証、14 local autonomy evaluation。実装依存はIssue graphで管理。M1はローカル実証とRemote-ready wireを成立させる内部ゲート。
M2-01 SSH/attach、02 user-space常駐、03 connection epoch、04 per-execution outbox、05 ACK/stream隔離、06 2hop reconciliation、07 grant/self-fencing、08 Git/Artifact、09 remote transfer、10 recovery統合、11 Windows、12 remote multi-scope実証。M1の価値成立後に本格実装。リモート要件の延期・削減ではない。
M3-01 traceability、02実タスク比較、03長時間/停滞/復旧、04 native回帰、05 security、06 package/setup、07 RC統合、08 docs/release準備。M0〜M3はv0.1.0の範囲。Sign-offは§21。

## 23. Verification / Quality

T0 static/type/fmt; T1 pure state; T2 SQLite/wire/Binding contract; T3 synthetic integration/fault; T4 real harness/OS/SSH; T5 product comparison。ticketは変更範囲の最小十分検証（現行quality profile）で統合し、重い検証は実証ゲート・RCに集約。M0実機は選択の必須ゲート。Clock/ID/mock Binding/Transport/persistence failpoints/external resultを注入しsleep依存を避ける。property-based testで順序・期限・不変条件。各Binding共通＋固有契約テストと版付き証跡。

| ID | Fault | Expected |
|---|---|---|
| F-01 | 同時取得 | 最大1成功 |
| F-02 | 旧generation操作 | 拒否 |
| F-03 | 移譲中通信 | 永続保持 |
| F-04 | commit前crash | 新所有権なし |
| F-05 | commit後/activate前crash | 新epoch維持、Activeにせず復旧 |
| F-06 | native入力直後crash | Unknown、再注入なし |
| F-07 | ACK消失 | 再送・重複排除 |
| F-08 | seq欠落 | 当該cursor停止 |
| F-09 | stream整合性障害 | 無関係Marker配送継続 |
| F-10 | SSH切断 | grant内実行・イベント保持 |
| F-11 | Authority停止 | 独断所有権禁止 |
| F-12 | Host再起動 | grant/実行照合 |
| F-13 | 多重attach | 旧接続拒否 |
| F-14 | PID再利用 | 無関係操作拒否 |
| F-15 | セッション競合 | 排他拒否 |
| F-16 | 権限強制不能 | 起動拒否 |
| F-17 | 必須Artifact到達不能 | 移譲拒否 |
| F-18 | 連続再任上限 | 無制限再任禁止 |
| F-19 | Advisory不正 | ルールfallback |
| F-20 | Advisory無応答 | 有限時間fallback |
| F-21 | Outbox不足 | 受付制限/欠落明示 |
| F-22 | SQLite書込失敗 | 未永続ACK禁止 |
| F-23 | 旧実行停止不能 | 競合書込禁止 |
| F-24 | 外部正本変更 | 暗黙採用禁止 |
| F-25 | native自動再開競合 | 重複再開抑止 |
| F-26 | 同operation ID異内容 | 整合性違反 |
| F-27 | suspend復帰 | grant再検証 |

各faultの手順・期待/実測・対象SHA・環境・仕様版・証跡・未確認を記録。2Project各複数Markerの同時実行に移譲・任期・断線・停止・配送障害・再接続・到達不能を注入し他Markerを止めない。性能: idle CPU/RSS、状態増加、Outbox/Mailbox、処理遅延、再接続、追加推論、移譲、native overhead。初期負荷100 Marker/1000模擬Participant（実LLM同時実行保証ではない）。M1実測から評価前に性能受入値固定。

## 24. Product evaluation

B0単一ネイティブ、B1固定Supervisor/Worker、B2自発的委譲/直接連携、B3 Mace。B1〜B3は同モデル/ハーネス/参加者数/権限/予算を可能な限り固定。モデル差・設定・cache・利用制限・順序を記録。専用fixture/承認済みrepoの初期状態、要求、制約、受入を固定。新機能、バグ、複数ファイルrefactor、独立レビュー、検証失敗復旧、調査実装、長時間、異Target引継ぎ。初期screening主要シナリオ3回以上、製品比較20異なるtask以上。正常と障害注入別、全試行と失敗を報告。

指標: acceptance pass rate, human intervention, completion time, inference usage, governance overhead, transfer fidelity, recovery success, unproductive repetition, native retention, communication integrity, operational footprint。観測不能はUnknown、実測と推定区別。
初期提案閾値: 重大安全/整合違反0、必須native回帰0、最良baseline比完遂率低下5pp以内、介入30%以上削減 or 完遂率10pp以上改善 or 回復20pp以上改善、追加Governance推論は観測総量10%以内を目標。M0後かつ比較前にEvaluation Planで具体値を固定、結果を見た変更禁止。試行数・失敗・分散・限界を記録、少数試行で統計的優位を断定しない。

Kill criteria: native重要Probe不成立、専用ツール依存、形式的再任/無駄交代、文脈損失が利益を恒常的に超える、介入増、native大幅喪失、汎用workflow/独自ハーネス化、重大安全/排他/配送違反。原因を再設計、要求削減でpassにしない。

## 25. Release acceptance

| ID | Acceptance |
|---|---|
| AC-01 | 2以上の独立ハーネスの深いnative統合 |
| AC-02 | 専用ツール選択なしの通常経路 |
| AC-03 | 機械的任期終了・再評価 |
| AC-04 | 異種ハーネス間双方向協調と移譲 |
| AC-05 | 所有者変更後も通信/Active Participants維持 |
| AC-06 | 複数Project/Marker独立実行 |
| AC-07 | 異Target/SSH協調 |
| AC-08 | SSH断線後の永続イベント・外部実行照合 |
| AC-09 | 異デバイスで実成果物を使って継続 |
| AC-10 | 不正generation/二重所有/権限拡大拒否 |
| AC-11 | 不明副作用を無条件再実行しない |
| AC-12 | 対象三OSで導入・起動・停止・診断・復旧 |
| AC-13 | Conceptからのトレーサビリティ |
| AC-14 | 実タスク比較で自走価値を評価（§24） |
| AC-15 | 既存native機能と独立利用能力維持 |

安全条件は部分合格不可。未実測を対応済みとしない。RC freeze SHAに全静的解析・契約/状態/fault・実ハーネス・OS配布・複数デバイス/Marker・security・実task評価・docsを集約。修正は影響範囲再検証し同一SHA/配布bytes/証跡を関連付ける。証跡: SHA, spec version, env, harness version, command, expectation, actual, log/artifact, unknowns, PASS/FAIL/BLOCKED/NOT RUN。NOT RUNはpassでない。実装、統合、RC検証、人間受入、公開を分離。

## 26. Review resolution

| 最終レビュー | Final反映 |
|---|---|
| 1 Marker/Transfer | §8.2,15: ActivatedまでTransferring、Unknown/失敗/候補なし/受入待ち |
| 2 Renew fencing | §9.4: 同一有効Bearer Renewはterm_seqのみ |
| 3 RPC | §5.5,12.3: invocation.request、artifact.verify、execution.quiesce、advisory.request |
| 4 Verification | §7.7,10,11,12.3: evidence.record、CLI/イベント、信頼境界 |
| 5 Model | §12,13,17: inline/ref、型、独立Grant履歴 |
| 6 Advisory | §10.9: 強制read-only独立/フォーク可 |
| 7 Delivery | §6,20–22: 唯一正本、先行契約、明示sign-off、禁止抜け道、YAML、AGENTS運用分離 |

前回レビューのstream分離、Quiesce→prepare順、2hop照合、user-space、OS別実証、Marker権威行、NULL排他、M0実測、M1/M2区別を維持。

## 27. Remaining evidence gates

EG-01 2ハーネス正式境界; EG-02 native→外部実行; EG-03 入力/待機/再開/停止; EG-04 Advisory取得と隔離; EG-05 権限制約; EG-06 OS常駐/認証; EG-07 SSH回復; EG-08 Git異デバイス移譲; EG-09 実task価値。EG-01〜05はM0主要条件。現時点は全てNOT RUN（実測結果をIssue/証跡で更新）。設計の確定と実測結果を混同しない。

## 28. Review / implementation discipline

Architectureの依存方向、correctnessの状態遷移・障害、native feasibilityの一次証跡、governanceの有限性、deliveryの契約先行・依存、product qualityの反証可能性を評価する。欠陥はFR/NFR/INV/F/ACと対象契約を特定して修正する。追加実装より既存技術で同等以上の解を優先するがConceptは縮小しない。

## 29. Primary references

[Claude Hooks](https://code.claude.com/docs/en/hooks), [Mods](https://code.claude.com/docs/en/plugins/mods/reference), [Agent Teams](https://code.claude.com/docs/en/agent-teams), [Codex app-server](https://developers.openai.com/codex/app-server/), [external backend proposal](https://github.com/openai/codex/issues/33131), [ACP](https://agentclientprotocol.com/), [JSON-RPC](https://www.jsonrpc.org/specification), [SQLite](https://sqlite.org/), [SQLite indexes](https://www.sqlite.org/lang_createindex.html), [OpenSSH](https://www.openssh.com/), [Git](https://git-scm.com/docs)。公開仕様は実機検証の代替ではない。

**Independent execution. Transferable ownership. Finite terms.**
