# ADR-0003: 最終設計の確定と開発ゲート

Status: Accepted for design; evidence gates not run  
Date: 2026-11-29  
Related: ADR-0001, ADR-0002; M0-02 / #1.

Concept v1.0を凍結し、Technical Design v1.0 Finalを単一の技術正本とする。RC1および最終レビューの内容は履歴記録として保持する（対話からの内容転記であり逐語エクスポートではない）。8分割の同時正本は採用しない。

Final §26の7点を採用する。通常Renewでは所有権epochを変えずtermを進める。TransferはActivation確認まで通常配送しない。Native Invocationは双方向RPC。外部検証には認可済み証跡契約。Grant履歴を独立、基本型とinline/refを定義。Advisoryは強制read-only独立セッションも許容する。M1-01とM1-06を先に固定する。

レビューの人間Sign-offはM0-07/M1-14/M3-07の三ゲートに限定する。通常ticketの自律landingやrelease PRの明示承認とは別。機械検証・独立レビューを先に行う。ネイティブ未成立を代替CLIや未実施証跡で通過させない。レビュー原則・上位要求の変更ではなく設計具体化。初期化済みtoolchain/skills lockは維持する。

M0-02aにfixtureを割り当て、初期化時のM0-02正本化とRC1のfixture番号衝突を解消する。残りIDは保持する。Linearの実在確認・GitHub設定reconcileは別運用残件とし、架空の設定や期限を作らない。
