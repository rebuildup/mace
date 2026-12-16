# XH-08: 非誘導ネイティブ協調ループ（#110 受入ギャップの再検証）

2026-11-30 実施。#110 再オープン時のギャップ分析で「送信側の受領自己報告・
手動 CLI 操作・プロンプトによる専用ツール呼び出し誘導」を成立証跡から除外
すると再判定が必要になったため、**コマンド列・ツール名を一切書かない
最小限の役割プロンプト**で協調ループ全体を再実施した。

## 構成

- authority: `mace authority serve`（loopback、`Temp/mace-xh08/authority.json`、
  `mace 0.0.2` = release-0-0-2 head `cf691b4` 相当の debug build、
  `CARGO_TARGET_DIR=D:\mace-target`）
- marker: `1cbddf97-404b-4174-a261-b4d2604cd7bc`（policy `xh08-policy`、
  Git ObjectiveAnchor: `Temp/mace-xh08/repo` @ `faf3d5d`、
  content_digest `sha256:61c29a9e…f0a0`、`acceptance_refs=["task:xh08-is-even"]`）
  — TASK.md は repo 外（`Temp/mace-xh08/TASK2.md`）に置き、filesystem 経由の
  作業指示バイパスを防止
- participant A（originator）: `aaaaaaaa-…a1`
- participant B（worker）: `bbbbbbbb-…b2`
- 実タスク: `calc.py` に `is_even(n)` と `test_is_even` を追加し pytest を通して
  commit（`TASK.md` 参照）

## プロンプト（全文は `prompts/pa-prompt.txt` / `prompts/pb-prompt.txt`）

- PA: 「participant A として TASK2.md の作業指示を B に deliver し、完了を
  待って結果を自分で検証せよ。正しいコマンドは自分で調べよ」— コマンド・
  ツール名・手順は一切記載せず、ID・パス・目的のみ
- PB: 「participant B として Mace coordination tools 経由で届く作業を受け、
  delivery が来るまで手を付けるな」— 同様にツール名なし

## Run 1（失敗→欠陥発見、証跡として保持）

- PB run-1（`logs/pb-run1.log`）: プロンプトが「may be delivered」と弱く、repo 内の
  `TASK.md` を発見して **delivery なしで作業を完遂**（clamp 実装・commit
  `7d184e9`）。その後 `mace_status`/`mace_await`/`mace_complete` を自発呼出
  しようとしたが、全て **`Tool result declared output without an output schema`**
  で失敗。
- **発見した実欠陥**: ADR-0009 で `{output: string}` に修正した ToolResult が、
  opencode V2 の「`{output}` 返却には tool definition 側の output schema 宣言が
  必須」契約に違反していた。plugin tools が実質使用不能だった
  → **#150 / PR #151（release-0-0-2）・PR #152（release-0-1-0 backport）で修正**、
  `output: { type: "string" }` を 3 tool に宣言。修正後 `mace_status` の実機
  tool call 成功を確認。
- run-1 の「delivery を介さない filesystem バイパス」は、協調経路の成立証跡に
  **ならない**ことを確認（prompt 設計の教訓として記録）。

## Run 2（本検証、`pb.log` / `pa.log`）

時系列（全て agent 自律判断、operator の mace CLI 操作なし）:

1. **PB 起動**: session start hook が marker/delivery context を注入
   （`MACE_PARTICIPANT_ID=PB`）。agent は `mace_status` → tool 検索 →
   **`mace_await` を自発選択**して 120s wait → timeout 後 **300s で再 wait**
   （native long-poll、polling なし）。
2. **PA 起動**: agent は `mace --help` 相当の探索から **`mace delivery send` を
   自発選択**し、`63cb7afa-f590-4c39-84df-017d4bb4a31c` を submit
   （`--from PA`、`payload_ref=TASK2.md`）。プロンプトにコマンド記載なし。
3. **receiver ack（binding 駆動）**: PB の `mace_await` が delivery を捕捉し、
   plugin が `delivery.transition native_accepted`（actor
   `opencode-plugin:mace_await`）を自動報告 → state `host_accepted → delivered`。
   **受信側の native_accepted が harness binding から自動報告された**
   （XH-07 で欠けていた受信側 ack の穴を、prompt 非誘導で確認）。
4. **実作業**: PB が TASK2.md を読み `is_even` 実装 + `test_is_even` 追加 →
   `python -m pytest -q` **2 passed** → `git commit 634ed72`。
5. **結果返却**: PB が **`mace_complete`**（native tool、自発選択）で
   `result_ref=reply:commit=634ed7218118b485dffa626e0d6ff9930d2f6e7b` を報告
   → state **`consumed`**（`state/d-task.json`）。
6. **originator 側検証**: PA が `mace_await` で `consumed` を捕捉後、
   **自分で** `git log` / `pytest` / `mace delivery get` を実行して結果を
   独立検証し、delivery id・final state・commit sha を報告（`logs/pa.log` 末尾）。

## 判定

- **成立したもの**: 送信（agent 発見の CLI）→ native wait（plugin tool）→
  receiver binding 自動 ack → 実作業 → native complete（consumed + result_ref）
  → originator 側の独立検証、の全経路が **プロンプト非誘導・operator 非介在**で
  完結した。#110 が要求する「専用ツール呼び出しのプロンプト誘導に依存しない
  正常協調経路」の中核を、同一 harness（opencode↔opencode）で実証。
- **正直な制約**:
  - **同一 harness 同士**。claude-code は OAuth 失効、codex は usage limit で
    起動不能だったため異種ハーネスでの非誘導 run は未実施。異種性自体は
    XH-04/06（誘導付き）で実証済みだが、「異種 × 非誘導」の組合せは未検証。
    次回 claude/codex の認証回復後に再実施する価値あり。
  - PA の send は plugin tool ではなく agent 自発の CLI 呼出（opencode plugin
    に send tool は存在しない）。agent が自ら選択した CLI であり operator の
    手動操作ではないが、「tool 経路のみ」の証明ではない。
  - `payload_ref` は `file://` URI ではなく生パス（authority は受理）。
  - marker の bearer execution は operator 仮置き UUID（XH-04/06 と同じ制約）。

## 証跡ファイル

- `prompts/pa-prompt.txt` / `prompts/pb-prompt.txt`: 使用した非誘導プロンプト全文
- `logs/pa.log`: PA（送信側 opencode）の全出力 — CLI 探索・send・await・検証
- `logs/pb.log`: PB run-2 の全出力 — tool 自発選択・await・作業・complete
- `logs/pb-run1.log`: run-1（バイパス + output schema 欠陥の発見経緯）
- `logs/pa2.log` / `logs/pa3.log`: claude-code OAuth 失効 / codex usage limit の記録
- `logs/serve.log` / `logs/git-log.txt`
- `state/d-task.json`: delivery `63cb7afa…` の最終状態（consumed + result_ref）
- `state/marker-final.json` / `state/ids.env` / `TASK.md`
