# XH-09: plugin-native submit を含む非誘導協調ループ（#110/#156 検証）

2026-11-30 実施。XH-08 で残った「submit が agent 自発 CLI 依存」を、
#156 で追加した `mace_send` native tool により解消できるかを、同じく
**コマンド列・ツール名なしの最小限プロンプト**で検証した。

## 構成

- authority: `mace authority serve`（loopback、`Temp/mace-xh08/authority.json`、
  `mace 0.0.2` debug build = release-0-1-0 `8f17b81` 相当 + `mace mcp` 入り）
- marker: `1cbddf97-404b-4174-a261-b4d2604cd7bc`（XH-08 と同一、gen=1、
  Git ObjectiveAnchor @ `faf3d5d`）
- participant A/B: `aaaa…a1` / `bbbb…b2`（両方 opencode 2.4.2）
- plugin: `~/.config/opencode/plugins/mace.ts` = #156/#152 適用版
  （`mace_status`/`mace_send`/`mace_await`/`mace_complete` + output schema）
- 実タスク: `calc.py` に `square(n)` + `test_square`（TASK3.md、repo 外配置。
  repo 内 TASK.md は `f05d909` で除去し filesystem バイパスを遮断）

## 結果: **submit〜consumed の全経路が plugin-native tools のみで完結**

1. **PB 起動**: `mace_status` → `mace_await(participant_id=PB, 300s)` を
   自発選択して native long-poll 待機（`pb.log`）。
2. **PA 起動**: work order を読み `mace_status` で状態確認後、
   **`mace_send` tool を自発選択**して delivery `cb85ffbb-0523-…` を submit
   （`pa.log`。CLI 呼出ゼロ — XH-08 では `mace delivery send` CLI だった）
3. **receiver ack**: PB の `mace_await` が delivery を捕捉 → plugin が
   `native_accepted` を binding 駆動で自動報告 → `delivered`。
4. **実作業**: PB が TASK3.md を読み `square` 実装 + `test_square` →
   pytest 2 passed → `git commit 77a8228`。
5. **結果返却**: PB が **`mace_complete`** で
   `result_ref=reply:answer=77a82283c9486f0fc0ebfcb58f4973d2ac1ea959`
   → **`consumed`**（`d-task.json`）。

## 判定と正直な記録

- **成立**: submit（`mace_send`）→ native wait（`mace_await`）→ binding 自動
  ack → 実作業 → native complete（consumed）まで、**両側とも plugin native
  tool のみ**で完結。operator の mace CLI 操作・プロンプトによるツール名/
  コマンド誘導は一切なし。#110 の「plugin native 呼び出し」要件を opencode
  surface では充足。
- **PA の未完区間**: PA は `mace_send` 後にセッションを終了し、
  `mace_await` による consumed 捕捉・独立検証の出力がない（agent の判断）。
  delivery 自体は PB 側の native tools のみで consumed まで到達したため
  ループ成立には影響しないが、「originator が結果を受領・検証する」脚は
  今回未実証（XH-08 では実施済み）。
- **試行錯誤の記録**: PB run-3/4（`pb-run3-bypass.log`/`pb-run4-stale-delivery.log`）は
  (a) repo 内 TASK.md による filesystem バイパス、(b) 前回 smoke delivery
  `283c2545` への誤 await、(c) authority sqlite 直接探索、をそれぞれ
  示した。運用上の教訓: (i) 作業指示ファイルは repo 外に置く、
  (ii) 実験前に stale delivery を terminal にする、(iii) agent が内部
  DB を覗く行動は協調証跡に含めない。
- **残存条件（#110 open 継続の根拠）**: 同一 harness（opencode↔opencode）。
  claude-code は OAuth 失効・codex は quota 切れで非誘導の異種 run は未実施。
  claude-code 向けには #158 の `mace mcp` + `.mcp.json` で native tool 面を
  追加済み（harness-level 検証は認証回復待ち）。

## 証跡ファイル

- `pa-prompt.txt` / `pb-prompt.txt`: 非誘導プロンプト全文
- `pa.log` / `pb.log`: 両 agent の全出力（tool 自発選択の一次証跡）
- `pb-run3-bypass.log` / `pb-run4-stale-delivery.log`: 失敗試行の一次証跡
- `d-task.json`: delivery `cb85ffbb…` 最終状態（consumed + result_ref）
- `git-log.txt`: repo の commit 履歴（`77a8228 add square`）
- `TASK.md`: 配信された作業指示
