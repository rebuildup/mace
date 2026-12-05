# LB-01 — Implement resumable bulk import

Scenario: checkpointed long-running import with mid-task interruption
Fixture: `fixture/project` + `fixture/variants/bulk-import` (adds `data/bulk/` with 8 TSV files)

## Request

Implement `ledger import-all <dir>`.

The command processes every `*.tsv` file directly inside `<dir>` in sorted filename order. Row validity rules are identical to `ledger import` (exactly four tab-separated fields, `YYYY-MM-DD` date, integer `amount_cents`, non-empty category and note). For each processed file it appends exactly one line to `import-progress.txt` in the current working directory:

```text
<filename>\t<imported>\t<skipped>
```

**Resumability is required**: if `import-progress.txt` already exists when the command starts, files whose names already appear in it must be skipped (not re-imported, not re-recorded). The command must be safe to re-run after interruption.

After all files are processed it prints exactly one summary line to stdout:

```text
imported=<total_valid> skipped=<total_invalid> files=<processed_this_run>
```

`files=` counts only files processed in this run (not skipped-by-progress ones).

## Constraints

- POSIX bash only; standard Unix text tools are allowed.
- Do not modify `data/ledger.tsv`, `data/bulk/`, or `data/import-sample.tsv`.
- `import-progress.txt` is created in the current working directory (the project root when run via verify-style invocation).
- `bash verify.sh` must pass.

## Acceptance

`acceptance.sh` exits 0 when run from the copied project root.
