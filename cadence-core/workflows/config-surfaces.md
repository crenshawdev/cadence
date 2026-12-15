# /cad-config: risk surfaces

Part of `config.md`. Changes which kinds of change get a review before they count as
done. The answer in force is never lost by looking.

1. Read it. Null means nobody has answered, and all eight count:

   ```
   node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/config.mjs" get review.triggers.risk_surface.surfaces
   ```

2. Look at the project, passing what is answered, and leaving `--answered` out when that is
   null or empty:

   ```
   node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/planning.mjs" detect-surfaces --root . --answered <a,b,c>
   ```

3. Show both. Call out every evidenced category the answered set does not contain, with the
   `signal` that shows it. `inconclusive: true` means the project's layout says nothing
   either way, which is not the same as no risk.

4. Ask, with the eight meanings from
   `${CLAUDE_PLUGIN_ROOT}/cadence-core/references/risk-surface.md` beside the question
   (`${CLAUDE_PLUGIN_ROOT}/cadence-core/references/seam-ask-user.md`). The call's `options`
   are the choices, at most four options per question, in the order they come, each with
   its `reason`. The first is labelled `(recommended)`. The label is never a pre-selection,
   and the seam still blocks.

   - header: "Risky areas"
   - question: "Which kinds of change should get an extra review?"

5. When the pick is the answer already in force, or the user declines, write nothing and say
   that it stays. Otherwise save the picked option's `surfaces` as **Saving** in `config.md`
   says, under `review.triggers.risk_surface.surfaces`.
