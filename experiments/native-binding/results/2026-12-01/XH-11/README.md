# XH-11: 異種ハーネス × 非誘導協調（codex PA / opencode PB、CLI 経路）

2026-12-01 実施。XH-08〜10 が同一 harness（opencode↔opencode）に限定されて
いた #110 の最大ギャップ「異種ハーネス × 非誘導」を検証。

## 構成

- XH-08 と同一 authority・marker（`1cbddf97-…`、gen=1）・participant
  （PA=`aaaa…a1`、PB=`bbbb…b2`）
- **PA = codex CLI**（`codex exec`、GPT 系）、**PB = opencode 2.4.2**
  （plugin = #164/#165 適用版）
- 実タスク: TASK5.md「`cube(n)` を calc.py に追加 + test_cube + commit +
  native_reply」（repo を `faf3d5d` に reset して実施）
- プロンプトは両側とも非誘導（`pb-prompt5.txt` / `pa-prompt8.txt`、
  ツール名・コマンド名を含まない。「Mace coordination tools available」
  のみ）

## フロー（全て agent 自律）

1. **PA(codex)**: 作業指示を `mace.exe delivery send`（CLI、agent 自発選択）
   で PB へ送信 → delivery `b9bfb1a6` = `host_accepted`。
   - 補足: codex は `mace/mace_status`・`mace/mace_send` の MCP tool を
     発見したが `approval policy is never` で拒否され CLI に fallback
     （`pa-xh11.log` L43-51）。環境設定起因であり Mace 側の欠陥ではない。
2. **PB(opencode)**: plugin notify で delivery を検知 → binding 自動
   `native_accepted`（`delivered`）→ TASK5 を実行（cube 追加・pytest
   2 passed・commit）→ `mace_complete` で `consumed`
   （result_ref = commit sha）→ `mace_send(mode:"native_reply",
   reply_to:"b9bfb1a6…")` で相関 reply `cf14014c` 送信 → consumed。
3. **PA(codex)**: `delivery await --reply-to b9bfb1a6` で reply を捕捉
   → `git log`/pytest で独立検証 → 両 delivery consumed・commit sha
   `cb36eee5ff7b521cbe57ccc29cb386e83e6e79b1` を正しく報告。

## 判定

- **成立**: 異種ハーネス（codex ↔ opencode）× 非誘導プロンプトで、
  work order → receiver ack → 実作業 → native_reply（reply_to 相関）→
  sender 検証、の全経路が agent 自律で完結。#110 の
  「heterogeneous × unguided」は本 run で実証。
- **正直な記録**:
  - PA 側 transport は **CLI**（codex exec の approval policy が MCP
    tool call を拒否したため）。native-tool 経路としての MCP 証明は
    XH-12 に分離。
  - PB の commit に `__pycache__/*.pyc` が混入（`git add -A` の agent
    判断。機能影響なし）。

## 証跡ファイル

- `pa-prompt8.txt` / `pb-prompt5.txt`: 非誘導プロンプト
- `pa-xh11.log` / `pb-xh11.log`: 全 agent 出力（MCP approval 拒否の
  記録を含む）
- `TASK5.md`: 配信された作業指示
- `xh11-run.sh`: 実行スクリプト
- delivery 最終状態（authority.db）: `b9bfb1a6`=consumed、
  `cf14014c`=consumed（`reply_to` 相関保持、result_ref=commit sha）
