---
name: cad-next
description: "Runs the agile path's next step, and refinement is the step it runs so far - it turns the top of the backlog into ready stories"
argument-hint: ""
allowed-tools:
  - Read
  - Write
  - Grep
  - Glob
  - AskUserQuestion
  - PushNotification
---

<objective>
Run the agile path's next step. Refinement is the step it runs: the top of the
backlog becomes stories in ready, and no other step starts.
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
