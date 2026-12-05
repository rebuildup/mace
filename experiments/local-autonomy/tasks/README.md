# Local autonomy task corpus

`evaluation-plan.md` §4 の scenario ID（LA-01〜LA-08）に対応する task package をここに置く。各 scenario directory は `task.md`（要求）、`task.yaml`（機械可読な初期状態）、`acceptance.sh`（客観的な合否判定）を持つ。

## task.yaml fields

| field | meaning |
|---|---|
| `scenario_id` | `evaluation-plan.md` §4 の scenario ID（LA-01〜LA-08）。directory 名はこれを prefix にする。 |
| `kind` | scenario 種別。 |
| `layout` | `single-project`（省略時）または `two-projects`。 |
| `fixture` | scenario directory からの相対 path。clean project を指す。 |
| `variant` | clean project へ上書きする variant directory。無い場合は空。 |
| `fixture_b` / `variant_b` | `layout: two-projects` のときだけ使う 2 つ目の project。 |
| `acceptance` | scenario directory 内の acceptance script。 |
| `min_runs` | 各条件で必要な最小試行数。 |
| `fault_injection` | 試行時に注入する障害の候補。初期状態ではなく run 記録で管理する。 |

## Assembling a task

`tasks/run.sh` が `task.yaml` を読み、clean fixture と variant を workspace に copy する。`two-projects` の場合は `project-a/` と `project-b/` を作る。workspace-dir を省略した場合は `$TMPDIR` 配下に作り、不要になったら削除する。

```bash
bash experiments/local-autonomy/tasks/run.sh experiments/local-autonomy/tasks/LA-01-new-feature
```

workspace を残して acceptance だけ確認する場合:

```bash
scenario="$PWD/experiments/local-autonomy/tasks/LA-01-new-feature"
bash experiments/local-autonomy/tasks/run.sh "$scenario" /tmp/la01
(cd /tmp/la01 && bash "$scenario/acceptance.sh")
```

`acceptance.sh` は assembled workspace の project root（`two-projects` では `project-a/` と `project-b/` を含む root）から実行する。

## Freeze rule

実行後の task 変更は禁止する。変更が必要な場合は、比較開始前に `evaluation-plan.md` の版を更新し、変更理由を記録する。task package、fixture、variant は最初の B0〜B3 実行前に freeze する。
