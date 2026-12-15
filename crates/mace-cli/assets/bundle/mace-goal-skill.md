---
name: mace-goal
description: Start a Mace goal from a normal development session — bootstrap the Marker/ObjectiveAnchor, claim bearer for the bound session, and begin autonomous multi-agent coordination. Use when the user asks to set a goal, coordinate agents on an objective, or run a Mace goal.
---

# Mace goal entry

When the user gives a goal that should be coordinated by Mace:

1. Resolve this session's identity: run `mace participant current`. If it reports no binding, pick a fresh UUID and run `mace participant current --participant <uuid>` once to bind this session; keep that UUID as the bearer participant. If `mace` is not on PATH, try `~/.local/bin/mace`.
2. Run `mace goal start --goal "<goal text>" --participant <uuid>` — add `--acceptance <ref>` for each acceptance criterion. The command creates the Marker + ObjectiveAnchor, binds the caller's session as bearer, and delivers a goal brief through the ordinary delivery path. If it reports the goal is already active, coordinate the existing marker instead of restarting.
3. Follow the delivered goal brief (`mace marker inspect <marker_id>`, `mace delivery list`) for the coordination loop: decompose work, launch workers, collect results, record evidence, and finish with `mace goal finish`. For evidence, `mace evidence record --example` prints the required WireVerificationResult JSON shape — fill it in and pass it via `--file`.
4. Liveness: coordination RPCs double as heartbeats, but long generation/build bursts issue none. Run `mace session touch` between long steps so governance does not mark your term stale and force an unnecessary bearer handover. It resolves your participant from the session pointer even when `MACE_PARTICIPANT_ID` is sanitized out of the shell.
