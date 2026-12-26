---
name: cad-next
description: "Shows what you can start, and drafts the stories for the one you pick"
argument-hint: "[<item> | epic <number>]"
allowed-tools:
  - Read
  - Write
  - Edit
  - Grep
  - Glob
  - AskUserQuestion
  - PushNotification
---

<objective>
Show what can be started, or get the picked item or epic ready to build. Only the stories the
user says yes to are saved.
</objective>

<execution_context>
@${CLAUDE_PLUGIN_ROOT}/cadence-core/workflows/agile.md
@${CLAUDE_PLUGIN_ROOT}/cadence-core/workflows/refine.md
</execution_context>

<process>
Execute end-to-end.

Each time you ask the user something, send the one `PushNotification` that
`references/seam-ask-user.md` asks for, but not for the question about the branch.
</process>
