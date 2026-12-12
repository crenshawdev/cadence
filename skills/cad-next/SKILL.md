---
name: cad-next
description: "Takes the agile path's next step: runs refinement, sprint planning, a build, the sprint's review or the retrospective when one is next"
argument-hint: ""
allowed-tools:
  - Read
  - Write
  - Grep
  - Glob
  - AskUserQuestion
  - PushNotification
  - Task
  - Workflow
  - Workflow(cadence:build-wave)
  - Workflow(cadence:plan-wave)
  - Workflow(cadence:review-panel)
---

<objective>
Take the agile path's next step. It runs refinement, sprint planning, a build,
the sprint's review or the retrospective when one is next. No other step starts.
</objective>

<execution_context>
@${CLAUDE_PLUGIN_ROOT}/cadence-core/workflows/next.md
</execution_context>

<process>
Execute end-to-end.

Before any question to the user, send one `PushNotification` naming the
command, the phase or position line and what is needed, in one line under 200
characters, and skip it when the host has no such tool
(`references/seam-ask-user.md` has the full rule).

After a report that finished its step, not a stop's, mark the safe point, a no-op unless the session asked:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/clear-point.mjs" --agile
```
</process>
