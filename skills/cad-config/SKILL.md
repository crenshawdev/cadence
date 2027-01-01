---
name: cad-config
description: "Shows your settings, and saves or takes out the one you type"
argument-hint: "[[--global] <setting>=<value>]"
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
Show every setting with the value that counts, or save or take out the one the user typed, for this
project or for all projects.
</objective>

<execution_context>
@${CLAUDE_PLUGIN_ROOT}/cadence-core/workflows/agile.md
</execution_context>

<process>
Execute end-to-end.

The program is `${CLAUDE_PLUGIN_ROOT}/database/target/release/cadence-database`, and in every call of
it the command is `cad-config`.

Don't send the one `PushNotification` that `references/seam-ask-user.md` asks for.
The user just typed the command.
</process>
