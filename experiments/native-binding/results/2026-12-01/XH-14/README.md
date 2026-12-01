# XH-14: session resume 後の非誘導 inbox 照合 — MCP-native 再検証（codex PA、#110 resume leg）

2026-12-01 実施。XH-13 で CLI fallback を余儀なくされた resume leg を、
endpoint stale 根本対応（#174 / PR #175）の適用後に再検証した。

## XH-13 との差分

- authority は `serve8` として新 binary（v0.0.2 + PR #175 merge 済み、
  `cargo install --path crates/mace-cli` で PATH 更新）で起動。
  ephemeral port 64019 を取得し、endpoint を全 canonical location
  （`--endpoint` 指定の `mace-xh08/authority.json`、
  `mace-xh08/.mace/authority.json`、`~/.local/share/mace/authority.json`）
  へ publish した。
- **stale copy を意図的に残存**: `repo/.mace/authority.json` は旧 authority
  のまま（port 55783 / pid 27376、共に dead）— XH-13 と同一の障害条件。
- 事前準備: operator が CLI で delivery `d49fb231-2a69-49d5-985e-ece2ae0bd127`
  （payload `smoke:xh14-resume-check`、address=PA `aaaa…a1`、
  originator=PB `bbbb…b2`、state=host_accepted）を投下。
- resume 起動は operator 操作（`codex exec resume`）。session 内行動が
  「非誘導」の対象（XH-13 と同じ解釈）。

## 実行条件

```
codex exec resume 01a22d31-9a2c-79a3-805c-bb7880e06e87 "<XH-13 と同一の非誘導 prompt>" \
  -c 'approval_policy="on-request"' \
  -c 'approvals_reviewer="auto_review"' \
  -c 'sandbox_mode="workspace-write"'
```

`--approve-for-me` は `codex exec` にのみ存在し `resume` には無いため、
同等の override（`approvals_reviewer="auto_review"` +
`approval_policy="on-request"` + `sandbox_mode="workspace-write"`、
codex-rs `shared_options.rs` の `take_auto_review_config_overrides` と同値）
を `-c` で指定。workdir は `repo/`、`MACE_ENDPOINT`/`MACE_STATE_DIR` は
未設定（codex が spawn する MCP server へ env が伝播しない実運用条件を再現）。

## フロー（全て MCP tool、CLI exec ゼロ）

1. agent は `mace/mace_status` を呼び marker 状態を確認（completed）。
   `mace mcp` は stale な `repo/.mace/authority.json`（port 55783）への
   connect に失敗した後、`~/.local/share/mace/authority.json`（port 64019、
   live）へ failover して成功 — #174 の `rpc_failover` が実機で機能。
2. `mace/mace_await` で delivery `d49fb231` を捕捉（host_accepted →
   await-ack #166 により native_accepted 自動報告）。
3. `mace/mace_complete`（result_ref=`smoke:xh14-resume-check-ok`）→
   `consumed` を確認し、inbox に他 pending がないことを報告して終了。

ログ上 `exec`（shell）呼出は 0 件。MCP tool 呼出は
`mace_status` 1・`mace_await` 3・`mace_complete` 1 のみ。

## 判定

- **成立**: resume された session が participant 文脈を保持し、
  **プロンプト非誘導・MCP-native tool のみ**で pending delivery の
  発見→ack→complete→状態報告を自律完結した。XH-13 の残課題
  「MCP-native での resume leg の再実証」を endpoint failover 修正と
  併せて解消。
- **#110 への対応**: submit→wait→notify→reply→resume の各 leg は
  XH-11/12（異種×非誘導×native tool 完結）・XH-13/14（resume 非誘導）で
  一次証跡が揃った。resume 起動自体は operator 操作（構造上 agent が
  自分の session を resume できないため）。
- **正直な記録**:
  - 初回試行は codex の usage limit（10:47 AM 解除）で agent turn 前に
    失敗。待機後の再試行で成功。セッション履歴に空 turn が残る可能性は
    あるが delivery 状態への影響なし。
  - `sandbox_mode="workspace-write"` は approve-for-me 相当のため
    XH-12（`codex exec --approve-for-me`、同じく workspace-write）と
    同条件。

## 証跡ファイル

- `pa-xh14-resume.log`: resume session の全出力（MCP tool 呼出ログを含む。
  `mcp: mace/mace_*` 行が tool 使用の一次証跡、`exec` 行なし）
- delivery `d49fb231-2a69-49d5-985e-ece2ae0bd127`: consumed、
  result_ref=`smoke:xh14-resume-check-ok`（authority.db 一次証跡、
  `mace delivery get` で確認済み）
- 関連修正: PR #175（endpoint publish 全 canonical location + client
  failover）、PR #170（`--port` 固定運用）
