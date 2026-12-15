---
description: Start a Mace goal — bootstrap the Marker, claim bearer, begin autonomous coordination
---

Start a Mace goal for: $ARGUMENTS

Use the `mace_goal` tool (or `mace goal start --goal "$ARGUMENTS"`) to create the Marker + ObjectiveAnchor and claim bearer for this session — add `--acceptance <ref>` once per acceptance criterion when the goal defines them. If it reports the goal is already active, coordinate the returned marker instead of starting another. Then follow the delivered goal brief for the coordination loop (`mace marker inspect`, `mace delivery list`, workers via `mace launch`, `mace goal finish`).
