---
name: cad-release
description: "Cuts a release on the agile path: ships everything accepted since the last release under its branch's version, writes its notes from the stories, merges the release branch into main with a tag and deletes the branch here and on its remote"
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
release under the version its branch was named for, shows which requirements
ship and which are still open, and leaves main merged and tagged. The release
branch is then deleted here and on its remote, so the next release gets a branch
of its own. That delete is the only push.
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
