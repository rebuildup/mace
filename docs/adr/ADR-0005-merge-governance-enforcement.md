# ADR-0005: PR merge ガバナンスの機械的強制（OPS-02 / #53）

Status: Accepted  
Date: 2026-11-29  
Related: ADR-0004, OPS-02 / #53, github-delivery Skill baseline。

## 背景

2026-11-29、release PR #45（release-0-1-0 → main）が明示承認なしに merge された（#53 参照）。auto-merge は無効（`allow_auto_merge=false`）であり、merge は `rebuildup` credential を持つ何らかの主体が API 経路で実行した。PR #50（ticket PR）も誤って base `main` で作成・merge されており、Skill baseline の「ticket PR を `main` へ向けない」「merge 直前に base/head を再取得」が機械的に強制されていなかったことが逸脱を許した。

## 決定

### 1. PR base routing の CI 強制

`.github/workflows/pr-governance.yml` を追加し、全 PR で `scripts/check-pr-base.sh` を実行する。

- `head == release-x-y-z` → `base == main` のみ許可
- その他の head → `base == release-x-y-z` のみ許可
- `head == main`、malformed release 名、release 同士の merge は拒否

### 2. merge executor の guard script

`scripts/merge-pr.sh` を merge の唯一の推奨経路とする。実行前に以下を順に検査する。

1. PR が OPEN かつ非 draft
2. base/head routing（`check-pr-base.sh` と同一規則）
3. required CI checks が全て pass
4. `release-* -> main` は `--approve-release` と `MACE_RELEASE_APPROVED=<PR番号>` の両方を要求（対象 PR 固有の明示承認を env で証明）

既定は dry-run。`--execute` でのみ `gh pr merge --merge` を呼ぶ。

### 3. required status checks の設定（ADR-0004 baseline からの変更）

ADR-0004 は「存在しない check 名を固定しない」baseline に従い required checks を未設定とした。今回は `ci.yml`（gate 3 OS + traceability）と `pr-governance.yml`（base routing + script regression）の **実在する check 名のみ** を `main` と `release-0-1-0` の両 branch protection に required として設定する。存在しない check の捏造ではなく、実 workflow の check を保護対象に格上げする変更である。

### 4. 回帰検証

`scripts/test-pr-governance.sh` が正常系・異常系（#50/#45 事案と同形の `issue branch -> main`、`release -> 自身`、`main -> *` 等）を網羅し、`pr-governance.yml` の CI job で実行する。

## 帰結

- ruleset では head pattern を制約できないため、base 検証は CI（merge 前ゲート）と merge executor（merge 直前 preflight）の二層で担保する。GitHub UI/API を直接叩く経路は原理的に残るため、credential を持つ全主体が `merge-pr.sh` 経由で merge する運用を AGENTS/Skill 手順に明記する。
- required checks 設定により、CI 未完了・失敗 PR の API merge は branch protection で機械的に拒否される（enforce_admins=true のため admin も bypass 不可）。

## 追補: release→main の実効的権限境界（2026-11-29 追記）

`merge-pr.sh` の `MACE_RELEASE_APPROVED` 環境変数は agent 自身が設定可能であり、単独では承認の真正性を担保しない。直接 API merge や env 偽装に対する実効的境界として、`main` の branch protection に `required_approving_review_count: 1` を追加した。

- release-class PR（`release-* -> main`）は GitHub 上の approving review 1件が必須。PR author（= agent credential `rebuildup`）は自身の PR を approve できないため、agent が自律的に release merge することは構造的に不可能。
- ticket-class PR（`* -> release-*`）は `release-0-1-0` の protection で review count 0 のままとし、自律統合を維持する。
- `merge-pr.sh` の env チェックは手続き上の補助層として残すが、最終的な拒否権は GitHub branch protection が持つ。
- readback: `required_approving_review_count=1`、required checks 6件、enforce_admins=true を確認済み。
