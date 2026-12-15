# ADR-0009: Native Delivery Loop の契約設計 (#110 / #98 Stage-2)

Status: Proposed  
Date: 2026-11-29  
Related: ADR-0006, ADR-0008, Technical Design v1.0 Final §5/§6/§17, Issue #110, Issue #98, Issue #99。

## 背景

XH-01/XH-02 の実証で、Mace authority の共有状態のみを介した claude-code ↔ opencode の協調完結を確認した。しかし現状の成立経路は以下に依存している。

- 受信側が `mace delivery list` を**自発的に**ポーリングする CLI 操作
- `mace_await` plugin tool は polling ベースで、opencode の ToolResult 契約（`{output: string}` 必須）との不整合により agent が CLI fallback した
- delivery state は Pending のまま遷移せず、host/binding 駆動の状態機械がない
- delivery と marker の帰属・所有権移動が記録されない

製品としては「ネイティブ呼び出しから異種委譲・待機・通知・結果返却・再開までが一貫して成立」する必要がある（#98 Stage-2、#110）。本 ADR はその契約面を固定し、v0.0.x crate 群への実装（#99 還流後）と各ハーネス plugin の対応を規定する。

## 決定

### 1. Wire contract の追加（protocol_version=1 の additive 拡張）

既存 `delivery.submit` / `delivery.inspect` / `delivery.list` に加え、以下を追加する。いずれも additive であり、既存クライアントの互換性を壊さない。

| Method | 方向 | 概要 |
| --- | --- | --- |
| `delivery.await` | client → authority | participant 宛の新規 delivery を long-poll で待機。cursor（最終確認 delivery id）と timeout を取り、到着または timeout で返る |
| `delivery.transition` | host/binding → authority | delivery の状態遷移を報告。`{delivery_id, from, to, evidence?}`。許可遷移は state machine で強制 |
| `delivery.complete` | responder → authority | 結果 payload（CAS 参照 or inline）付きで delivery を完了させる。originator の `delivery.await`/`delivery.get` が結果を取得できる |
| `delivery.get` | client → authority | delivery 詳細 + 結果 payload を取得 |

### 2. Delivery state machine

```
pending → delivered → acknowledged → completed
                     ↘ failed / expired
```

- `pending → delivered`: host/binding が受信側 harness への注入成功を報告
- `delivered → acknowledged`: 受信側 agent が delivery を認識（plugin/hook が自動報告。agent の明示操作を必須としない）
- `acknowledged → completed`: `delivery.complete` による結果確定
- `→ failed`: timeout・明示失敗・binding 切断時の回収
- `→ expired`: TTL 超過（marker generation 失効と連動）

遷移は authority が検証し、不正遷移は拒否する。全遷移は evidence/event log に記録する。

### 3. Marker 帰属と所有権移動

- `delivery.submit` は `marker_id` + `generation` を必須とし、delivery record に帰属を保持する
- delivery の完了・失敗は対応 marker の activity/evidence に自動記録される
- marker の所有権移動が伴う委譲では、既存の marker CAS（revision, generation）を通じて delivery と原子的に扱う。delivery 単独で marker を変更しない

### 4. 待機・通知の機構（ハーネス非依存の契約 + ハーネス固有の写像）

- **authority 側**: `delivery.await` は cursor ベースの stateless long-poll。再接続・再開に対して安全（待機状態を authority が保持しない）
- **opencode**: plugin tool `mace_await` を修正し、ToolResult を `{output: string}` 契約に適合させる。plugin が tool 実行内で await を駆動するため、agent が CLI を選ぶ必要がない
- **claude-code**: `SessionStart`/`UserPromptSubmit`/`Stop` hook の `additionalContext` に pending delivery サマリを注入する（現行 hook は marker 集計のみ → delivery サマリを追加）。agent は hook 注入により受信を認識し、`delivery.ack` を plugin/CLI 経由で返す
- **codex**: plugin hook の同等面（SessionStart 系）に同じサマリ注入を写像する。codex 固有の native wait が確認できない場合は `delivery.await` を plugin 側で駆動する
- いずれの経路でも、**待機の駆動主体は plugin/hook であり、agent の自発的ポーリング選択に依存しない**

### 5. 結果返却と再開

- `delivery.complete` は結果を CAS 格納し delivery に参照を記録。originator は `delivery.get` または `delivery.await` の wake で結果を取得する
- 全状態は SQLite（authority）に永続化されるため、authority/クライアント双方の再起動後も cursor から再開できる
- 委譲先が失敗・切断した場合、`failed` 遷移と marker への帰属記録により、originator が再委譲または回収を判断できる

### 6. 認証・接続の前提

- 各ハーネスの実行環境が持つ既存認証機構を利用する。`auth.json` の複製や特定認証管理製品を必須としない
- A-02 で実証した SSH-over-ACP・opencode serve 等の外部実行経路は本契約の前提ではなく、接続方式の選択肢として扱う

## 帰結

- #110 の実装は本契約に従い、v0.0.x crate 群（mace-protocol/mace-runtime/mace-cli）への additive 変更として #99 還流後に行う。release-0-1-0 上では本 ADR と契約テスト設計のみ先行する
- `mace_await` の ToolResult 契約修正は opencode plugin 側の独立修正として先行可能（#98 の実験系）
- 本 ADR は #8 の判定基準を変更しない。Stage-2 の成立性は引き続き実機実証を要する
