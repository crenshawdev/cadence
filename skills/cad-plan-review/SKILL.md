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
Review a plan before anyone builds from it: one written by hand, brought in from
elsewhere, or changed after its first review. A build reviews the plans it writes, so
those don't need this.
</objective>

<process>
1. **The plan.** `$ARGUMENTS` is its path. When it is empty, ask for it. When there is no
   file there, say so and stop.

2. **The review.** Read
   `${CLAUDE_PLUGIN_ROOT}/cadence-core/references/review-triggers.md` and fire `plan`
   once, as a task's review:
   - `<slug>` is the plan's folder when it is in `.planning/agile/tasks/` or
     `.planning/tasks/`, and otherwise a short kebab-case form of its file name.
   - Its name starts with `plan-review`.
   - It is checked against `.planning/agile/project.md` and
     `.planning/agile/REQUIREMENTS.md`, each one that exists, and anything the plan
     itself says it was written from.

3. **The fixes** are the user's, or yours when they pick "Fix it" for a finding. Change
   nothing in the plan that nobody picked, whatever the gate.

4. **Report** what stands, what was fixed and where the review file is.

Before you ask the user anything, send one `PushNotification` naming the command
and what is needed, in one line under 200 characters. Skip it when the host has
no such tool (`references/seam-ask-user.md`).
</process>
