# XH-10: native_reply 相関返却の非誘導検証（#110）

2026-11-30 実施。XH-09 で plugin-native submit〜consumed を確認したのに続き、
**native_reply の相関返却・受信側 ack・完了**を同じく非誘導プロンプトで検証。

## 構成

- XH-08/09 と同一 authority・marker（`1cbddf97-…`、gen=1）・participant
- 両側 opencode 2.4.2、plugin = #156/#152 適用版（`mace_send` の
  `mode:"native_reply"` + `reply_to` を使用）
- 実タスク: TASK4.md「6*7 を計算して結果を返せ」（repo 変更不要の最小 task）

## フロー（全て agent 自律、operator の mace CLI 操作なし）

1. **PB**（`pb-prompt.txt`）: `mace_await` で task delivery `7647bde8` を捕捉
   → binding 自動 `native_accepted`（delivered）→ TASK4 を読み
   **`mace_send(mode:"native_reply", reply_to:"7647bde8…",
   payload_ref:"reply:answer=42")`** で相関 reply `54cb176c` を送信
   → `mace_complete` で task delivery を consumed に。
   送信側から reply 自身の complete も試行したが、受信側 accept 前のため
   拒否されるプロトコル順序を自然に踏んだ（XH-06 と同じ正しい順序）。
2. **PA（send 側、`pa-send.log`）**: `mace_send` で task delivery 送信後に
   セッション終了（XH-09 と同じ agent 判断パターン）。
3. **PA（receive 側、別 session、`pa-receive.log`）**: `mace_status` で
   actionable=1 を検知 → **`mace_await(delivery_id="54cb176c…")`** で reply を
   捕捉（自動 native_accepted → delivered）→ reply_to 相関を確認して
   **`mace_complete`** → **`consumed`**。最終報告で「B's answer is 42」を
   正しく読み取った。

## 判定

- **成立**: submit → native wait → binding ack → native_reply（reply_to
  wire 相関保持）→ 受信側 native wait/ack → consumed、の全経路が
  **plugin native tools のみ・プロンプト非誘導**で完結。
  #110 の「native_reply 自動照合」について、少なくとも agent が
  `reply_to` を指定して送れば wire レベルで相関が保持され、受信側が
  `mace_await`/`mace_status` で識別・完了できることを実証。
- **正直な記録**:
  - `reply_to` の「自動」照合ではない — 送信側 agent が `reply_to` 引数を
    自分で指定した。receiver 側の filter（#144/#149）は存在するが
    今回の await は delivery_id 直接指定。完全自動照合は未達。
  - PA の send→receive は別 session（`pa-receive.log`）。同一 session での
    await→reply→resume の連続性は XH-07（誘導付き）と XH-05 の範囲。
  - 同一 harness（opencode↔opencode）。異種×非誘導は依然未検証
    （claude OAuth / codex quota）。
  - PA send 側が await せず終了する傾向は 2 run 連続で観測
    （agent の turn 終了判断。delivery は durable なので機能上の問題ではない）。

## 証跡ファイル

- `pa-prompt.txt` / `pb-prompt.txt` / `pa7-prompt.txt`: 非誘導プロンプト
- `pa-send.log` / `pb.log` / `pa-receive.log`: 全 agent 出力
- `d-task.json` / `d-reply.json`: 両 delivery の最終状態
  （task=consumed、reply=consumed、`reply_to` 相関保持）
- `TASK.md`: 配信された作業指示
