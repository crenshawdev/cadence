---
name: cad-execute
description: "Execute a phase's plans - a subagent per plan, an atomic commit per task, a slim per-phase SUMMARY"
argument-hint: "[phase number] [--rerun]"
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
  - Workflow(cadence:execute-wave)
---

<objective>
Execute a phase's plans with Cadence's guarantees: protected-branch guard
before the first dispatch, one cad-executor per plan, one atomic conventional
commit per task, deviations recorded, a SUMMARY.md at the end.
</objective>

<execution_context>
@${CLAUDE_PLUGIN_ROOT}/cadence-core/workflows/execute.md
</execution_context>

<process>
Before anything else, run the read-only probe, which asks which path the project
is on:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/planning.mjs" trace ignore --check --root .
```

On reason `agile-path`, stop with this line and nothing after it:
"This project is on the agile path, where this command doesn't run."
On reason `agile-needs-converting`, stop with the answer's `detail` and `hint`,
one line each, and nothing after them. Any other answer goes on.

Execute end-to-end.

Before any question to the user, send one `PushNotification` naming the
command, the phase or position line and what is needed, in one line under 200
characters, and skip it when the host has no such tool
(`references/seam-ask-user.md` has the full rule).
</process>
