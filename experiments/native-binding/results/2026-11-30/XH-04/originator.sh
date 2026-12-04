#!/usr/bin/env bash
set -e
cd /tmp/mace-xh04b
MACE=/c/Users/rebui/Desktop/mace/target/debug/mace.exe
MID=a75f5c48-439f-4ee7-b6bd-3b7b7cfe6fa9
PA=aaaaaaaa-0000-4000-8000-0000000000a1
PB=bbbbbbbb-0000-4000-8000-0000000000b2
EXEA=11111111-0000-4000-8000-0000000000e1
echo "== marker ownership_acquired =="
$MACE marker event $MID --event "{\"event\":\"ownership_acquired\",\"bearer_execution_id\":\"$EXEA\"}"
echo "== delivery send =="
$MACE delivery send --marker $MID --participant $PB --payload-ref task:compute-fib10-xh04 --from $PA
echo "== await consumed (up to 280s) =="
DID=$($MACE delivery list --marker $MID --json | python -c "import sys,json;d=json.load(sys.stdin)['deliveries'];print(d[-1]['delivery_id'] if d else '')")
echo "delivery_id=$DID"
$MACE delivery await --delivery "$DID" --states consumed --timeout-ms 280000
echo "== final get =="
$MACE delivery get "$DID"
