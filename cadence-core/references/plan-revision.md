# The plan-checker BLOCKER revision

Read at `<step name="check_gate">` in `cadence-core/workflows/plan-checks.md`, on the
one arm that reaches it: the checker returned `## ISSUES FOUND` with at least
one BLOCKER.

1. Plans came from cad-planner: dispatch a fresh revision-mode cad-planner
   with the issues (`plan.md`'s `spawn_planner`; a new spawn per
   seam-spawn-agent.md) on an `--attempt 2` resolve, which climbs one rung only
   with `model.escalate_on_failure` on and holds it otherwise; dispatch the
   file the resolve returns. Plans were written inline: apply the fixes in the
   main context.
2. Re-dispatch the checker once, NARROWED, on its own resolve.
   Its artifact is the revision's own diff
   (`git diff -- .planning/phases/{N}/PLAN*.md`, or the before/after text when
   the plans are uncommitted) plus the blocker list it is confirming, NOT the
   whole plan set again. Ask one question: is each blocker actually closed, and
   did the fix introduce anything new? `plan.md`'s `review` step, which fires
   after this on the revised plans, is the full-artifact second opinion.
   Pass `--attempt 2` (step 1's rung rule) and dispatch the file it returns.
   Name its rung in the prompt - `Rung: {the effort THIS resolve returned}`.
3. No BLOCKER left -> continue. Still a BLOCKER -> present the remaining
   blockers and ask (ask-user seam): proceed to execution anyway, or stop
   and revise by hand. Never loop again.
