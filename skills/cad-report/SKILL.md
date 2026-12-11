---
name: cad-report
description: "Render a phase's run record as a receipts narrative - what each dispatch cost, what the gates caught, what got refuted - straight from trace.jsonl and the phase artifacts"
argument-hint: "[phase] [--all]"
allowed-tools:
  - Read
  - Grep
  - Glob
---

<objective>
Render a phase's run record (`.planning/records/trace.jsonl`) and phase artifacts
as a report; `--all` spans the whole record.
</objective>

<execution_context>
@${CLAUDE_PLUGIN_ROOT}/cadence-core/workflows/report.md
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
</process>
