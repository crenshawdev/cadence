---
name: cad-agile
description: "The agile path's one command - starts the agile path from a Seldon design with --brief"
argument-hint: "[--brief <design folder>]"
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
  - SlashCommand
---

<objective>
Ask what the project's setup leaves open, then turn the Seldon design `--brief`
names into `.planning/agile/` and commit it.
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
