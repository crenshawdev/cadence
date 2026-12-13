# cad-plan --gaps (cold branch)

Plan closure tasks for unresolved UAT items instead of planning the phase
from scratch. Loaded from plan.md when `--gaps` was passed; rejoin plan.md
at `prep` with Mode: gaps.

1. Read the outstanding items:

   ```
   node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/planning.mjs" uat status --phase <N>
   ```

   `no-uat`, or counts showing nothing failed/pending -> report that and
   stop ("Nothing unresolved in phase <N>'s UAT").

2. Read `.planning/phases/<N>/UAT.md` for the failed/blocked/pending items'
   detail (name, expected, reported evidence, cause where diagnosed).

3. The WRITE TARGET is a new numbered plan and never an overwrite of the plan
   already there: the next free plan number, counting a bare `PLAN.md` as plan
   1 - so a phase holding `PLAN.md` alone gets `PLAN-2.md`, and one holding
   `PLAN-1.md` through `PLAN-3.md` gets `PLAN-4.md`. `plan-prep` resolves it,
   names it in the planner's prompt and answers it as `target`.

4. Make the scratch directory with prep's `mktemp` line alone, write the gap
   items (with their evidence and causes) to `<the scratch directory>/gaps.md`
   with the Write tool, then rejoin plan.md at `prep` with
   `--out-dir <the scratch directory> --gaps-file <the scratch directory>/gaps.md`.
   The planner runs in Mode: gaps; the phase goal stays the ROADMAP goal.
