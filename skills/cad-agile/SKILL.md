---
name: cad-agile
description: "Adds an epic from a Seldon design or from its own questions; the first run asks the setup questions once, and an old-path project is archived first"
argument-hint: "[--brief <design folder>]"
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
Add an epic, from a Seldon design with `--brief <folder>` or from its own
questions. The first run asks the setup questions once, up front, and an
old-path project's files move into `.planning/_archive-old-path/` once you say
yes.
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
