# XH-03: 異種ハーネス間ネイティブ協調 Stage-2 実証（#110）

2026-11-30 実施。release-0-0-2 系の delivery loop 実装（#110 slice-1/#123/#125/#126）
に対し、claude-code 系 originator と opencode 系 worker が Mace authority のみを介して
submit → host/binding 駆動の状態遷移 → native wait → 結果返却（consumed）までを
完結した記録。

## 構成

- authority: `mace authority serve`（loopback、`/tmp/mace-xh03/.mace/authority.json`、port 60892）
- marker: `f48923cf-16a3-4005-a4cb-36988580b86b`（generation 0）
- participant A（originator）: `aaaaaaaa-0000-4000-8000-0000000000a1`（claude-code, agent router openrouter-free / nvidia/nemotron-3-ultra-550b-a55b:free）
- participant B（worker）: `bbbbbbbb-0000-4000-8000-0000000000b2`（opencode 2.4.2, 同モデル）

## フローと証跡

1. **submit + host 自動遷移**: claude-code が Bash tool 経由で `mace delivery submit`
   を実行（`claude-originator.log`）。delivery `9c40e1d6-ef77-43f3-9b17-42d9eb798061`、
   `payload_ref=task:compute-fib10-xh03`。authority.submit が pending→dispatching→
   host_accepted を自動記録（`transition-log.json` rows 1-2、actor=`authority.submit`）。
   手動 CLI transition 不要を確認。
2. **native wait + notify**: opencode worker が plugin tool `mace_await`
   （`participant_id=B`）を呼び出し（`opencode-worker.log`）。到着と同時に plugin が
   `native_accepted` を `delivery.transition` で自動報告し HostAccepted→Delivered
   （`transition-log.json` row 3、actor=`opencode-plugin:mace_await`）。
   harness の正式 hook（opencode session hook, #125）による participant-aware 通知経路。
3. **結果返却**: worker が fib(10)=55 を計算し `delivery.complete` で
   `result_ref=reply:task:compute-fib10-xh03=55` を記録。最終状態 `consumed`
   （`delivery-final.json`）。結果は別 delivery ではなく同一 delivery の
   result_ref による返却（ADR-0009 の complete 契約）。

## 判定

- **成立**: submit→wait→notify→complete が harness plugin/CLI のネイティブ呼び出し
  のみで完結し、状態遷移は host/binding 報告で自動化された。XH-01/XH-02 の
  手動・polling 経路を authority 駆動の loop に置き換えたことを確認。
- **判明した課題と対応**: originator（claude）は結果待ちに「別の reply delivery」を
  `delivery await` で待ち 280s timeout した（`claude-originator.log`）。正しい経路は
  同一 delivery の `consumed` 待ちであり、`delivery.await --delivery <id>
  --states consumed`（#126, `a2c0535`）として本 run 後に追加済み。
- **未対応/制約（conditional）**:
  - `transition_log` に Delivered→Consumed の行がない。実行中に disk full
    （ENOSPC、`claude-originator.log` 末尾）を経験しており、`record_transition` の
    失敗が `let _ =` で握り潰された可能性がある。audit log の完全性は要改善。
  - binding session resume 連携・native_reply delivery の自動照合は未検証。
    本 run では結果返却は result_ref 方式で完結しており、resume は次段階。
  - marker 帰属・ownership の wire レベル強制は本 run の範囲外。

## 参照

- Issue: #110（native delivery loop）、#98 Stage-2
- 実装: #118（wire methods + CLI + opencode `mace_await`）、#123（host/binding 自動
  driver + claude/codex hook notify）、#125（opencode session notify）、
  #126（await by delivery id）
- 設計: `docs/adr/ADR-0009-native-delivery-loop.md`
- 前段実証: `../2026-11-29/XH-01/`（CLI 自発的協調）、`../2026-11-29/XH-02/`
  （plugin tool による native wait）
