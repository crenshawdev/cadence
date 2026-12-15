# The plan-checker BLOCKER revision

Read at `<step name="plan-check">` in `cadence-core/workflows/build-plan.md`, on the
one arm that reaches it: the checker returned `## ISSUES FOUND` with at least
one BLOCKER. The plan-wave workflow runs steps 1 and 2 (`sprint plan-step --step revise`, which keeps the plan as it stood before in the scratch directory, then `--step recheck`), and hands a BLOCKER still standing back as `blocker-standing` for step 3's ask.

1. Dispatch a fresh revision-mode cad-planner
   with the issues (a new spawn per seam-spawn-agent.md) on an `--attempt 2` resolve, which climbs one rung only
   with `model.escalate_on_failure` on and holds it otherwise; dispatch the
   file the resolve returns.
2. Re-dispatch the checker once, NARROWED, on its own resolve.
   Its artifact is the plan file as it stood before the revision and as it
   stands now, plus the earlier report holding the blocker list it is
   confirming, not a fresh look at the whole plan. Ask one question: is each blocker actually closed, and
   did the fix introduce anything new? The `plan-review` step, which fires
   after this on the revised plan, is the full-artifact second opinion.
   Pass `--attempt 2` (step 1's rung rule) and dispatch the file it returns.
   Name its rung in the prompt - `Rung: {the effort THIS resolve returned}`.
3. No BLOCKER left -> continue. Still a BLOCKER -> present the remaining
   blockers and ask (ask-user seam): proceed to the build anyway, or stop
   and revise by hand. Never loop again.
