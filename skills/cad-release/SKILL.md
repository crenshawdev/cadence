---
name: cad-release
description: "Cuts a release on the agile path: ships everything accepted since the last release, writes its notes from the stories, merges the release branch into main with a tag and starts the release branch again from main"
argument-hint: ""
allowed-tools:
  - Read
  - Grep
  - Glob
  - AskUserQuestion
  - PushNotification
---

<objective>
Cut a release when you decide to. It ships everything accepted since the last
release, shows which requirements ship and which are still open, asks for the
version, and leaves main merged and tagged with the release branch starting
from it. It pushes nothing.
</objective>

<execution_context>
@${CLAUDE_PLUGIN_ROOT}/cadence-core/workflows/release.md
</execution_context>

<process>
Before anything else, run the read-only probe, which asks which path the project
is on:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/planning.mjs" trace ignore --check --root .
```

On reason `agile-path`, go on. On reason `agile-needs-converting`, stop with the
answer's `detail` and `hint`, one line each, and nothing after them. Any other
answer is a project that isn't on the agile path: stop with this line and
nothing after it: "This command runs on the agile path; on this project use
`/cad-milestone`."

Execute the release workflow end-to-end.

Before any question to the user, send one `PushNotification` naming the
command, the phase or position line and what is needed, in one line under 200
characters, and skip it when the host has no such tool
(`references/seam-ask-user.md` has the full rule).
</process>
