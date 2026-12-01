---
name: cad-next
description: "Takes the agile path's next step: runs refinement when it is next, and names any other step as not built yet"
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
Take the agile path's next step. It runs refinement when refinement is next, and
any other step it names, saying it isn't built yet. No other step starts.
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
