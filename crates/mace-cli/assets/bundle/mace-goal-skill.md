---
name: mace-goal
description: Start a Mace goal from a normal development session — bootstrap the Marker/ObjectiveAnchor, claim bearer for the bound session, and begin autonomous multi-agent coordination. Use when the user asks to set a goal, coordinate agents on an objective, or run a Mace goal.
---

# Mace goal entry

When the user gives a goal that should be coordinated by Mace:

1. Run `mace goal start --goal "<goal text>"` directly — add `--acceptance <ref>` for each acceptance criterion. Inside a hooked harness session the command proves your identity from the hook-written session pointer via process ancestry: it resolves only when exactly one recorded session shares your harness process, and refuses safely when it cannot prove which session you are. Only if pointer resolution fails (no hooked session, or genuinely ambiguous concurrent sessions), fall back to `mace participant current` / `mace participant current --participant <uuid>` and pass `--participant <uuid>` explicitly. If `mace` is not on PATH, try `~/.local/bin/mace`.
2. Follow the delivered goal brief (`mace marker inspect <marker_id>`, `mace delivery list`) for the coordination loop: decompose work, launch workers, collect results, record evidence, and finish with `mace goal finish`. For evidence, `mace evidence record --example` prints the required WireVerificationResult JSON shape — fill it in and pass it via `--file`.
3. Liveness: coordination RPCs double as heartbeats, but long generation/build bursts issue none. Run `mace session touch` between long steps so governance does not mark your term stale and force an unnecessary bearer handover. It resolves your participant from the session pointer even when `MACE_PARTICIPANT_ID` is sanitized out of the shell.
