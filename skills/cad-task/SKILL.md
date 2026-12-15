---
name: cad-task
description: "Execute a small task with atomic commits - inline by default, --plan for multi-step work"
argument-hint: "[task description] [--plan]"
allowed-tools:
  - Read
  - Write
  - Edit
  - Grep
  - Glob
  - AskUserQuestion
  - PushNotification
  - Task
  - Workflow
  - Workflow(cadence:review-panel)
---

<objective>
Do a small task now, outside the sprint, in small commits. `--plan` writes a short plan
first. Work the size of a feature isn't done here.
</objective>

<execution_context>
@${CLAUDE_PLUGIN_ROOT}/cadence-core/workflows/task.md
</execution_context>

<process>
Execute end-to-end.

Before you ask the user anything, send one `PushNotification` naming the command
and what is needed, in one line under 200 characters. Skip it when the host has
no such tool (`references/seam-ask-user.md`).
</process>
