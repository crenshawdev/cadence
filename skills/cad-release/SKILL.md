---
name: cad-release
description: "Releases the branch you're on under a version: merges it into main with a tag and gets it to the remote"
argument-hint: "[<version>]"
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
Release the branch you're on under a version, and follow it until users can get it. When a check
fails, say why and offer to fix it.
</objective>

<execution_context>
@${CLAUDE_PLUGIN_ROOT}/cadence-core/workflows/agile.md
</execution_context>

<process>
Execute end-to-end.

The program is `${CLAUDE_PLUGIN_ROOT}/database/target/release/cadence-database`, and in every call of
it the command is `cad-release`.

Don't send the one `PushNotification` that `references/seam-ask-user.md` asks for.
The user just typed the command.
</process>
