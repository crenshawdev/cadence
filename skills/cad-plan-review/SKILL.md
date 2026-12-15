---
name: cad-plan-review
description: "On-demand adversarial review of a plan before code - for a hand-written, imported or just-edited plan (a build fires this itself)"
argument-hint: "<path/to/PLAN.md>"
allowed-tools:
  - Read
  - Glob
  - Grep
  - Task
  - AskUserQuestion
  - PushNotification
  - Workflow
  - Workflow(cadence:review-panel)
---

<objective>
Run the review subsystem's `plan` trigger on demand against a chosen plan the
automatic review does not cover: one written by hand, imported from elsewhere,
or edited after its first review. When a build plans a story it fires this
trigger itself.

There is no separate reviewer here and no convergence loop: this delegates to
`fire(plan)` once, and the resolved gate decides what happens to the findings.
</objective>

<process>
1. **Resolve the target plan** from `$ARGUMENTS`, which is the plan's path. Empty ->
   ask (ask-user seam) for the path. If no plan file is found there, report it and
   stop - there is nothing to review.

2. **Fire the `plan` trigger** with the resolved plan file as the artifact -
   Read `${CLAUDE_PLUGIN_ROOT}/cadence-core/references/review-triggers.md` here,
   not preloaded (one site), and run the fire as it says, a task's fire. The
   `<slug>` is the plan's folder under `.planning/agile/tasks/` or
   `.planning/tasks/`, or a short kebab
   of its file name. On an agile project the plan is checked against
   `.planning/agile/project.md` and `.planning/agile/REQUIREMENTS.md`, each if
   present.

3. **Report** the outcome: for advisory, the findings; for blocking, the
   PASS/FAIL and surviving blocker/high findings; for adjudicated, the grounded
   survivor list. Do NOT auto-apply changes to the plan - present the survivors
   and let the user decide what to fix.

Before any question to the user, send one `PushNotification` naming the
command, the position line and what is needed, in one line under 200
characters, and skip it when the host has no such tool
(`references/seam-ask-user.md` has the full rule).
</process>
