---
name: cad-agile
description: "Adds an epic from your answers, on its own or as part of an initiative, or changes one; the first run asks the setup questions once"
argument-hint: "[<title> | edit <epic> [--initiative <number or none>] [--catch-all <yes or no>] [--review <date or none>] [--branch <name>] [<what should change>]]"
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
Add an epic from the user's answers, on its own or as part of an initiative, or change one.
The first run asks the setup questions once, up front.
</objective>

<execution_context>
@${CLAUDE_PLUGIN_ROOT}/cadence-core/workflows/agile.md
</execution_context>

<process>
Execute end-to-end.

The program is `${CLAUDE_PLUGIN_ROOT}/database/target/release/cadence-database`, and in every call of
it the command is `cad-agile`.

Don't send the one `PushNotification` that `references/seam-ask-user.md` asks for.
The user just typed the command.
</process>
