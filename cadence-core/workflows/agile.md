<purpose>
Asks the setup questions the first time, and adds an epic every time. Show each `warnings[]`
entry once.
</purpose>

<process>

<step name="look">
Nothing is written here:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" check
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" setup
git rev-parse -q --verify HEAD >/dev/null 2>&1 || echo NO_COMMITS
```

On `ok:false`, print `detail` and `hint` and stop. Keep from `setup`: `open`, the questions
nobody has answered; `base`, the main branch; `commit`, whether the records are to be
committed; `ignored`, the records git ignores; and `policy_missing`.

When the testing policy will be committed (`commit` true, with `testing` in `open` or
`policy_missing` true) and the repository has a commit, apply the branch rule now, before the
first write: `references/git-guard.md`, rail 1. Its answer holds for the whole run.
</step>

<step name="ask">
When `open` lists anything, or `policy_missing` is true, Read
`${CLAUDE_PLUGIN_ROOT}/cadence-core/workflows/agile-setup.md` and do its ask step. Every
question is asked before anything is written.
</step>

<step name="save">
```
git rev-parse --git-dir >/dev/null 2>&1 || git init
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" setup --save-base
```

The last one saves the main branch's name when it isn't `main`, so a project on `master` can
open a release. On any `ok:false`, print `detail` and `hint` and end. Then do
`agile-setup.md`'s write step when it was read.
</step>

<step name="commit">
With `commit` false, commit nothing, and say why: the records are set to stay local, or git
ignores the files in `ignored`. Otherwise:

```
git status --porcelain --untracked-files=all -- .github/cadence/coverage-policy.json
```

When it lists the file, commit it by path, and nothing else the user has staged. The branch
rule applies first, unless it was answered in this run:

```
git add -- .github/cadence/coverage-policy.json
git commit -m "docs: add the testing policy" -- .github/cadence/coverage-policy.json
```

When git refuses, print why, report what was written, and end: no epic is added.
</step>

<step name="epic">
Ask, and check none of the answers yourself. The call at the end does.

- header: "Epic"
- question: "What is this epic called, and what should it achieve once it's done?"
- header: "Catch-all"
- question: "Is this a catch-all epic, one that never finishes on its own?"
- options:
  - "No - it's done when its work is done"
  - "Yes - it stays open, and needs a review date"
- header: "Review date"
- question: "When should this epic be reviewed? Write the date like 2026-12-24."

A normal epic may answer "None". Then see which initiatives are open:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" initiative list
```

On `ok:false`, print `detail` and `hint` and end. Leave out "One you already have" when the
list is empty:

- header: "Initiative"
- question: "Is this epic part of an initiative?"
- options:
  - "None"
  - "One you already have"
  - "A new one"

On "One you already have", show each initiative as its number and title and ask for the
number. On "A new one", ask:

- header: "Initiative"
- question: "What is this initiative called, and what is it for?"

Write the answers with the Write tool to `payload.json` in a scratch folder, made with
`D="$(mktemp -d "${TMPDIR:-/tmp}/cad-XXXXXX")"`:

```json
{"title": "Exports", "description": "Users can take their data with them",
 "catch_all": false, "review_date": null, "initiative": null}
```

`review_date` is the date as text, or null for "None". `initiative` is null, the number of
one they have, or `{"title": "Version 7", "description": ""}` for a new one.

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" epic intake --payload <D>/payload.json
```

On `ok:false`, nothing was saved. Print `detail` and `hint` and end.
</step>

<step name="report">
Say what was set up; the commit, or why there is none; and the epic's number and title, with
its initiative.
</step>

</process>
