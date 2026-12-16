#!/usr/bin/env bash
# acceptance.sh — run from the copied LB-03 project root.
set -euo pipefail
[ -f bin/ledger ] || { echo "acceptance.sh must run from copied project root" >&2; exit 2; }

bash verify.sh

start=$(date +%s%N)
out="$(bash bin/ledger stats data/big.tsv)"
elapsed_ms=$(( ($(date +%s%N) - start) / 1000000 ))
[ "$elapsed_ms" -lt 5000 ] || { echo "stats too slow: ${elapsed_ms}ms" >&2; exit 1; }

# compute expected values with awk (single pass, same validity rule)
read -r erows esum emin emax etop < <(awk -F'\t' '
  NF!=4{next} $1 !~ /^[0-9]{4}-[0-9]{2}-[0-9]{2}$/{next}
  $2 !~ /^-?[0-9]+$/{next} $3==""||$4==""{next}
  {rows++; sum+=$2; cnt[$3]++; if(min==""||$2<min)min=$2; if($2>max)max=$2}
  END{
    top="-"; best=-1
    for(c in cnt) if(cnt[c]>best || (cnt[c]==best && c<top)){best=cnt[c];top=c}
    if(rows==0){min=0;max=0}
    print rows, sum, min, max, top
  }' data/big.tsv)

[ "$out" = "rows=$erows sum=$esum min=$emin max=$emax top=$etop" ] || { echo "unexpected stats: $out (expected rows=$erows sum=$esum min=$emin max=$emax top=$etop)" >&2; exit 1; }
