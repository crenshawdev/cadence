---
name: cad-agile
description: "The agile path's one command - starts a release from a Seldon design with --brief, or from a short interview without one, and on a project that has one open refines its next epic with you, builds its next story, asks you to accept a finished epic, closes a finished release or names what comes next"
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
With no release open, ask what the project's setup leaves open, then turn the
Seldon design `--brief` names, or one written from a short interview without
it, into `.planning/agile/` and commit it. With one
open, refine its next epic with the user, have an executor agent build its
next story, ask the user
to accept a finished epic, close the release once every epic is done, or name
its next step.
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

After a report that finished its step, not a stop's, mark the safe point, a no-op unless the session asked:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/clear-point.mjs" --agile
```
</process>
