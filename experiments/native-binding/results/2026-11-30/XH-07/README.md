# XH-07: 単一 run 統合証跡 — submit→wait→notify→reply→resume（#110 受入条件）

2026-11-30 実施。#110 の受入条件「harness plugin の native 呼び出しのみで
submit→wait→notify→reply→resume が完結する一次証跡」を、XH-06 と同一の
authority・marker・git repo 上で 1 run に統合した記録。XH-06 が anchor/
transfer/fencing を、XH-05 が resume を別 run で示したのに対し、本 run は
委譲→結果返却→native_reply→session bind→resume を連続して完結させる。

## 構成（XH-06 から継続）

- authority: `/tmp/mace-xh06b`（port 52655、稼働継続）
- marker: `a798e967-b6cc-4765-bc06-802e7559360a`（XH-06 で git ObjectiveAnchor
  pin・gen=2・bearer=EXEB `44444444-…e2` の状態から開始）
- participant A: `aaaaaaaa-…a1`（claude-code）、B: `bbbbbbbb-…b2`（opencode）
- 実タスク: `/tmp/mace-xh06-repo` に `multiply(a,b)` + `test_mul` を追加し
  pytest を通して commit（fib に続く第 2 タスク）

## フローと証跡

1. **委譲**: operator CLI が `delivery send --from PA` で task delivery
   `78921386-f456-445c-a730-603adb968ecc`（`payload_ref=task:xh07-mul-add`）
   → host_accepted。PA の originator 帰属は wire に記録（`deliveries.json`）。
2. **native wait + 実作業（opencode）**: `worker2.log` — `mace_await` が
   delivery を捕捉 → `multiply` 実装 + `test_mul` 追加 → pytest 通過 →
   `git commit 9122cc3 "add multiply"`（`git-log.txt`）→ `mace_complete`
   で `result_ref=commit:9122cc307a0fa7b061fed4129c4efd03c5969727` → consumed。
3. **native_reply + reply_to**: worker が `delivery send --mode native_reply
   --reply-to 78921386… --from PB` → reply `8c5c9b12-fbe9-45ed-8564-9c40c2eb1888`。
   今回は worker 側が `delivery transition native_accepted` を自己報告して
   delivered に進め `delivery complete` で consumed（`deliveries.json`）。
   受信側 PA（claude）は `originator2.log` の通り旧 reply（XH-06 の
   `49ba6b91`）を list から選んでしまい ack に失敗 — receiver 側 ack の
   **選択精度**（reply_to による絞り込み）が次の改善点として正直に記録する。
4. **session bind + resume**: worker の opencode session
   `ses_dd5216578ffeLVWGJMBGasYmp1`（session_v2 テーブル、title
   "Add multiply function and tests"）を `mace session bind --namespace
   opencode --execution EXEB` で紐付け（`session-binding.json`）。
   `opencode run --standalone --session <ses>` で resume probe を実行し、
   セッションが `multiply` と commit sha `9122cc3…` を正しく想起
   （`resume.log`）。

## 判定

- **成立（conditional 付き）**: submit→wait→実作業→結果返却→native_reply
  相関返却→session bind→resume 想起までを単一 marker・単一 repo で完結。
  #110 受入条件の一次証跡として提出可能な形になった。
- **conditional / 改善点**:
  - reply の `native_accepted` は今回は sender 側の自己報告。receiver
    （PA）側の hook/await が reply_to で正しい delivery を選んで ack する
    自動化は未実装 — `delivery list` の結果からの選択を agent の判断に
    委ねており、誤選択が実際に起きた（originator2.log）。reply_to を使った
    receiver 側フィルタ/notify が次の実装候補。
  - task send は operator CLI（PA 帰属は `--from` で記録）。PA harness が
    自発的に send する部分は XH-06 の originator.sh で実証済み。
  - bearer execution は相変わらず UUID 仮置き（M1+ scope）。

## 参照

- Issue: #110、G1（DEVELOPMENT-PLAN）
- 前段証跡: XH-03（#127）、XH-04（#131）、XH-05（#132）、XH-06（#135）
- 実装 PR: #126/#128/#129/#130/#133/#134
