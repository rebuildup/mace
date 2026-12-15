# XH-06: Git ObjectiveAnchor を保持した実タスク異種協調 + native_reply + term 境界 transfer（#110 / G1）

2026-11-30 実施。G1 が要求する「同一 Marker と Git の ObjectiveAnchor を保持し、
委譲・待機・結果返却・再開・任期境界での所有権移動まで実タスクで確認する」の
統合実証。XH-03/04/05 の個別証跡を 1 本の marker・1 つの実リポジトリで結合した。

## 構成

- authority: `mace authority serve`（loopback、`/tmp/mace-xh06b/authority.json`、port 52655）
- marker: `a798e967-b6cc-4765-bc06-802e7559360a`（policy `xh06b-policy`）
- **ObjectiveAnchor（Git）**: `source_kind=git`, `source_ref=file:///tmp/mace-xh06-repo`,
  `revision=11f009eb76640e5ecc7e03cc2e5c877be51f9cca`（init commit）,
  `content_digest=sha256:73b29246…c985`（`git ls-tree -r HEAD` の sha256）,
  `acceptance_refs=["task:xh06-fib-add"]`
- participant A（originator/bearer）: `aaaaaaaa-…a1`（claude-code 2.1.332, openrouter-free）
- participant B（worker）: `bbbbbbbb-…b2`（opencode 2.4.2, 同モデル）
- bearer executions: A=`33333333-…e1` → B=`44444444-…e2`
- 実タスク: scratch git repo `/tmp/mace-xh06-repo`（`calc.py` + `test_calc.py` + `TASK.md`）。
  TASK.md は「iterative `fib(n)` を追加し `test_fib` を書き、pytest を通して commit せよ」

## フローと証跡

1. **anchor pin（#134 の修正後）**: `marker create --anchor '{...git anchor...}'`。
   `marker inspect` で git anchor がそのまま保存されていることを確認
   （`marker-final.json`、修正前は admin 合成 anchor に置き換わっていた — 下記「発見した問題」）。
2. **ownership 取得 + 委譲（claude-code）**: `originator.sh` —
   `marker event ownership_acquired`（unowned→active, gen=1, bearer=EXEA）、
   `delivery send --from PA` で task delivery
   `c528e47f-c96d-4982-8b07-a691593346ec`（`payload_ref=file:///tmp/mace-xh06b-repo/TASK.md`、
   `originator=PA`）→ host_accepted（`d-task.json`）。
3. **native wait + 実作業（opencode, plugin tools）**: `worker.log` —
   `mace_await` が delivery を捕捉（native_accepted 自動報告）→ TASK.md を読み
   `fib` 実装 + `test_fib` 追加 → `pip install pytest` → `python -m pytest -q`
   **2 passed** → `git commit ddb1adf "add fib"`（`git-log.txt`）→
   `mace_complete` で `result_ref=commit:ddb1adf` → **consumed**。
4. **native_reply + reply_to（#133 の新機構）**: worker が CLI で
   `delivery send --mode native_reply --reply-to c528e47f… --from PB` を submit
   → reply delivery `49ba6b91-a082-4771-82b8-229030db6203` が host_accepted。
   受信側 PA（claude-code）の binding が `native_accepted` を報告（`ack.log`）→
   delivered。worker 側（opencode）が `delivery complete` で
   `result_ref=commit:ddb1adf` → **consumed**（`d-reply.json`、
   `reply_to=c528e47f…`・`originator=PB`・`address=PA` を wire レベルで保持）。
   初回 complete は HostAccepted で拒否され、受信側 accept を待つ正しい
   プロトコル順序が確認できた（`worker.log` / `complete.log`）。
5. **term 境界 transfer + activation（operator 駆動、XH-04 と同じ正直な記録）**:
   `transfer-session.log` — evaluating→transferring→`marker commit`
   （gen 1→2, bearer EXEA→EXEB, term_seq=2）→active。
   **Git ObjectiveAnchor は transfer・全 delivery を通じて不変（INV-14）**。
6. **generation fencing（INV-03）**: gen=1 の stale submit は
   `expected generation 1 but marker is at 2` で拒否、gen=2 の send は受理
   （`transfer-session.log` 末尾、`d-post.json`）。

## 判定

- **成立**: 単一の Git ObjectiveAnchor を pin した marker 上で、2 つの独立
  ハーネスが 実タスク委譲 → native wait → 実装・テスト・commit → 結果返却
  （consumed）→ native_reply 相関返却 → term 境界での所有権移動 → fencing を
  完結した。G1 の「XH-03 相当の異種協調を実タスクで実証」の中核を満たす。
- **使用した Mace surface**: `admin.marker.create`（anchor 対応 #134）、
  `admin.marker.event/commit`、`admin.participant.register`、
  `delivery submit/send/list/get/await/transition/complete`（`reply_to` #133、
  `originator` #128）、opencode plugin tools（`mace_await`/`mace_complete`/
  `mace_status`）、claude-code hook/plugin 経路。
- **session resume**: 本 run では未実施。XH-05（`admin.session.bind/get` +
  `opencode run --session` resume、`ses_dd54f5dc…` が `=55` を想起）で別途実証済み。

## 発見した問題（実証がバグを炙り出した例）

- **run-1（`/tmp/mace-xh06`、非収録）**: 同じ流れを admin 合成 anchor の marker で
  先に回したところ、`admin.marker.create` が wire の `objective_anchor` を
  **無視して policy_ref から admin anchor を合成**していることが判明
  （`marker inspect` で `source_kind=admin`）。Git anchor を pin する術が
  なかったため #134 で修正（完全 anchor は verbatim 保存、`{}` は従来動作、
  部分指定は InvalidArgument）。run-2（本証跡）が修正版での再実施。
- **payload_ref の表記揺れ**: originator.sh 内の repo path が fixture コピー時に
  `xh06-repo`→`xh06b-repo` へ機械置換され、実在しない path を指す
  `payload_ref=file:///tmp/mace-xh06b-repo/TASK.md` になった。payload_ref は
  locator 文字列で worker は cwd の TASK.md を読んだため実害なしだが、
  path の正確性は運用者責任として記録する。

## 未対応/制約（conditional）

- transfer の**判断**は operator/CLI 手動（XH-04 と同じ。advisory/governance
  駆動は M1+ scope）。
- bearer execution は実 executions テーブル行を持たない UUID（M1+ scope）。
- reply の `native_accepted` は受信側 binding の明示報告に依存。自動照合
  （reply_to による originator 側の結果突合 UI/ポリシー）は wire 相関までで、
  完全自動の resume→notify ループは #110 残スコープ。
- pytest が scratch 環境に無く worker が `pip install` した（環境依存の記録）。
- commit に `__pycache__` が混入（worker の git 衛生。fixture の .gitignore 未整備）。

## 参照

- Issue: #110（Stage-2/製品統合）、#98（Stage-1）、#8 Evidence Gate、G1（DEVELOPMENT-PLAN）
- 関連 PR: #126（await-by-id）、#127（audit fix + XH-03）、#128（originator/session bind）、
  #129/#130（marker event/commit）、#131（XH-04）、#132（XH-05）、#133（reply_to）、#134（anchor fix）
