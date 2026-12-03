#!/usr/bin/env bash
# summarize-trials.sh [results-root] — aggregate B0-B3 trial.json files into
# per-scenario/condition counts and pooled completion rates for the
# evaluation-plan §6 threshold judgment.
#
# Usage:
#   summarize-trials.sh [experiments/local-autonomy/results]
#
# Prints a table of scenario x condition run counts by result
# (pass/fail/blocked/not_run), then pooled pass rates per condition.
# Interventions and inference fields are counted but left as raw values;
# the operator still reviews logs for unproductive-repetition and
# governance-overhead classification.
set -euo pipefail

results_root="${1:-$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)/results}"

trial_files=()
while IFS= read -r f; do trial_files+=("$f"); done \
  < <(find "$results_root" -name trial.json -type f | sort)

if [ "${#trial_files[@]}" -eq 0 ]; then
  echo "no trial.json files under $results_root" >&2
  exit 1
fi

echo "scenario condition run result wall_time_s interventions"
for f in "${trial_files[@]}"; do
  jq -r '[.scenario_id, .condition, (.run|tostring), .completion.result,
          (.completion.wall_time_s|tostring),
          ((.interventions // []) | length | tostring)] | @tsv' "$f" \
    | sed "s|^|$(basename "$(dirname "$(dirname "$(dirname "$f")")")") |"
done

echo
echo "== pooled per condition =="
for cond in B0 B1 B2 B3; do
  total=0; pass=0; fail=0; blocked=0; not_run=0
  for f in "${trial_files[@]}"; do
    c=$(jq -r .condition "$f")
    [ "$c" = "$cond" ] || continue
    r=$(jq -r .completion.result "$f")
    total=$((total+1))
    case "$r" in
      pass) pass=$((pass+1));;
      fail) fail=$((fail+1));;
      blocked) blocked=$((blocked+1));;
      *) not_run=$((not_run+1));;
    esac
  done
  [ "$total" -eq 0 ] && { echo "$cond: no trials"; continue; }
  rate=$(awk -v p="$pass" -v t="$total" 'BEGIN{printf "%.1f", 100*p/t}')
  echo "$cond: total=$total pass=$pass fail=$fail blocked=$blocked not_run=$not_run pass_rate=${rate}%"
done

echo
echo "== pooled per scenario x condition (pass/total) =="
jq -s -r '
  group_by(.scenario_id)[] |
  . as $trials |
  ($trials[0].scenario_id + ": " +
    (["B0","B1","B2","B3"] | map(
      . as $c |
      ([$trials[] | select(.condition == $c and .completion.result == "pass")] | length) as $p |
      ([$trials[] | select(.condition == $c)] | length) as $t |
      select($t > 0) | "\($c)=\($p)/\($t)"
    ) | join(" ")))
' < <(for f in "${trial_files[@]}"; do jq -c '{scenario_id, condition, completion:{result:.completion.result}}' "$f"; done)
