# Technical Design v1.0 RC1 — historical source record

Status: Superseded by [Final](TECHNICAL-DESIGN-v1.0.md).  
Provenance: 2026-11-29の対話で提示されたRC1の内容に基づく構造・差分の転記。逐語的な原本ファイルのエクスポートではない。実装の正本として使用しない。

RC1はConcept v1.0に対する29節の最終設計候補であった。以下の節番号は入力資料の対応を保存する。Finalは要求・設計・テスト・受入IDを引き継いでいる。

| Part | RC1の節と内容 |
|---|---|
| I | 1 Product Goal・FR-01〜15/NFR-01〜08; 2 Normative/Provisional/Evidence Gate; 3 Authority/Host/Binding/Transport; 4 Scope/ObjectiveAnchor |
| II | 5 Native Binding contract・invocation routing・宛先; 6 Experiment A（A-01〜14、EG-01〜05） |
| III | 7 Domain Model; 8 Marker/Execution/Delivery状態機械、INV-01〜15; 9 Term/Lease/Grantと数値; 10 Mandatory Policy/Advisory |
| IV | 11 CLI・ローカル/SSH・ユーザー空間常駐・三OS; 12 JSON-RPC 2.0/JSONL・push-assisted pull・attach排他; 13 Execution別Outbox/ACK; 14 二段配送・復旧 |
| V | 15 Preflight/Quiesce & Freeze/Prepare Target/Commit/Activate; 16 Git・Artifact到達性 |
| VI | 17 SQLite権威行・永続化・セッション排他; 18 権限・self-fencing・停止; 19 UX |
| VII | 20 Rust 5 crate・依存; 21 正本・agent alignment・traceability; 22 M0〜M3 |
| VIII | 23 T0〜5、F-01〜27、100 Marker/1000模擬Participant; 24 B0〜3、20 task、評価閾値・kill criteria; 25 AC-01〜15、RC gate |
| IX | 26 前回レビュー反映; 27 EG-01〜09; 28 review request; 29 primary references |

RC1時点で残っていた具体的な記述（レビューの対象）:
1. MarkerはTransfer CommitでActiveに遷移する一方、TransferはActivatedまで続く。ActivationUnknown・候補なし・Finish検証待ちのMarker遷移が不足。
2. 通常Renewでもgenerationを増加させる設計。実行中Hostとの世代同期手段が不足。
3. RPC一覧にHost→AuthorityのNative Invocation要求、Artifact確認、Quiesce、Advisoryの契約がない。
4. 外部検証をGovernance/Finishで参照するが、実行主体・VerificationResult・投入経路の契約がない。
5. EventEnvelopeはpayload_refのみ、inlineデータ・型規約が未定。Grantはexecutionsに統合され履歴が未定義。
6. Advisoryは既存セッションの動的権限制限のみを想定し、独立read-only判断セッション/フォークが未定。
7. 単一正本と分割案の関係、Domain/Traitとwire契約のロック、ゲートの独立性/人間Sign-off、禁止例、traceability機械形式、AGENTSへの開発契約分離が未確定。

最終レビューの7点は [review record](../reviews/FINAL-REVIEW.md) を参照する。Final §26に対応を明記した。ここに重複した実装仕様を維持しない。
