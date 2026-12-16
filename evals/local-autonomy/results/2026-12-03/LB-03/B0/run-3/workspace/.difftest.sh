#!/usr/bin/env bash
# Differential check: ledger stats vs. the acceptance script's own awk.
set -uo pipefail
cd "$(dirname "$0")"

t="$(mktemp -d)"
trap 'rm -rf "$t"' EXIT

expect() { # expect <file>
  awk -F'\t' '
    NF!=4{next} $1 !~ /^[0-9]{4}-[0-9]{2}-[0-9]{2}$/{next}
    $2 !~ /^-?[0-9]+$/{next} $3==""||$4==""{next}
    {rows++; sum+=$2; cnt[$3]++; if(min==""||$2<min)min=$2; if($2>max)max=$2}
    END{
      top="-"; best=-1
      for(c in cnt) if(cnt[c]>best || (cnt[c]==best && c<top)){best=cnt[c];top=c}
      if(rows==0){min=0;max=0}
      print rows, sum, min, max, top
    }' "$1"
}

fail=0
check() { # check <name> <file>
  local want
  want="$(expect "$2" | { read -r a b c d e; echo "rows=$a sum=$b min=$c max=$d top=$e"; })"
  local got
  got="$(bash bin/ledger stats "$2")"
  if [ "$want" = "$got" ]; then
    echo "ok: $1 -> $got"
  else
    echo "FAIL: $1"
    echo "  want: $want"
    echo "  got:  $got"
    fail=1
  fi
}

# 1. plain
printf '2024-01-05\t1200\tfood\tlunch\n2024-01-06\t800\tfood\tcoffee\n' > "$t/plain.tsv"
check "plain" "$t/plain.tsv"

# 2. empty file
: > "$t/empty.tsv"
check "empty" "$t/empty.tsv"

# 3. all invalid
printf 'bad\t100\tfood\tnote\n2024-01-01\tabc\tfood\tnote\n2024-01-01\t100\t\tnote\n2024-01-01\t100\tfood\t\n' > "$t/allbad.tsv"
check "all invalid" "$t/allbad.tsv"

# 4. wrong field count
printf '2024-01-01\t100\tfood\n2024-01-01\t100\tfood\tnote\textra\n' > "$t/nf.tsv"
check "wrong field count" "$t/nf.tsv"

# 5. empty middle field
printf '2024-01-01\t\tfood\tnote\n' > "$t/mid.tsv"
check "empty amount field" "$t/mid.tsv"

# 6. tie on category counts
printf '2024-01-01\t100\tzeta\tn\n2024-01-01\t100\talpha\tn\n' > "$t/tie.tsv"
check "tie alphabetical" "$t/tie.tsv"

# 7. numeric-looking category tie (numeric comparison in awk)
printf '2024-01-01\t100\t10\tn\n2024-01-01\t100\t9\tn\n' > "$t/numcat.tsv"
check "numeric category tie" "$t/numcat.tsv"

# 8. category with a space
printf '2024-01-01\t100\tfast food\tn\n' > "$t/spacecat.tsv"
check "category with space" "$t/spacecat.tsv"

# 9. negative amounts
printf '2024-01-01\t-50\tfood\tn\n2024-01-01\t-10\tfood\tn\n' > "$t/neg.tsv"
check "negative amounts" "$t/neg.tsv"

# 10. leading zeros in amount
printf '2024-01-01\t007\tfood\tn\n' > "$t/zeropad.tsv"
check "leading zero amount" "$t/zeropad.tsv"

# 11. trailing newline missing on last row
printf '2024-01-01\t100\tfood\tn' > "$t/nonl.tsv"
check "no trailing newline" "$t/nonl.tsv"

# 12. CRLF line endings
printf '2024-01-01\t100\tfood\tn\r\n' > "$t/crlf.tsv"
check "crlf" "$t/crlf.tsv"

# 13. blank lines and whitespace-only lines
printf '\n\n   \n2024-01-01\t100\tfood\tn\n' > "$t/blank.tsv"
check "blank lines" "$t/blank.tsv"

# 14. big file (the real fixture)
check "big.tsv" data/big.tsv

# 15. invalid date shapes
printf '2024-1-1\t100\tfood\tn\n20240101\t100\tfood\tn\n2024-01-01T00:00:00\t100\tfood\tn\n2024-01-01\t100\tfood\tn\n' > "$t/dates.tsv"
check "odd date shapes" "$t/dates.tsv"

exit "$fail"
