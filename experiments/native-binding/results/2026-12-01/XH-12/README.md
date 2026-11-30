# XH-12: 異種ハーネス × 非誘導 × MCP-native 協調（codex PA / opencode PB）

2026-12-01 実施。XH-11 で codex の MCP tool が approval policy で
拒否された問題を `--approve-for-me` + repo 内 `.mace/authority.json`
で解消し、**両側が native tool 経路のみ**で完結する異種ハーネス
非誘導 run を実施。#110 の「heterogeneous × unguided × native tools」
の最も強い形の証拠。

## 構成

- XH-11 と同一 authority・marker・participant
- **PA = codex CLI**（`codex exec --approve-for-me`、`mace` MCP server
  経由で `mace_status`/`mace_send`/`mace_await`/`mace_complete` を使用）
- **PB = opencode 2.4.2**（plugin native tools）
- 実タスク: TASK6.md「`square(n)` を calc.py に追加 + test_square +
  commit + native_reply」
- プロンプトは XH-11 と同一の非誘導形（ツール名なし）

## フロー（全て agent 自律、CLI 不使用）

1. **PA(codex)**: `mace/mace_status` で状態確認 → **`mace/mace_send`**
   で work order `7bd3d979` を PB へ送信（payload_ref=TASK6.md）→
   **`mace/mace_await`** で reply を長時間待機。
   （`pa-xh12.log` の `mcp: mace/mace_*` 行が tool 呼出の一次証跡）
2. **PB(opencode)**: plugin notify → 自動 `native_accepted`（delivered）
   → TASK6 実行（square 追加・pytest 3 passed・commit
   `0de14b8e8248802a109c475c5f42680d5a649015`）→ `mace_complete`
   （consumed）→ `mace_send(mode:"native_reply", reply_to:"7bd3d979…")`
   で reply `3d68bccd` 送信。
3. **PA(codex)**: `mace_await` が reply `3d68bccd` を返却 → #166 の
   await-ack により `native_accepted` 自動報告（host_accepted →
   delivered）→ `git log`/`pytest` で独立検証（commit sha 一致、
   3 tests passed）→ `mace_complete` → **consumed**。

## 判定

- **成立**: 異種ハーネス × 非誘導 × **両側 native tool のみ**（CLI ゼロ、
  プロンプトによるツール誘導ゼロ）で、submit → binding ack → 実作業 →
  native_reply（reply_to 相関）→ 受信側 ack/complete → consumed、
  の全経路が完結。送信側・受信側ともに自発的ツール選択。
- **#110 への対応**: 「heterogeneous × unguided」は XH-11 で、
  「native tools 経路での異種連携」は本 run で実証。receiver ack の
  自動化は opencode plugin（#164）と `mace mcp` await（#166）の
  両経路で実装・実測済み。
- **正直な記録**:
  - codex 側で MCP tool を使うには `codex exec --approve-for-me` と
    repo 内 `.mace/authority.json`（endpoint fallback）が必要。
    これは codex の approval/sandbox 仕様であり Mace の欠陥ではないが、
    「設定なしでそのまま動く」わけではない点は dogfooding の既知制約。
  - commit に `.mace/authority.json` と `.pyc` が混入（PB の
    `git add -A` 判断。実害なしだが証跡として記録）。
  - `reply_to` の完全自動照合（送信側が reply_to を自動解決する機能）
    は未実装 — 本 run でも PB agent が `reply_to` を自分で指定。

## 証跡ファイル

- `pa-prompt8-xh12.txt` / `pb-prompt5.txt`: 非誘導プロンプト
- `pa-xh12.log` / `pb-xh12.log`: 全 agent 出力（`mcp: mace/mace_*`
  呼出ログを含む）
- `TASK6.md`: 配信された作業指示
- `xh12-run.sh`: 実行スクリプト
- delivery 最終状態: `7bd3d979`=consumed、`3d68bccd`=consumed
  （`reply_to` 相関保持、result_ref=commit sha）
