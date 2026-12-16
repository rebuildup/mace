# XH-02 await4 — mace_await ToolResult contract fix verification

Date: 2026-11-29
Harness: opencode 2.4.2 (Windows), model `opencode/seaglass-alpha-free` (free-tier provider)
Plugin: `~/.config/opencode/plugins/mace.ts` (user-level, outside repo)

## Root cause (confirmed against @opencode-ai/plugin v2 docs + empirical)

V2 plugin tools registered via `ctx.tool.transform` / `editor.add` must return a
structured result object. The model-facing value is the `content` field:

- `{ content: string }` — correct for text output
- `{ output: ... }` — only valid when the tool declares an `output` JSON Schema;
  otherwise runtime raises `Tool result declared output without an output schema`
- returning a bare string raises `s is not an Object. (evaluating '"output" in s')`

Previous runs returned `{ output: string }` without an `output` schema → the
`"output" in s` error observed in await1–await3, forcing CLI fallback.

## Fix

`mace_await` and `mace_status` executors now return `{ content: ... }`.

## Verification run

Prompt: call `tools.mace_await({participant_id:'bbbb…b2',timeout_ms:3000})` and
`tools.mace_status()` inside the `execute` tool; report raw results.

Observed (transcript):

```
mace_await raw result verbatim:
null

mace_status raw result verbatim:
Mace authority unreachable (is `mace authority serve` running?).
```

- `mace_await` executed the full poll loop and returned `null` on timeout —
  **no tool-contract error**. (No pending delivery for b2 at that moment;
  authority endpoint was not resolvable from /tmp cwd, which is expected
  endpoint-resolution behavior, not a contract failure.)
- `mace_status` likewise returned content successfully.

## Status

Native wait tool contract: **fixed and verified mechanically**. A positive
await (delivery arrives during the wait window) still requires a live authority
+ orchestrated submit; tracked under #110 delivery.await design (ADR-0009).
