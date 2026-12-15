<purpose>
Refinement, the agile path's step when the backlog holds uncut items and no
ready story that sprint planning can offer: the entries at the top become
stories in ready, and the run ends there. A script makes every write.
</purpose>

<process>

<step name="read">
Step 1. One call:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" backlog show
```

On `ok:false`, print `detail` and `hint`, one line each, and stop. The entries to
refine are the ones at the top that aren't ready: items not yet cut into
stories, stories still in backlog status, and a held ready story, one whose
`record` has a `held` that isn't empty. The build held it and a
sent-back sprint returned it, and sprint planning doesn't offer it. Other
ready stories are skipped. With none, say that nothing at the top of the
backlog needs refining, and end.
</step>

<step name="count">
Step 2. Before anything is refined, say how many of those top entries this run
will refine and why: enough for the next sprint, judged from the entries' epics
and how much each holds. A held story is among them, with the reason its
`held` gives. No number is fixed here. Ask once:

- header: "How many"
- question: "I'll refine the top {N} entries, because {the reason}. Keep {N}, or give another number?"
- options:
  - "Keep {N} (recommended) - refine the top {N}"
  - "Another number - I'll say how many"

Take the number the user gives. Nothing is written yet.
</step>

<step name="refine">
Step 3. For each chosen entry, in order, read what it says, and read the code it
touches only as far as naming the files each story will change takes. An item's
outcome, requirement IDs and spine decisions are read with its "done when" lines. Those lines are what its stories together must meet, and
they stay on the item. Then propose its stories. Each is a small piece of
work that delivers something by itself, with:
- what it delivers
- its acceptance lines, one check per line, each one Cadence can run or see fail
- the files it will change
- the stories it builds on

The splitting rule: cut where something is unknown, never to reach a count, and
stop when the next cut would leave a half not worth accepting. Propose each
story's size as S, M or L by the work it holds, never by hours or days. L means
split.

A held story's `held` reason says why the build stopped it, and what it needs
follows from that reason, never from the hold alone. One the build found too big
is split by that rule, and the reason says where. One that needs work no story
delivers is split into that work and the story as it was, which builds on it.
Either goes through the steps a split already
takes: the `story show` for its `rev` and its `built_on_by`, the sizes ask, the
split, then the move of each part to ready. Its parts have no held mark.

One whose `files` fell short, with nothing else wrong, isn't split. Step 5's
`story edit` gives it its whole `files` list with the paths its reason names
added, and this call lifts the hold. It is ready already, so step 6 makes no
move for it:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" story unhold --id <story ID>
```
</step>

<step name="sizes">
Step 4. An acceptance line that needs a paid model run to check, such as
`claude -p` or a live eval run, costs money each time it is checked. For each
such line, say before the ask which story holds it, that it needs a model run,
and how many runs one check of it takes.

Ask once, the stories and their sizes inside the question itself, so the ask
never goes out with no story shown:

- header: "Sizes"
- question: "{one line per proposed story: its item, what it delivers, its size; and under it, for a line that needs model runs, `needs {N} model runs: {the line}`}\n\nApprove these sizes, or say which to change? Nothing is written until you approve."
- options:
  - "Approve (recommended) - write the stories at these sizes"
  - "Change - I'll say which sizes change"

A story the user or Cadence sizes L is split by the rule before anything is
written. For a story already in the backlog that is to be split, run
`node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" story show --id <story ID>`
and show its `built_on_by` stories beside the proposed parts. For each of them
the user says which of the new parts it needs, so no dependency is cut silently.
When its `record` differs from the one step 1 gave, the story changed after
the parts were drafted, so redo step 3 for that story and ask again before
splitting. Show the changed list and ask again.
</step>

<step name="write">
Step 5. For each item, write `{"stories": [...]}`, in order, to a scratch file
with the Write tool. Each story takes these fields and no others:
- `delivers`: what it delivers, one text
- `acceptance`: its acceptance lines, a list of texts
- `files`: the files it will change, a list of repository-relative paths
- `builds_on`: a list of story IDs like `ST-3`, or an earlier story in the same
  list given as its place number, counted from 1
- `size`: `S`, `M` or `L`, as approved in step 4

`requirements` may be given too; left out, the story takes the item's. Then run:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" backlog cut --id <item ID> --payload <file>
```

A story already in backlog status gets its content and size from:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" story edit --id <story ID> --payload <file>
```

Its payload is one object of the story's own fields, not a `stories` list: only
the fields above that change, with `builds_on` as story IDs, such as
`{"files": ["a.mjs", "b.mjs"]}`.

A story this run split gets its `stories` list in order, the first replacing the
story itself, and the `rev` from a `story show` run right before that split.
When that show's `record` differs from the one step 4 showed, redo step 3 for
that story and ask again. When its `built_on_by` lists a story step 4 didn't
show, ask which of the new parts it needs, as step 4 does. Then split with that
show's `rev`:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" story split --id <story ID> --payload <file>
```

Right after each split succeeds, and before the next call, run the `story edit`
above on each `built_on_by` story whose builds-on the user re-pointed in step 4
for it, with the payload `{"builds_on": [<its new list>]}`. On `ok:false`, print
`detail` and `hint`, then go to step 7 to commit what this run's earlier calls
wrote, and end after it. That call wrote nothing.
</step>

<step name="ready">
Step 6. For each story this run's cuts, splits and refinement edits made, in
order (a `built_on_by` story edited only to re-point its builds-on isn't moved):

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" story move --id <story ID> --to ready
```

On `ok:false`, print `detail` and `hint`, then go to step 7 and end after it. The
stories already moved stay ready, and the next `/cad-next` picks up the rest
from the top.
</step>

<step name="commit">
Step 7. Read `planning.commit_docs`:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/config.mjs" get planning.commit_docs
```

Unless it is false, stage and commit
`.planning/agile/backlog.json`, `.planning/agile/stories/` and
`.planning/agile/sprints/`, by path, which also takes any record an earlier
stopped run left uncommitted, a closed sprint's included. When
`git ls-files --deleted -- .planning/agile/backlog.md` prints that path, add it
to both commands, so the old capture file's removal lands with the backlog. The
message is `docs: refine the backlog`, and the protected-branch guard applies
(`references/git-guard.md` rail 1):

```
git add -- .planning/agile/backlog.json .planning/agile/stories/ .planning/agile/sprints/
git commit -m "docs: refine the backlog" -- .planning/agile/backlog.json .planning/agile/stories/ .planning/agile/sprints/
```
</step>

<step name="report">
Step 8. For each story made ready: its ID, its size, what it delivers and the
item it was cut from. Then the commit.

The run ends here and starts no other step.
</step>

</process>
