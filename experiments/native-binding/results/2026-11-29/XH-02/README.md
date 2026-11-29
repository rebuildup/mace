# XH-02: native wait/notify の実証（#98 発展、#110 前哨）

2026-11-29 実施。XH-01 の CLI 自発的協調に対し、opencode plugin へ `mace_await`
custom tool を追加し、**ネイティブ tool 呼び出しによる delivery 待機**を検証した。

## 構成

- authority: `mace authority serve`（port 64819、db=.mace/authority.db）
- marker: `88d7d816-666b-4248-bb98-554ff0ae9332`（generation 0）
- participant A: `aaaaaaaa-…-c1`（claude-code 系）、B: `bbbbbbbb-…-b2`（opencode 2.4.2, seaglass-alpha-free）
- plugin: `~/.config/opencode/plugins/mace.ts` に `mace_await` tool を追加
  （delivery.list を 2s 間隔で poll、timeout_ms まで block）

## フローと証跡

1. `opencode-await.log`（run-1）: await が 240s timeout まで block → `null`。
   原因は endpoint 未検出（`.mace/authority.json` 不在）。**block 動作自体は確認**。
2. `opencode-await2.log`（run-2）: `.mace/authority.json` 設置後も await の
   結果が agent に「display」されず、agent が複数回 retry。
3. `opencode-await3.log`（run-3）: string 返却に変更したところ framework が
   `"output" in s` を要求するエラーを返却。agent は CLI `mace delivery list` に
   fallback し、`task:compute-fib7` を発見 → fib(7)=13 → `reply:fib7=13` を
   native_reply delivery `6335e695-…` として submit（`7df1edef-…` は重複 submit）。
4. `opencode-await4-contract-fix.md`（run-4）: V2 plugin API の一次仕様で契約を
   確定 — executor は `{ content: string }` を返す（`{output}` は tool 定義の
   `output` JSON Schema 宣言が必須）。`{content}` 返却に修正後、tool エラー
   なしで poll→timeout→`null` 返却を実測確認。

## 判定: conditional

- plugin tool の native 呼び出し → authority RPC → block/poll は機械的に動作
- ToolResult 契約は run-4 で確定・修正済み（`{content}` 必須）。残る論点は
  (a) await 中の delivery 到着を agent の turn にどう届けるか（tool が
  長時間 block する間の UX/タイムアウト）、(b) outer execute 経由の結果表示、
  の2点。協調自体は CLI fallback で完結済み
- 製品化では `delivery.await` wire method（long-poll）+ plugin tool の直接
  結果返却が必要 → #110 に集約

## 残課題（#110 へ）

- authority 側 long-poll/notify（events stream 購読）による server-driven wait
- plugin tool の結果返却契約の各ハーネス差異の吸収
- duplicate reply submit（agent の retry によるもの。idempotency は delivery_id で担保される設計）
