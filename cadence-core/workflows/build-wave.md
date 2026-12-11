# /cad-next build: the wave section

A section of `build.md`, the agile path's build. It holds steps 5b to 5e, `launch`, `notice`, `merge` and `after-merge`: a wave built side by side in worktrees, then merged, reviewed and checked in the main tree. The step that sends the run here Reads it, and every call runs in the main tree on the sprint's branch.

<step name="launch">
Step 5b. Read `${CLAUDE_PLUGIN_ROOT}/cadence-core/references/execute-workflow.md`
once, and follow its section 1 for this wave with the sprint's file where it takes
the phase and each story's file where it takes a plan. Its `plan-overlap` call and
its pick of a wave aren't made: the wave call already answered this wave. Record the
pre-wave HEAD once with `git rev-parse HEAD`, and print it.

For each story of the wave:

- Compose its executor brief with the main tree's root, which makes the paths the
  brief names absolute there:

  ```
  node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" story brief --id <story> --sprint <N> --role executor --out-dir <the scratch directory> --main-root <the main tree's root>
  ```

  On `ok:false`, print `detail` and `hint`; the story leaves the wave, stays
  `in-progress` and is named in the report as not built.
- Its own resolve, since the risk floor differs by story, with its own bracket:

  ```
  node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/route.mjs" resolve --role cad-executor --attempt 1 \
    --sprint <the sprint file> --story <the story's file> \
    --bracket-read "CLAUDE.md,<the brief path>"
  ```

  Keep its `agent_type` and `model` (null when it answered none), and relay each
  `warnings[]` entry once for the run.
- Its prompt is step 9 item 4's, with these added: the pre-wave HEAD as the commit
  its worktree must start at; that section's restart sentence; the story's mode line
  from `references/worktree-executor.md`, with N and the story's ID filled in, in place
  of "Sequential executor on the normal working tree."; and the report path `<the scratch directory>/<story>-report.md`. Every `.planning/` path the
  prompt names, the sprint file, the story's file and the brief, is the main tree's
  absolute path. No range call is made for it: a worktree story's range is made after
  its merge.

When fewer than two stories are left, the ones left build one at a time in the main
tree as a refused launch does below.

**`args`**, with each story keyed by its file's path from the planning root, and
`batch_size` the value of `parallelization.max_concurrent_agents`:

```
{"plans": [{"plan": "<the story's file's path from the planning root>", "prompt": "<that story's prompt>", "agent_type": "<its resolve's>", "model": "<its resolve's, or null>"}], "batch_size": <parallelization.max_concurrent_agents>}
```

**Launch** with the `Workflow` tool by its named entry `cadence:execute-wave` and
`args`. If the name does not resolve, launch it with `scriptPath` set to
`${CLAUDE_PLUGIN_ROOT}/workflows/execute-wave.js`. The result prints `Transcript dir`
and `Run ID`: keep both, and end the turn. Keep as literals, since the next turn starts
with nothing remembered: the scratch directory, `Transcript dir`, `Run ID`, the
pre-wave HEAD, and for each story its brief path and its resolve's `agent_type` and
`model`.

**A launch the host refuses** closes each story's opened bracket as an `escalation`,
one call per story, since no notice will come:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/planning.mjs" trace append --sprint <the sprint file> --story <the story's file> --family lifecycle --event escalation --role cad-executor
```

Print one line, and build the wave one at a time in the main tree. These stories are
already planned and already `in-progress`, so steps 6 to 8c and step 9's move aren't
made again: each starts at step 9's item 2, the range rule's start form, and goes on
from there, with step 10's check before the next story starts.
</step>

<step name="notice">
Step 5c. The wave's notice resumes the run here, with nothing remembered but the
literals step 5b kept. Read `${CLAUDE_PLUGIN_ROOT}/cadence-core/references/execute-workflow.md`
and follow its section 2 for the run file and the call, with the sprint where it
names the phase. The notice cuts a long result short, so the seam reads the run
file whole:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/planning.mjs" workflow-run --sprint <the sprint file> --run-file <the run file> --out-dir <the scratch directory> --payload-ref <the scratch directory> --plans <the wave's story keys, comma-separated> [--notice-tokens <n> --notice-turns <n> --notice-duration-ms <n>]
```

`--plans` names each story by its file's path from the planning root, the key its
dispatch was recorded under. Relay each story's outcome with its ID, and name the
agent of each `restarted` entry as restarted by the host. A story whose digest reads
`PLAN COMPLETE` settled and goes on to step 5d. Any other outcome, a checkpoint, a
`PLAN PARTIAL`, a null digest or one that does not parse, did not settle, and step 5d
says what it takes.
</step>

<step name="merge">
Step 5d. Read `${CLAUDE_PLUGIN_ROOT}/cadence-core/references/execute-parallel.md`
and follow its steps 3 and 4 for the stories that settled, with the sprint where
they name the phase and the story where they name the plan. Every call here runs in
the main tree on the sprint's branch.

**The merges.** Each story's branch `cadence/sprint-<N>-<story ID>` merges into the
sprint's branch one at a time, in the wave's order. For each, print
`git rev-parse HEAD`, run `git merge --no-ff --no-edit '<branch>'`, print
`git rev-parse HEAD` again, and keep the two as the story's HEAD before the merge and
the HEAD it produced. `--no-ff` makes a merge commit even where a fast-forward was
possible, and that commit is what step 5f reads to tell a stopped run's merge from a
stopped build. Read the merge's exit status before anything else is recorded.

**Two things in those steps aren't a story's.** Step 4's cursor rewrite isn't made:
the cursor is the old path's, and `planning.mjs` refuses that call on an agile
project. And no report is committed or moved: a story's report stays in the scratch
directory, so a merge carries no report commit, whatever step 3 and
`execute-workflow.md` section 2 say of a plan's.

**A merge conflict** takes `execute-workflow.md` section 3's stop. The merge is left
in place, the story and the conflicting paths (`git diff --name-only --diff-filter=U`)
are named, and the user is asked through the ask-user seam. Nothing further is
merged, reviewed or checked, and the run never aborts or resolves the merge. Step 12
makes no records commit there, since a commit would conclude the conflicted merge.

**A merge git refuses.** A merge that exits non-zero with no unmerged paths
(`git diff --name-only --diff-filter=U` prints nothing), as `merge.ff=only` or a
refusing hook gives, is a stop of its own: the story and git's output are named and
the user is asked. The story gets no range and no move, and nothing further is
merged, reviewed or checked. Its branch stays, and the next run reads it as a merge
the user didn't finish, below.

**A merge the user finished.** A conflict leaves its story `in-progress` with its
branch and no range. When a run's answer holds an `in-progress` story whose branch
`cadence/sprint-<N>-<story ID>` exists, check whether the merge landed:

```
git merge-base --is-ancestor '<branch>' HEAD
```

When it holds, the merge's commit is the first line of
`git rev-list --first-parent --ancestry-path --reverse '<branch>..HEAD'`. Its first
parent and itself are the story's HEAD before the merge and the HEAD it produced,
and the pre-wave HEAD is `git merge-base '<branch>' '<that first parent>'`. Record
the range as below from that pre-wave HEAD to the branch's tip, delete the branch,
and take the story through step 5e by that pair before any other story of the answer
is planned or built. When it doesn't hold and `git rev-parse -q --verify MERGE_HEAD`
answers, the user hasn't finished the merge: stop and say so. Otherwise nothing
landed, and the story goes on at step 9 as an `in-progress` story does, with the
report naming the branch left behind.

**The range.** After a story's merge, and before its branch is deleted, read the
branch's tip:

```
git rev-parse 'cadence/sprint-<N>-<story ID>'
```

then record the story's range, the pre-wave HEAD as `first` and that tip as `last`:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" story range --id <story> --first <the pre-wave HEAD> --last <that tip>
```

This is the story's first range, made with the pair and no open range, since a
worktree story uses none. On `ok:false`, print `detail` and `hint`; the story stays
`in-progress`, the report names it, and step 5e leaves it out. On `ok:true` it stays
`in-progress` too: step 5e moves it to `review` once its risk status passes and its
diff review has settled, as step 9 orders them, so a story reaches `review` only with
both cleared.

A settled story with no branch landed nothing, so it gets no pair. Record that its
build made no commit with the start form and then the close at the same HEAD, and
step 5e moves it as above. The landing skips it once it is done:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" story range --id <story> --start
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" story range --id <story> --last HEAD
```

A fix an executor commits for the story afterwards in the main tree, for a review or
in its fix round, is recorded by step 9's range rule, which adds a range for it.

**Cleanup.** Remove a worktree only if the host kept it: look for the branch in
`git worktree list --porcelain`, and run `git worktree remove '<path>'` for it. Then
delete each merged branch with `git branch -d '<branch>'`.

**A story that didn't settle** takes `execute-workflow.md` section 3 with the story
where it names the plan: the stories that settled merge first as above, and its
report stays in the scratch directory. A `blocked` halt on the worktree's HEAD, the
base check of `references/worktree-executor.md`, is built once in the main tree after
the settled stories have merged. Record an `escalation` event for it, the call step 5b
makes for a refused launch, and it starts at step 9's item 2, already planned and
already `in-progress`. Its build is step 9's items 2 to 5, and item 5's close ends it
here: the risk step, the diff review and the move to `review` that item 5 and item 6
give it are step 5e's, which takes the story by the pair step 5e states for a rebuild.
</step>

<step name="after-merge">
Step 5e. After the merges, the stories that merged get their suite, their reviews and
their check, in the main tree on the sprint's branch, as step 5 of
`references/execute-parallel.md` and section 2 of `references/execute-workflow.md`
state it for a wave wider than 1, with the story where they name the plan. Every
`agile.mjs` call here runs in the main tree. A story's own range in this step is the
HEAD before its merge and the HEAD its merge produced, the pair step 5d kept, and a
story with no branch has one commit for both. A story whose merge the user finished
takes the pair step 5d's resumed merge found. A story rebuilt in the main tree after
a `blocked` halt never merged and has no such pair: its range is the one step 9a's
"Its range" states for a build, read with `story show --id <story>` after its close.
A merged story whose range write or move refused is in none of these: it stays
`in-progress`, and the next run's step 5f takes it.
Read `${CLAUDE_PLUGIN_ROOT}/cadence-core/workflows/build-review.md` once (one consult site - this step), for steps 9a and 9b.

1. **The suite** runs once after the wave's merges. Read the command here:
   `node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/config.mjs" get workflow.test_command`,
   and run it once if set. With `testing.scope` set and the key null, run the suite the
   project's manifest names and say which. With `testing.scope` unset, a null key runs
   nothing.
2. **The runs come first.** For every story of this step, in the wave's order, step 9a's skip
   or `risk-check run` over its pair: the skip when the two ends are one commit, with
   the HEAD before its merge as `--sha`, and otherwise the run with that HEAD as
   `--base` and the HEAD its merge produced as `--head`. The one-time ask for
   `surfaces-unanswered` is made once. A story rebuilt in the main tree also gets
   step 9a's clone arm for each clone its `range` holds an entry for, and step 9b's
   clone arm for its `diff` review.
3. **Then the fires.** Each `risk_surface` fire a run called for is blocking whatever
   the setting holds, as step 9a states it (D-13), and each story's `diff` review is
   step 9b's, sent only when `review.triggers.diff.when` isn't `phase_end`, with its
   pair as the refs. A fix a fire calls for is made as step 9 states.
4. **Then each story's `risk-check status`** over its pair, as step 9a states it. The
   call counts every story whose executor returned, so one story's waits on its
   wave-mates' records, which is why every run comes first. A story whose `status`
   passes is moved to `review`, and on `ok:false` print `detail` and `hint`: it stays
   `in-progress` and is not checked.

   ```
   node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" story move --id <story> --to review
   ```

   A story whose `status` refuses is not moved and not checked: the report names it,
   it stays `in-progress`, and the others go on.
5. **Then the check**, one story at a time in the wave's order, for each story item 4
   moved to `review`: step 10 for the story, and step 11's one fix round on a failing
   line. Where steps 10 and 11 send the run to the next story of the answer or to
   step 12, this step's next story is checked instead, and the run goes to step 12
   after the last one. Read `${CLAUDE_PLUGIN_ROOT}/cadence-core/workflows/build-check.md`
   once (one consult site - this step), for steps 10 and 11.

**A fix made here** is a `cad-executor` dispatch in the main tree, so it follows
step 9's range rule and step 9a's risk rule: the start before it, the close after it,
and the risk step over what it added before the story's next check.

A story that still fails after its fix round doesn't stop the reviews and checks of
the wave's other merged stories. They are already built, and each ends `done` or
failed in this run (D-32). The run names the failed story and plans and builds no new
story, which is what "the run ends" means for a wave. A story the wave left out stays
`ready`, and a story rebuilt in the main tree after a `blocked` halt waits for this
step, since its risk status waits on its wave-mates' records.

The run then goes to its end as step 12 and step 13 state: one wave, and no second
wave starts.
</step>
