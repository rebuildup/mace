# ADR-0011: Evidence Gateを能力認定境界として扱う (#276)

Status: Accepted
Date: 2026-12-02
Related: ADR-0006, ADR-0010, Technical Design v1.0 Final §5–6/§27, Issue #8, Issue #276, DEVELOPMENT-PLAN G2。

## 背景

#255 / PR #256 で #8（M0-07 Evidence Gate）を M1〜M3 全体の着工条件から外し、製品 Binding の正式接続と Evidence Gate 判定へ限定した。しかし Issue 本文と traceability では #8 が M1-08/M1-09 の実装依存として残り、候補Binding実装と正式サポート認定の境界が曖昧だった。

## 決定

1. Evidence Gate（#8）は能力成立と正式サポート認定の境界であり、着工許可ではない。
2. M1-08/M1-09 の候補Binding実装は、実装依存（#9, #10, #15）の成立後に #8 sign-off を待たず着手できる。
3. Issue / traceability は `depends_on` を実装依存、`acceptance_depends_on` を受入・正式認定依存として分離する。#8 は M1-08/M1-09 の `acceptance_depends_on` に置く。
4. #8 未成立の能力を verified・正式対応・PASS として扱わない。候補実装は capability profile と証跡で conditional / unverified を維持し、正式認定は #8 と後続受入で行う。

## 帰結

- M1-08/M1-09 は candidate として実装・局所検証できる。
- #8 sign-off、A-01〜14 / EG-01〜05、正式サポート認定の条件は変更しない。
- #18 以降は #16/#17 の実装成果が land した範囲から独立着手できる。
