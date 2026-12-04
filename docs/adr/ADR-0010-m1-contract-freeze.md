# ADR-0010: M1-01/M1-06 Domain・Wire 契約の固定 (#9 / #10)

Status: Accepted  
Date: 2026-12-02  
Related: ADR-0006, ADR-0007, ADR-0009, Technical Design v1.0 Final §3–4, §7–10, §12–15, Issue #9, Issue #10, DEVELOPMENT-PLAN G2。

## 背景

v0.1.0 の製品実装を並列化するには、Domain 型・状態機械・境界 Trait（M1-01）と Wire RPC 契約（M1-06）を先に固定する必要がある（DEVELOPMENT-PLAN「M1-01 Domain＋境界Trait → M1-06 wire型を固定し、その後に依存実装を並列化」）。#8 Evidence Gate は製品 Binding 接続（M1-08/M1-09）のみに限定され、これらの契約固定は #8 非依存で先行する。

## 決定

### 1. 契約固定 SHA

以下を `release-0-1-0` 上の契約固定点とし、これ以降の依存 Issue（M1-02 以降の実装系）はこの SHA を前提として着手する。契約変更は additive でも別 Issue・別 PR で行い、固定 SHA を遡って書き換えない。

| 契約 | 固定 commit | merge commit | 内容 |
| --- | --- | --- | --- |
| M1-01 Domain | `8dc2d68` | `8ee5984`（PR #257） | `mace-core` 型・状態機械・境界 Trait ＋ `tests/contracts.rs` table-driven 契約テスト |
| M1-06 Wire | `7437048` | 本 PR の merge commit | `mace-protocol` TD §12.3 全 RPC 型・golden fixtures・負例契約 |

### 2. Wire 契約の要点（TD §12.3 全 surface）

- `host.hello/attach/status`、`invocation.request`（H→A）、`execution.prepare/start/inspect/quiesce/cancel/grant`、`artifact.verify`、`advisory.request`、`delivery.*`、`events.*`/`streams.*`、`evidence.record`、および暫定 `admin.*` を型付きで固定。状態変更系は `operation_id` を必須とする。
- `check_hello_compatibility`: protocol version 不一致は `ProtocolMismatch`、必須 capability 欠落は `UnsupportedCapability` で明示拒否（黙った交渉をしない）。
- `NonNegativeI64` は deserialize 時に負値を拒否（従来は `new` のみ検査で wire 経路を素通りしていた契約穴を修正）。
- `create_delivery`（`mace-runtime` store）は同一 `delivery_id`・異内容の再送を `ConstraintViolation` で拒否（F-26）。同一内容の再送は記録済み状態を返す。

### 3. 検証証跡

- `cargo test -p mace-protocol` — unit 11 + golden 17 PASS（全 method の request/response fixture、負例 fixture、canonical ルール）。
- `cargo test -p mace-core` — unit 23 + contract 21 PASS（M1-01）。
- `cargo test -p mace-runtime` — 35 PASS（same-id-different-content 拒否を含む）。
- `cargo clippy` / `cargo fmt` / tracecheck planning — すべてクリーン。

## 影響

- M1-02（SQLite 権威状態）以降の依存実装は本 ADR の固定 SHA を契約前提として並列着手可能。
- `admin.*` は暫定 v0.0.1 管理面であり、M2 製品 surface の確定時に再審査する。
- PR #141（v0.0.2 → main）の release 承認とは独立。本契約は `release-0-1-0` 系統にのみ適用する。
