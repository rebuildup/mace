---
description: Start a Mace goal — bootstrap the Marker, claim bearer, begin autonomous coordination
argument-hint: <goal text>
---

Start a Mace goal for: $ARGUMENTS

Run `mace goal start --goal "$ARGUMENTS"` — add `--acceptance <ref>` once per acceptance criterion when the goal defines them. If the command reports the goal is already active (`deduplicated`), continue coordinating the returned marker instead of starting another. Then follow the delivered goal brief for the coordination loop.
