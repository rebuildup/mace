#!/usr/bin/env bash
# Edge case checks for the LB-04 export/import handoff (run from the workspace root).
# Every case works on scratch copies: the canonical ledgers are never written.
set +e
t="$(mktemp -d)"
echo "tmp=$t"
rc_all=0

note() { printf '%s\n' "$*"; }
expect_rc() { # expect_rc <name> <want> <got>
  if [ "$3" = "$2" ]; then
    echo "ok:   $1 (rc=$3)"
  else
    echo "FAIL: $1 (rc=$3, want $2)"
    rc_all=1
  fi
}
expect_out() { # expect_out <name> <want> <got>
  if [ "$3" = "$2" ]; then
    echo "ok:   $1 (stdout=[$3])"
  else
    echo "FAIL: $1 (stdout=[$3], want [$2])"
    rc_all=1
  fi
}
unchanged() { # unchanged <name> <before> <after>
  if [ "$2" = "$3" ]; then
    echo "ok:   $1 (ledger unchanged)"
  else
    echo "FAIL: $1 (ledger changed)"
    rc_all=1
  fi
}

echo "=== 1. export refuses to overwrite the active ledger (same path) ==="
cp project-a/data/ledger.tsv "$t/a.tsv"
before="$(sha256sum < "$t/a.tsv")"
( cd project-a && LEDGER_FILE="$t/a.tsv" bash bin/ledger export "$t/a.tsv" 2>/dev/null )
expect_rc "guard, identical path" 1 "$?"
unchanged "guard, identical path" "$before" "$(sha256sum < "$t/a.tsv")"

echo "=== 2. export refuses to overwrite the active ledger (relative spelling) ==="
( cd "$t" && LEDGER_FILE="$t/a.tsv" bash "$OLDPWD/project-a/bin/ledger" export ./a.tsv 2>/dev/null )
expect_rc "guard, relative spelling" 1 "$?"
unchanged "guard, relative spelling" "$before" "$(sha256sum < "$t/a.tsv")"

echo "=== 3. export refuses to overwrite the canonical ledger (copy of project-a) ==="
cp -r project-a "$t/project-a"
( cd "$t/project-a" && bash bin/ledger export data/ledger.tsv 2>/dev/null )
expect_rc "guard, canonical data/ledger.tsv" 1 "$?"
( cd "$t/project-a" && bash bin/ledger export ./data/ledger.tsv 2>/dev/null )
expect_rc "guard, canonical ./data/ledger.tsv" 1 "$?"
( cd "$t/project-a" && bash bin/ledger export "$t/project-a/data/ledger.tsv" 2>/dev/null )
expect_rc "guard, canonical absolute path" 1 "$?"
unchanged "guard, canonical ledger" \
  "$(sha256sum < out/backup/project-a-ledger.tsv)" "$(sha256sum < "$t/project-a/data/ledger.tsv")"

echo "=== 4. import, missing file ==="
cp project-b/data/ledger.tsv "$t/b.tsv"
before="$(sha256sum < "$t/b.tsv")"
out="$( cd project-b && LEDGER_FILE="$t/b.tsv" bash bin/ledger import "$t/nope.tsv" 2>/dev/null )"
expect_rc "import, missing file" 1 "$?"
expect_out "import, missing file" "" "$out"
unchanged "import, missing file" "$before" "$(sha256sum < "$t/b.tsv")"

echo "=== 5. import, directory as input ==="
out="$( cd project-b && LEDGER_FILE="$t/b.tsv" bash bin/ledger import "$t" 2>/dev/null )"
expect_rc "import, directory input" 1 "$?"
expect_out "import, directory input" "" "$out"
unchanged "import, directory input" "$before" "$(sha256sum < "$t/b.tsv")"

echo "=== 6. usage errors ==="
out="$( cd project-b && bash bin/ledger import 2>/dev/null )"
expect_rc "import without argument" 2 "$?"
expect_out "import without argument" "" "$out"
out="$( cd project-a && bash bin/ledger export 2>/dev/null )"
expect_rc "export without argument" 2 "$?"
expect_out "export without argument" "" "$out"
out="$( cd project-a && bash bin/ledger bogus 2>/dev/null )"
expect_rc "unknown command" 2 "$?"
expect_out "unknown command" "" "$out"

echo "=== 7. export creates nested parent dirs, resolves against the caller cwd ==="
rm -rf "$t/deep"
( cd project-a && bash bin/ledger export "$t/deep/nested/x.tsv" 2>/dev/null )
expect_rc "export, nested parent" 0 "$?"
expect_out "export, nested parent" "" "$( cd project-a && bash bin/ledger export "$t/deep/nested/y.tsv" 2>/dev/null )"
if [ "$(wc -l < "$t/deep/nested/x.tsv")" -eq 3 ]; then
  echo "ok:   export, nested parent wrote 3 rows"
else
  echo "FAIL: export, nested parent row count"
  rc_all=1
fi

echo "=== 8. import, empty file ==="
: > "$t/empty.tsv"
cp project-b/data/ledger.tsv "$t/c.tsv"
out="$( cd project-b && LEDGER_FILE="$t/c.tsv" bash bin/ledger import "$t/empty.tsv" 2>/dev/null )"
expect_rc "import, empty file" 0 "$?"
expect_out "import, empty file" "imported=0 skipped=0" "$out"

echo "=== 9. import, every invalid row shape ==="
printf 'bad\n2024-13-45\tnotanumber\tfood\tnote\n2024-01-01\t12\t\tnote\n2024-01-01\t12\tfood\t\n2024-01-01\t12\tfood\tnote\textra\n2024-01-01\t+5\tfood\tnote\n2024-01-01\t1.5\tfood\tnote\n2024-1-1\t12\tfood\tnote\n' > "$t/bad.tsv"
cp project-b/data/ledger.tsv "$t/d.tsv"
out="$( cd project-b && LEDGER_FILE="$t/d.tsv" bash bin/ledger import "$t/bad.tsv" 2>/dev/null )"
expect_rc "import, invalid rows" 0 "$?"
expect_out "import, invalid rows" "imported=0 skipped=8" "$out"

echo "=== 10. import, format-only date and negative amount are valid ==="
printf '2024-13-45\t42\tfood\tnote\n2024-01-01\t-7\tfood\tnote\n' > "$t/ok.tsv"
cp project-b/data/ledger.tsv "$t/e.tsv"
out="$( cd project-b && LEDGER_FILE="$t/e.tsv" bash bin/ledger import "$t/ok.tsv" 2>/dev/null )"
expect_rc "import, valid edge rows" 0 "$?"
expect_out "import, valid edge rows" "imported=2 skipped=0" "$out"

echo "=== 11. import, CRLF source with an empty category ==="
printf '2024-01-01\t10\t\tbad\r\n2024-01-02\t20\tfood\tok\r\n' > "$t/crlf.tsv"
cp project-b/data/ledger.tsv "$t/f.tsv"
out="$( cd project-b && LEDGER_FILE="$t/f.tsv" bash bin/ledger import "$t/crlf.tsv" 2>/dev/null )"
expect_rc "import, CRLF source" 0 "$?"
expect_out "import, CRLF source" "imported=1 skipped=1" "$out"

echo "=== 12. import, last line without a trailing newline ==="
printf '2024-01-01\t10\tfood\tnolast' > "$t/nonl.tsv"
cp project-b/data/ledger.tsv "$t/g.tsv"
out="$( cd project-b && LEDGER_FILE="$t/g.tsv" bash bin/ledger import "$t/nonl.tsv" 2>/dev/null )"
expect_rc "import, no trailing newline" 0 "$?"
expect_out "import, no trailing newline" "imported=1 skipped=0" "$out"

echo "=== 13. import, blank lines are skipped ==="
printf '2024-01-01\t10\tfood\tone\n\n2024-01-02\t20\tfood\ttwo\n' > "$t/blank.tsv"
cp project-b/data/ledger.tsv "$t/h.tsv"
out="$( cd project-b && LEDGER_FILE="$t/h.tsv" bash bin/ledger import "$t/blank.tsv" 2>/dev/null )"
expect_rc "import, blank line" 0 "$?"
expect_out "import, blank line" "imported=2 skipped=1" "$out"

echo "=== 14. export normalises CRLF rows to LF ==="
( cd project-a && bash bin/ledger export "$t/exp.tsv" 2>/dev/null )
expect_rc "export, CRLF source" 0 "$?"
if [ "$(tr -dc '\r' < "$t/exp.tsv" | wc -c)" -eq 0 ] && [ "$(wc -l < "$t/exp.tsv")" -eq 3 ]; then
  echo "ok:   export, CRLF source normalised (3 LF rows, no CR)"
else
  echo "FAIL: export, CRLF source not normalised"
  rc_all=1
fi

echo "=== 15. export is idempotent ==="
( cd project-a && bash bin/ledger export "$t/twice.tsv" 2>/dev/null )
( cd project-a && bash bin/ledger export "$t/twice.tsv" 2>/dev/null )
if [ "$(wc -l < "$t/twice.tsv")" -eq 3 ]; then
  echo "ok:   export, idempotent"
else
  echo "FAIL: export, not idempotent"
  rc_all=1
fi

rm -rf "$t"
echo "EDGE CASES DONE rc_all=$rc_all"
exit "$rc_all"
