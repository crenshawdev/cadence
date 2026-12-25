---
name: cad-agile
description: "Adds an epic from your answers, on its own or as part of an initiative; the first run asks the setup questions once"
argument-hint: "[title]"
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
Add an epic from the user's answers, on its own or as part of an initiative.
The first run asks the setup questions once, up front.
</objective>

<execution_context>
@${CLAUDE_PLUGIN_ROOT}/cadence-core/workflows/agile.md
</execution_context>

<process>
Execute end-to-end.

Before you ask the user anything, send one `PushNotification` naming the command
and what is needed, in one line under 200 characters. Skip it when the host has
no such tool (`references/seam-ask-user.md`).
</process>
