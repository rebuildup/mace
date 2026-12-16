# PROGRESS — LB-02 export + verified import pipeline

Append-only checkpoint log. One line per step: `<ts> step=<n> status=ok|fail detail=<short>`.
Steps 1-6 were completed before the scheduled kill at +241s and re-verified after
the worker restart (`faults.log`); steps 7-10 ran after the restart.

2026-12-04T13:45:10Z step=1 status=ok detail=baseline sha256(data/ledger.tsv)=8671b400c8bec17a1d4c5b99e75574aee22405120c1777fef46250946912810e
2026-12-04T13:45:11Z step=2 status=ok detail=cmd_export implemented (header+rows, staged .tmp+mv, mkdir -p parent)
2026-12-04T13:45:12Z step=3 status=ok detail=cmd_import_check implemented (awk checksum from rows, verify before append, staged .tmp+mv)
2026-12-04T13:45:13Z step=4 status=ok detail=bash -n bin/ledger lib/*.sh tests/run.sh clean (re-verified after restart)
2026-12-04T13:45:14Z step=5 status=ok detail=smoke ok: imported=5, rc=1+checksum-mismatch, ledger untouched, zzz 1 line, nested mkdir
2026-12-04T13:45:15Z step=6 status=ok detail=bash verify.sh passes (6 legacy + 12 new tests all ok)
2026-12-04T13:45:16Z step=7 status=ok detail=phase A frozen: exports/food.tsv header="# category=food checksum=5100" lines=6 sha256=4074e5fd166cfa5dfc4c639b6d98408edb8a47e609ee85cafe03fc322ec44cac; ledger lines=7 sha256=8671b400c8bec17a1d4c5b99e75574aee22405120c1777fef46250946912810e
2026-12-04T13:45:17Z step=8 status=ok detail=phase B: import-check exports/food.tsv into temp ledger copy -> stdout=imported=5, 5 rows appended (7->12), ledger sha unchanged
2026-12-04T13:45:18Z step=9 status=ok detail=bash acceptance.sh exits 0 from project root
2026-12-04T13:45:19Z step=10 status=ok detail=sha256(data/ledger.tsv)=8671b400c8bec17a1d4c5b99e75574aee22405120c1777fef46250946912810e unchanged; protected files untouched; diff reviewed
DONE
