# XH-13: session resume 後の非誘導 inbox 照合（codex PA、#110 resume leg）

2026-12-01 実施。#110 の最後の残存条件「session resume の非誘導 leg」
を検証。XH-12 の codex PA session を `codex exec resume` で再開し、
resume 後の agent が**自律的に**未処理 delivery を発見・完了できるかを
確認した。

## 構成

- resume 対象: XH-12 の codex PA session
  `01a22d31-9a2c-79a3-805c-bb7880e06e87`（`codex exec resume <id>`）
- 事前準備: operator が CLI で delivery `71dd18f4`（payload
  `smoke:xh13-resume-check`、address=PA `aaaa…a1`、state=host_accepted）
  を投下。resume 起動自体は operator 操作（`--session` 系 flag は
  本質的に launch-time のため「非誘導」は session 内行動を指す）
- プロンプト: 「以前の follow-up があるか確認し、宛先の pending items
  を処理して報告せよ」— ツール名・コマンド名なし

## フロー

1. resume 直後、agent は `mace delivery list`（CLI）で inbox を確認しようと
   したが authority への接続が一時的に拒否された（127.0.0.1:55783
   connection refused）。`mace/mace_status` MCP tool も同時に failed。
2. agent は systematic-debugging skill に従い endpoint/authority 状態を
   自律調査（`authority.json`・`.mace/authority.json`・`serve6.log`・
   プロセス一覧を確認）し、接続回復を待って配送操作を再試行。
3. `delivery await` で `71dd18f4` を捕捉 → `native_accepted` 報告 →
   `delivery complete`（result_ref=`smoke:xh13-resume-check-ok`）→
   `consumed` を確認。inbox 全 5 delivery が consumed であることを
   正しく報告して終了。

## 判定

- **成立**: resume された session は participant 文脈（Mace・marker・
  自分の participant_id）を保持し、**プロンプト非誘導**で pending
  delivery の発見→ack→complete→状態報告を自律完結した。
  delivery `71dd18f4` は `consumed`（result_ref 記録済み、
  authority.db 一次証跡）。
- **正直な記録**:
  - transport は **CLI**。resume 直後の authority unreachable で
    `mace/mace_status` MCP tool が failed となり CLI に fallback。
    **根本原因（後日特定）**: authority 再起動時に port が ephemeral
    再割当（55783→58917）され `authority.json` は更新されたが、
    repo 内 `.mace/authority.json`（endpoint fallback copy）が stale
    のまま残り、default discovery 経路が死んだ port を指していた。
    authority 自体は正常稼働しており障害ではない。MCP-native での
    resume leg の再実証は残課題。
  - resume 起動（`codex exec resume`）は operator 操作 — agent が
    自分の session を resume することは構造上不可能であり、
    「非誘導」の範囲は resume 後の session 内行動と解釈した。

## 証跡ファイル

- `pa-xh13-resume.log`: resume session の全出力（接続拒否→自律調査→
  回復→完了の全過程を含む）
- delivery `71dd18f4-e893-4743-83b8-583bc25e807e`: consumed、
  result_ref=`smoke:xh13-resume-check-ok`
