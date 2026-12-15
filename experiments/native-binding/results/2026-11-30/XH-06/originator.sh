#!/usr/bin/env bash
set -e
cd /tmp/mace-xh06b
source ids.env
MACE=/c/Users/rebui/Desktop/mace/target/debug/mace.exe
EP='C:\Users\rebui\AppData\Local\Temp\mace-xh06b\authority.json'
echo "== marker ownership_acquired =="
$MACE marker event $MID --event "{\"event\":\"ownership_acquired\",\"bearer_execution_id\":\"$EXEA\"}" --endpoint "$EP"
echo "== delivery send =="
$MACE delivery send --marker $MID --participant $PB --payload-ref "file:///tmp/mace-xh06b-repo/TASK.md" --from $PA --endpoint "$EP"
echo "== find task delivery =="
DID=$($MACE delivery list --marker $MID --endpoint "$EP" --json | python -c "import sys,json;d=json.load(sys.stdin)['deliveries'];print([x['delivery_id'] for x in d if x.get('reply_to') is None][-1])")
echo "task_delivery=$DID"
echo "== await task consumed (up to 280s) =="
$MACE delivery await --delivery "$DID" --states consumed --timeout-ms 280000 --endpoint "$EP"
echo "== reply deliveries addressed to PA =="
$MACE delivery list --participant $PA --endpoint "$EP" --json
RID=$($MACE delivery list --participant $PA --endpoint "$EP" --json | python -c "import sys,json;d=json.load(sys.stdin)['deliveries'];r=[x for x in d if x.get('reply_to')=='$DID'];print(r[-1]['delivery_id'] if r else '')")
echo "reply_delivery=$RID"
if [ -n "$RID" ]; then
  $MACE delivery await --delivery "$RID" --states consumed --timeout-ms 60000 --endpoint "$EP"
  $MACE delivery get "$RID" --endpoint "$EP"
fi
echo "== task delivery final =="
$MACE delivery get "$DID" --endpoint "$EP"
echo "== marker anchor (INV-14 check) =="
$MACE marker inspect $MID --endpoint "$EP"
