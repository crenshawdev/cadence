---
name: cad-next
description: "Shows what you can start, and takes the one you pick on to built"
argument-hint: "[<item> | epic <number>]"
allowed-tools:
  - Read
  - Write
  - Edit
  - Grep
  - Glob
  - AskUserQuestion
  - PushNotification
  - Task
---

<objective>
Show what can be started, or take the picked item or epic on: its stories drafted, then planned
and built, or a spike's question answered. Only what the user says yes to is saved.
</objective>

<execution_context>
@${CLAUDE_PLUGIN_ROOT}/cadence-core/workflows/agile.md
@${CLAUDE_PLUGIN_ROOT}/cadence-core/workflows/refine.md
@${CLAUDE_PLUGIN_ROOT}/cadence-core/workflows/build.md
@${CLAUDE_PLUGIN_ROOT}/cadence-core/workflows/spike.md
</execution_context>

<process>
Execute end-to-end.

The program is `${CLAUDE_PLUGIN_ROOT}/database/target/release/cadence-database`, and in every call of
it the command is `cad-next`.

Each time you ask the user something, send the one `PushNotification` that
`references/seam-ask-user.md` asks for, but not for the question about the
epic's branch, the one about which release a bug goes in, or the one about the
patch branch's name.
</process>
