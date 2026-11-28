# Mace v0.1.0 開発計画

Concept v1.0 / Technical Design v1.0 Finalを参照する。M0-01完了（d3bf32e、Windows setup/test/lint/buildは初期化報告）。M0-02は正本とIssue/traceabilityの整備。RC1のM0-02 fixtureはM0-02aとして分離し、それ以外のIDを変更しない。全M0〜M3をrelease-0-1-0に統合する。

| Gate | Scope | Exit |
|---|---|---|
| M0 | fixture, Claude/Codex/ACP, Advisory, Capability Matrix | A-01〜14/EG-01〜05。重要Probeが未成立ならBLOCKED。M0-07の明示Sign-off |
| M1 | local multi-scope, domain/wire, SQLite/ownership/policy/mailbox, two bindings, transfer, CLI | M1-01→M1-06を契約先行固定して依存実装を開始。M1-13統合、M1-14価値実証・Sign-off |
| M2 | SSH/user-space/attach/outbox/ACK/two-hop/grants/Git/transfer/recovery/Windows | 異Targetの成果物を伴う実協調、断線復旧、多重Marker、三OSの実測 |
| M3 | traceability/evaluation/long-run/native regression/security/package/docs/RC | 同一候補SHAのT0〜T5/AC-01〜15、M3-07 Sign-off、release→mainは別途明示承認 |

通常ticketは局所T0〜T3、必要なProbeのみ実機、重いT4/T5・配布はマイルストーン/RCに集約。計画の作業単位・依存・受入はGitHub Issuesがdurable SoT。traceability.yamlで契約と証跡を追う。公開日・実装完了・実測PASSは未確定。
