---
name: cad-decision-review
description: "Adversarial refute-then-adjudicate pass over one load-bearing decision - an S-NN line or a Key decisions line - with per-objection rulings"
argument-hint: "[path/to/decision doc]"
allowed-tools:
  - Read
  - Glob
  - Grep
  - Task
  - AskUserQuestion
  - PushNotification
  - mcp__context7__resolve-library-id
  - mcp__context7__query-docs
  - mcp__plugin_context7_context7__resolve-library-id
  - mcp__plugin_context7_context7__query-docs
---

<objective>
Stress-test ONE decision the user names: reviewers try to refute it, then the
session checks each objection, rules on it and suggests what to change.
</objective>

<execution_context>
@${CLAUDE_PLUGIN_ROOT}/cadence-core/workflows/decision-review.md
</execution_context>

<process>
Run decision-review.md end to end with `$ARGUMENTS`.

Before you ask the user anything, send one `PushNotification` naming the command
and what is needed, in one line under 200 characters. Skip it when the host has
no such tool (`references/seam-ask-user.md`).
</process>
