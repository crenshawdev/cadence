---
name: cad-next
description: "Takes the agile path's next step: runs refinement, sprint planning, a build or the sprint's review when one is next, and names the retrospective as not built yet"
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
  - Workflow(cadence:execute-wave)
  - Workflow(cadence:review-panel)
---

<objective>
Take the agile path's next step. It runs refinement, sprint planning, a build or
the sprint's review when one is next, and names the retrospective, saying it
isn't built yet. No other step starts.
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
</process>
