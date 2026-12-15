<purpose>
Shows what a finished sprint's records say, settles with the user what to keep and what to
change, and closes the sprint. Scripts make every write, and the calls below show all there
is to show: open no record yourself. You are handed the sprint's
number, N.
</purpose>

<process>

<step name="branch">
Read `${CLAUDE_PLUGIN_ROOT}/cadence-core/references/release-branch.md` and do it. When that
switched branches, ask again what is next, and when it isn't `retrospective` for sprint N,
say what it is and end:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" step
```
</step>

<step name="read">
```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" sprint retro --id <N>
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" sprint lessons --id <N>
```

On `ok:false`, print `detail` and `hint` and end.

When the first answers `written: true`, an earlier run wrote the retrospective. Print its
`text`, say so, and go to **Standing rules** with its `record`.

Otherwise print what `evidence` holds, and no figure that isn't in it:

- each story: how each acceptance line was ruled and what it showed, whether it is held or
  needed no commit, its number of commits or why they couldn't be counted, and its findings.
  `advisory` findings were reported and never checked, so show them apart from the rest
- the stories that went back, and which of those were held
- the sprint's own findings, and anything in `unreadable`

Then print the earlier lessons from the second call, each with its sprint and its number.
</step>

<step name="draft">
Draft three lists from that evidence: what went well, what could be better, and what to
change next. Each line of the last one becomes a backlog item, so it is one change to how
the work is done that makes sense on its own. That list may be empty.

When a change repeats an earlier lesson, say which one you think it is.

Show the draft and ask. Put each repeat you propose in the same call, up to the four
questions it takes, and any that are left in further calls, with the first question in the
last one:

- header: "Retro"
- question: "Write the retrospective as shown? Each change becomes a backlog item, and it can't be rewritten later."
- options:
  - "Write it (recommended) - save it and add the items"
  - "Change - I'll say what to change"

- header: "Repeats"
- question: "Is \"{the change}\" the same lesson as sprint {n}'s \"{the earlier line}\"? If it is, it becomes a standing rule that every later story is planned and built by."
- options:
  - "Same lesson - make it a standing rule"
  - "Different - keep it as a backlog item only"

After a change, show the draft and ask again. Nothing is written before the user says so.
</step>

<step name="write">
Write this with the Write tool to a scratch file. `repeats` is there only for a match the
user confirmed, with the `sprint` and `lesson` of the earlier one:

```json
{"went_well": ["<line>"], "do_better": ["<line>"],
 "change_next": [{"line": "<one change>"},
                 {"line": "<another>", "repeats": {"sprint": 2, "lesson": 1}}]}
```

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" sprint retro-write --id <N> --payload <file>
```

On `ok:false`, print `detail` and `hint` and end. Keep the `paths` it answers.
</step>

<step name="rules">
**Standing rules.** A lesson becomes a rule when it has `repeats` and a commit of this sprint
shows it. With none, go on.

For each, find that commit in the sprint's stories. Their ranges come from:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" story show --id <story>
```

Use `record.range`, or for a story that went back, the `range` of this sprint's entry in
`record.went_back`. Read the log of `first..last`, with `git -C <repo>` when the range names
a `repo`. Then, with the lesson's place in `change_next` counted from 1:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" sprint promote --id <N> --lesson <place> --commit <commit> [--repo <that repo>]
```

Keep the `paths` it answers. `added: false` means it was a rule already. On `ok:false`, or
when no commit shows the lesson, say so and that it stays a backlog item, and go on.
</step>

<step name="records">
Unless `planning.commit_docs` is false, commit the paths those calls answered, and no
others, under the protected-branch guard (`references/git-guard.md`, rail 1).

When `git status --porcelain -- .planning/agile/backlog.md` prints a line with a `D`, an old
list was moved into `backlog.json`. Take that file too, run
`git rm --cached --quiet --ignore-unmatch -- .planning/agile/backlog.md`, and add
the old path to the commit but not to `git add`, which refuses a file that is gone.

When an earlier run wrote the retrospective, run
`git status --porcelain -- .planning/agile/sprints/<N>/retro.json`. If it prints a line, that
run stopped before its commit: commit that file, with `.planning/agile/backlog.json` when
`change_next` isn't empty, and `.planning/agile/rules.json` when a rule was added. If it
prints nothing, commit only what this run wrote.

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/config.mjs" get planning.commit_docs
git add -- <paths>
git commit -m "docs: retrospective for sprint <N>" -- <paths>
```

Skip the commit when `git diff --cached --quiet -- <paths>` exits 0, since nothing is left
to commit. When git refuses, print what it said and end: the sprint stays in review, and
`/cad-next` goes on from here once that is settled.
</step>

<step name="close">
```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" sprint move --id <N> --to closed
```

On `ok:false`, print `detail` and `hint` and end. Then commit the `paths` it answered the
same way, with `docs: close sprint <N>`. When git refuses that one, print what it said and
that the sprint is closed, and that the next refinement or sprint planning commits the file.

Report that the sprint is closed, the items its changes became, the rules added, the lessons
that didn't become one and why, and the commits. The run ends.
</step>

</process>
