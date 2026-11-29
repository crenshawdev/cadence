---
name: cad-agile
description: "Starts the agile path - archives an old-path project's files or marks a new project"
argument-hint: ""
allowed-tools:
  - Read
  - Write
  - Edit
  - Grep
  - Glob
  - AskUserQuestion
  - PushNotification
  - SlashCommand
---

<objective>
Start the agile path: an old-path project's files move into
`.planning/_archive-old-path/` once you say yes, and any other project is
marked. Adding an epic isn't built yet.
</objective>

<execution_context>
@${CLAUDE_PLUGIN_ROOT}/cadence-core/workflows/agile.md
</execution_context>

<process>
Execute end-to-end.

Before any question to the user, send one `PushNotification` naming the
command, the phase or position line and what is needed, in one line under 200
characters, and skip it when the host has no such tool
(`references/seam-ask-user.md` has the full rule).
</process>
