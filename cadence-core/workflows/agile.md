<purpose>
Puts a project on Cadence's agile path the first time, and adds an epic every time. Show
each `warnings[]` entry once.
</purpose>

<process>

<step name="look">
Nothing is written here:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" check
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" setup
git rev-parse -q --verify HEAD >/dev/null 2>&1 || echo NO_COMMITS
```

On `ok:false`, print `detail` and `hint` and stop, except for `agile-needs-converting`,
which the next step handles. Keep the check's `digest`, and from `setup`: `open`, the
questions nobody has answered; `base`, the main branch; `commit`, whether the records are to
be committed; `ignored`, the records git ignores; and `policy_missing`.

When anything will be committed (`commit` true) and the repository has a commit, apply the
branch rule now, before the first write: `references/git-guard.md`, rail 1. Its answer holds
for the whole run.
</step>

<step name="move">
**A project planned in phases** (`action: "switch"`). Print what moves, without a line whose
list is empty:

```
Archived into .planning/_archive-old-path/: {switch.archive}
Left where it is: {switch.leave}
Copied into .planning/agile/:
  {each line of switch.copy}
```

- header: "Switch"
- question: "Move this project to the agile path? Unfinished phases become backlog items."
- options:
  - "Switch - move them as listed"
  - "Stop - nothing is written"

**An agile project from an older Cadence** (`agile-needs-converting`). Say what converting
does: the open release becomes one epic, unfinished stories and epics that were never cut
become backlog items, and finished work is archived in `.planning/agile/`.

- header: "Convert"
- question: "Convert this project to the agile path of this Cadence? Its other commands refuse it until you do."
- options:
  - "Convert - as described"
  - "Stop - nothing is written"

None is recommended. On Stop, end.
</step>

<step name="ask">
When `open` lists anything, or `policy_missing` is true, Read
`${CLAUDE_PLUGIN_ROOT}/cadence-core/workflows/agile-setup.md` and do its ask step. Every
question is asked before anything is written.
</step>

<step name="start">
After a yes to Convert:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" convert
```

Then, leaving out `--expect` after a convert, which has no digest:

```
git rev-parse --git-dir >/dev/null 2>&1 || git init
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" start --expect <the check's digest>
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
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" stage-switch
git status --porcelain --untracked-files=all -- .planning/records/state.json .planning/records/.gitignore .planning/config.json .github/cadence/coverage-policy.json
```

`stage-switch` stages what a move or a convert changed and answers it as `paths`. Commit
those and the listed files by path, and nothing else the user has staged:

```
git add -- <each listed file>
git --literal-pathspecs commit -m "<message>" -- <each listed file> <each of paths>
```

The message is "docs: convert to the agile path" after a convert, "docs: move to the agile
path" when there were `paths`, and "docs: start the agile path" otherwise. With nothing
listed and no `paths`, there is nothing to commit. When `stage-switch` or git refuses, print
why, report what was written, and end: no epic is added.
</step>

<step name="epic">
After a switch or a convert, the backlog holds the old work already, so say how many items
it has and ask:

- header: "Epic"
- question: "The unfinished work is in the backlog. Do you want to add a new epic now?"
- options:
  - "Not now - /cad-next goes on with the backlog"
  - "Add one - from a design or from your own answers"

With `--brief`, or with no move, don't ask. To add one, Read
`${CLAUDE_PLUGIN_ROOT}/cadence-core/workflows/agile-epic.md` and follow it.
</step>

<step name="report">
Say what was moved or converted, with the counts; what was set up; the commit, or why there
is none; the epic, when one was added, with its items; and that `/cad-next` is next.
</step>

</process>
