---
name: cad-config
description: "Opens your settings, on the tab or setting you name, and saves one you type with its value"
argument-hint: "[<tab or setting> | [--global] <setting>=<value>]"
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
Open the settings so the user can change one, on the tab or setting of their word when they typed one.
A setting typed with its value is saved right away, for this project or for all projects.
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
