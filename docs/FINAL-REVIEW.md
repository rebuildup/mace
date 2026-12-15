# Technical Design v1.0 RC1 — 最終レビュー記録

- Source: 2026-11-29ユーザー提供の第三者レビュー（内容転記・構造整理。逐語原本ではない）。
- Verdict: 条件付き合格。以下7点を修正してv1.0 Finalとし、M0へ進む。
- Concept v1.0の目的・原則・要求の縮小を含まない。
- Architecture A / Correctness B+ / Native Feasibility A- / Governance A- / Engineering Delivery B+ / Product Quality A。
- 評価: FR/NFR→INV→F→ACの貫通、Rust 5 crate、単一Authority SQLite、M0 evidence gate、T0〜T5、B0〜B3比較は堅実。複数エージェント並行実装前に以下を修正する。

## R1 Marker / Transfer状態機械
影響: FR-02/03, INV-01/02, F-05, M1-01/11。
RC1 §8.2のCommit→Activeは§15.6のCommitted→Activating→Activated/ActivationUnknown/RecoveryRequiredと矛盾する。通常Mailbox配送やLease監視が未起動Bearerへ走り、二重入力や誤タイムアウトになる。TransferringをActivatedまで維持し、Activation確認でActive、失敗/UnknownでEvaluating/Blocked。Unowned→Blocked（適格候補なし）、Evaluating→Awaiting（Finish検証待ち）を追加。

## R2 Renewとgeneration
影響: FR-04, INV-02/03, §9.4/12.3, M1-03/04。
同じBearerのRenewでgenerationを増加させると、旧generationの正常なin-flight操作を誤拒否する。推奨はgeneration（排他フェンス）とterm_id/term_seqを分離し、通常Renewはtermのみ進める。Bearer変更、Unowned/Blockedからの再取得、強制回収後の再割当でgenerationを増加。代替のownership.syncと二相切替は過剰。

## R3 RPCとInvocationシーケンス
影響: FR-05/07/10/12, §5.5/10.5/15.2/16.3, M1-06/07, M2-08。
Host→AuthorityのNative Invocation相談（認可・route・外部Execution登録）、Artifact/Git到達性（artifact.verify又はprepareのrequired_artifacts）、Quiesce確認（inspectか専用RPC）、Advisory要求（mode又は専用RPC）が欠落。双方向RPCかイベント駆動かを決め、Invocation捕捉→認可→別Host開始→元Invocationへの応答を一つのシーケンスとして固定する。

## R4 Verification evidence
影響: FR-15, NFR-08, §4.2/10.4/10.12/10.13, M1-04/10/14。
連続失敗・Finish・Closedの判断に外部検証を使うが、誰がいつ検証し、どの形式/API/CLIで投入するかが未定。VerificationResult（evidence_id, marker_id, acceptance_ref, commit_oid?, outcome Pass/Fail/Error, summary_ref, verified_at等）とmace marker record-evidenceまたはverification.completedを規定。

## R5 データモデル / serialization
影響: INV-07/11, §12.1/13.2/14.4/17.1, M1-02/06, M2-04。
EventEnvelopeにinline payloadとpayload_refの使い分けを定義（1MiB制約と整合）。Grant更新と照合・監査のためexecution_grantsを独立させるかcurrent_grant_id＋履歴を設ける。ID UUID v4/v7、counter i64非負、UTC RFC3339、sha256:<hex>、snake_caseなど基本型を固定。

## R6 Advisory isolation
影響: FR-04/08, §10.5/10.9, EG-04, M0-06, M1-10。
同一セッションの一時的ツール権限制限がないと助言が死文化する。既存セッションで動的制限できない場合は、read-only権限を強制した独立判断セッションまたはフォークへ文脈と証跡参照を渡す方法を認める。プロンプトのみで強制したと扱わない。

## R7 Agent delivery
影響: §20〜22/25/6.5, AC-01/13。
- RC1単一統合文書と8分割案のどちらを正本とするかM0-01/02で固定し、二重正本を禁止。
- M1-01 Domain＋境界Trait（Clock, IdGenerator, AuthorityStore, HostTransport, NativeBinding）→M1-06 Wire契約型を直列ロック、その後に依存実装を並列。
- M0-07、M1-14、M3-07はAI単独PASS確定不可、人間の明示的Sign-offを必須。A-02の専用ツール誘導、非公開内部ファイル書換え等の抜け道を禁止。
- docs/delivery/traceability.yaml等の機械形式でFR/NFR/INV/F/AC→Issue→Test→Evidenceを追い、CIで未割当・NOT RUNを検出。aude-skills運用はAGENTS.mdに分離。

## 判定の扱い
7点を反映したFinalを確定し、これ以上の抽象設計レビューを繰り返さずM0を開始する。M0で正式なA-02の拡張点がない場合は上流拡張、別ハーネス、接続モデルの再設計を検討し、Conceptの要求を下げて合格とはしない。最終チェックはFinal §26。Sign-offはマイルストーンのみで、通常ticket PRとrelease→mainの運用権限を区別する。
