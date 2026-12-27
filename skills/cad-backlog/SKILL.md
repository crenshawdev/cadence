---
name: cad-backlog
description: "Shows the backlog in order, and adds, moves, drops or changes one item"
argument-hint: "[add [--story | --bug | --spike] [--epic <number>] <line> | <item> to top | <item> to <place> | <item> before <item> | <item> after <item> | drop <item> | edit <item> [--story | --bug | --spike] [--epic <number>] [<what should change>]]"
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
Show the backlog in order, or add, move, drop or change one item in it.
</objective>

<execution_context>
@${CLAUDE_PLUGIN_ROOT}/cadence-core/workflows/agile.md
</execution_context>

<process>
Execute end-to-end.

The program is `${CLAUDE_PLUGIN_ROOT}/database/target/release/cadence-database`, and in every call of
it the command is `cad-backlog`.

Don't send the one `PushNotification` that `references/seam-ask-user.md` asks for.
The user just typed the command.
</process>
