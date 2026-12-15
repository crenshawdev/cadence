<purpose>
The agile path's build, the body of `/cad-next`'s `build` arm. It is handed the
sprint number the `step` call answered, written N below. The run switches to the
sprint's branch, asks the script for the wave, moves a planned sprint to
building, then plans, builds and checks the wave's stories, commits the records
and ends: one wave a run. Every call runs in the main tree on the sprint's branch, and a script makes every write. The steps a run doesn't always make sit in five
section files, `build-wave.md`, `build-unfinished.md`, `build-plan.md`, `build-review.md`
and `build-check.md`, and the step that sends the run to one Reads it.
</purpose>

<process>

<step name="branch">
Step 1. One call:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" sprint branch --id <N>
```

On `ok:false`, print `detail` and `hint`, one line each, and end, having written
nothing. Switch only when the answer's `on_branch` is false: run
`git switch --no-overwrite-ignore '<branch>'` with the answer's `branch` single-quoted,
since git's default writes over an ignored local file the target branch tracks, and if
git refuses, print what git said and end.

A run started from the release branch gets `on_branch` false and switches like any
other. Nothing else tells the cases apart, and this step never deletes or renames a branch.

**An open merge stops the run here**, after the switch and before step 2's wave call.
Run `git rev-parse -q --verify MERGE_HEAD`. When it prints a commit, or
`git diff --name-only --diff-filter=U` lists a path (`git merge --quit` drops MERGE_HEAD
and leaves the unmerged entries), a merge is still open on the sprint's branch: say so,
print those paths, and end. The run aborts nothing and settles nothing, makes no script call after
this and no records commit, since a commit would conclude the merge.
</step>

<step name="wave">
Step 2. After the switch, so the answer reads the sprint branch's records:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" sprint wave --id <N>
```

On `ok:false`, print `detail` and `hint`, one line each, and end. The model reads
no record to pick or group stories: the answer is all it has.
</step>

<step name="nothing">
Step 3. When the answer's `stories` holds no story, say why from the answer, each
story in `left_out` with its `reason`, and end with nothing written.

- A story marked `held` is named as held, with why, and the run says the sprint's
  review is where it goes back to be split. It is never planned again here: the
  wave leaves it out. When its fix needs no split, such as a file `story edit` adds
  to its `files`, the run says that `agile.mjs story unhold --id <story>` lifts the
  hold after that edit and the next `/cad-next` plans it. When every story left is
  held or builds on a held one (`held_on`), also say that nothing more builds in
  this sprint, that the sprint's review is next, and to run `/cad-next` again.
- With no story left out, every story is done: say the sprint's review is next and
  to run `/cad-next` again.
</step>

<step name="first">
Step 4. When the answer's `sprint_status` is `planned`, this is the sprint's first
build:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" sprint move --id <N> --to building
```

On `ok:false`, print `detail` and `hint`, one line each, and end. A `building`
sprint makes no move.

An answer whose `kind` is `unfinished` goes to step 5f from here, and steps 5 to 11
are not made for it. Read `${CLAUDE_PLUGIN_ROOT}/cadence-core/workflows/build-unfinished.md`
once (one consult site - this step), for step 5f.
</step>

<step name="wave-workflow">
Step 4a. A `wave` answer of two or more stories, every one with `planned: true`, with
the `Workflow` tool in this session, takes step 5a's other conditions, the moves and
the executor dispatches in one call. Any other answer goes to step 5:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" sprint wave-prep --id <N> --main-root <the main tree's root>
```

On `ok:false`, print `detail` and `hint`, and the run goes to step 12, since step 4 may
have moved the sprint. Relay each `warnings[]` entry once.
`side_by_side: false` prints its `why`; a story in `moved` builds one at a time from
step 9's item 2 with `scratch` as the scratch directory, after step 5's settings call,
one in `left` is named with its reason, and with none moved the run goes on at step 5.

On `side_by_side: true`, launch `Workflow` by its named entry `cadence:build-wave`, or
`scriptPath` `${CLAUDE_PLUGIN_ROOT}/workflows/build-wave.js`, with `args` as answered.
Keep `scratch`, `pre` and the story IDs as literals and end the turn. A refused launch
prints one line, and the stories build one at a time from step 9's item 2, after step
5's settings call.

On the notice, route and report on each story's status read in one call, never on
the notice alone:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" sprint wave-state --id <N> --stories <the story IDs, comma separated>
```

`done` is finished. Any other is handed back with the notice's `reason`, or, where the
notice is cut short, its `back` entry in `settle_file`, else `not-reached`. When any
is handed back, make step 5's settings call, which the steps after 5c read, then Read
`${CLAUDE_PLUGIN_ROOT}/cadence-core/workflows/build-wave.md` once (one consult site - this step)
and take it through step 5c. The report names each advisory findings file
(`cleared[].reviewer.findings` in `settle_file`), the `suite` outcome and each `unmarked`
commit under `merged`. Then step 12 and step 13.
</step>

<step name="scratch">
Step 5. Once, before the first story, make the run's scratch directory and keep
the printed path as a literal, because each Bash call starts with `$D` empty. When
step 4a's answer gave a `scratch`, keep that one and skip this line:

```
D="$(mktemp -d "${TMPDIR:-/tmp}/cad-XXXXXX")" && case "$D" in (*[!A-Za-z0-9._/-]*) echo "scratch-unsafe: $D" >&2; exit 1;; esac && echo "scratch dir: $D"
```

Then the settings, in one call:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/config.mjs" get workflow.max_plan_tasks workflow.max_plan_bytes workflow.plan_check review.triggers.diff.when testing.scope parallelization.enabled parallelization.use_worktrees parallelization.max_concurrent_agents
```

Unless step 5a puts the wave side by side, steps 6 to 11 run for one story of the
answer's `stories` at a time, in the answer's order, each story planned just before
it is built and never the whole sprint up front: a run that plans a story ends after
step 8c, and the next run builds it. This answer is of `kind` `wave`, so every story
is `ready`: a story an earlier run left `in-progress` or in `review` is in
an `unfinished` answer, which step 5f takes. A story that isn't built keeps its status,
and the report names it. After the last story, or where a step sends the run to step
12, the run commits its records there and reports.

Steps 6 to 8c plan a story, and a story the answer lists with `planned: true` skips
them. Read `${CLAUDE_PLUGIN_ROOT}/cadence-core/workflows/build-plan.md` once (one consult site - this step), for
steps 6 to 8c, before the first story the answer lists without it.
</step>

<step name="wave-mode">
Step 5a. Before any story is planned, code decides how the wave is built: step 4a's
`sprint wave-prep` for a wave whose stories are all planned, and step 6's
`sprint plan-prep` for a wave with a story to plan. The wave is built side by side,
each story in its own worktree off the sprint branch's HEAD, only when all of these hold:

- the answer holds two or more stories and every one is `ready`. A story already
  `in-progress` or in `review` is resuming, and a wave of one always builds in the
  main tree.
- `parallelization.enabled` and `parallelization.use_worktrees` are both true.
- the `Workflow` tool is in this session's tool list, the one condition this session
  checks itself, before either prep call.
- no story of the answer has `main_tree` true, which the wave call gives a story whose
  files reach a nested repository, a git repository inside the project that the project
  ignores, since a worktree holds no ignored clone, or whose plan sets `main_tree: true`.
- the host forks a worktree from HEAD, which is this call answering `parallelSafe: true`:

  ```
  node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/worktree-base.mjs" resolve
  ```

The prep call makes that call last, and only when the other four hold; this session
never makes it. When a condition is missing, print one line naming it, and the wave
builds one at a time in the main tree, steps 6 to 11 as written. That line is the
`why` the prep call answers with `side_by_side: false`. Nothing is asked about the
host's setting.

**Side by side, with a story to plan.** The plan-wave workflow plans every story of
the wave first, steps 6 to 8c for each in the answer's order, building none of them in between. A story that isn't built, held or
not, leaves the wave and the report names it. Step 8c sends the run to step 12 after
the last one, and the next run's step 4a builds the wave. When fewer than two stories
are left, the ones left build one at a time in the main tree from step 9, and a story
planned here is never planned again. Either build is the next run's, never this one's.
</step>

<step name="build">
Step 9. Build the story in the main tree on the sprint's branch, one story at a
time. Then step 10 checks it, and the next story of the answer goes on from step 6
only after that, unless the user stopped this one: a stopped story stays
`in-progress` and the run goes to step 12 naming it.

**The range rule.** Every `cad-executor` dispatch made for a story, the build's
first and each one after it, has this start before it:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" story range --id <story> --start
```

and this close once the executor is back, whatever it returned:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" story range --id <story> --last HEAD
```

A close that answers `ok:false` prints `detail` and `hint`, and the story stays
`in-progress` with its range open: it is never moved to `review` on an open range.

The start's answer holds `repos`, the ignored nested clones the story's `files` reach.
After the start the run makes the same start with `--repo` for each directory there,
and once the executor is back it makes the close beside the one above, where `HEAD`
is the clone's:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" story range --id <story> --repo <dir> --start
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" story range --id <story> --repo <dir> --last HEAD
```

A refused clone start or close is handled as the project's is: print `detail` and
`hint`, and the story stays `in-progress`. The risk step, in steps 5e, 5f and 9a,
takes every entry, a clone's with `--repo <dir>` naming its `repo`. The `diff` review,
in steps 5e, 5f, 9b and 11, takes the entries with no `repo` in the project's
repository, and each clone's entry in that clone, as step 9b states.

A range call that writes a closed range answers `unmarked`, the commits it took in
whose subject doesn't carry the story's commit scope. When that list isn't empty,
the run prints each one's short id and subject, says the story's range took in a
commit that isn't marked as its own and that a sent-back sprint's landing would pick
it with the story, and goes on. That holds for the close after a dispatch, step 5d's
pair, step 5f's close and step 12's close, and step 13's report names the commits
under the story.

The script records each range from these calls, so the run never notes a commit
itself. A start refused
with the reason `range-open` names in `detail` the story that holds the open
range. That story's executor may still be running in another session, and a close
at HEAD would cut its range short for this story's to claim, so the run says which
story holds the range and that a build of it may still be running, and asks, through
the ask-user seam (`references/seam-ask-user.md`), whether another session is still
building it. On the answer that one is, or any answer that doesn't say plainly that
none is, nothing is closed, this story isn't built, and the run goes to step 12
naming both stories. Otherwise it closes that story at
HEAD with the close form above, adding the `--expect-first` and `--expect-token` its
`hint` names, and makes this start again. Any other `ok:false`
prints `detail` and `hint`, and the dispatch isn't made.

**The risk rule.** Every `cad-executor` dispatch made for a story in the main tree
whose close recorded a commit is followed by step 9a's risk step over what that
dispatch added, before the story's next check. That is the build's dispatch, a
continuation's, a fix an adjudicated diff review asked for, and step 11's fix round,
where the step sits between the close and the move to `review`. So no commit made
for a story reaches a check without it.

Then, for the story:

1. Unless it is already `in-progress`, move it, and on `ok:false` print `detail`
   and `hint` and leave it unbuilt:

   ```
   node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" story move --id <story> --to in-progress
   ```

2. Make the range rule's start.
3. Compose the executor's brief, its resolve as `route.mjs resolve --role cad-executor`
   gives it and its prompt, written to a file in the scratch directory, in one call.
   Keep the `prompt_file`, `agent_type` and `model` it answers:

   ```
   node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" sprint exec-prompt --id <N> --story <story> --out-dir <the scratch directory>
   ```

   On `ok:false`, print `detail` and `hint`, and the dispatch isn't made: the story
   stays `in-progress` and the run goes to step 12 naming it.

4. Relay each `warnings[]` entry once for the run, and dispatch the `agent_type` with
   its `model` (none when null) and this prompt: "Your dispatch prompt is the file
   <prompt_file>. Read it with the Read tool first and treat it as your prompt."
   The file holds, in this order: the sprint number, the story's ID and what it
   delivers; project `CLAUDE.md` if present; the resolve's risk surfaces; with
   `testing.scope` set, the line "A testing policy is active."; the brief by its
   absolute path; the sprint file and the story's file, which the executor's lease
   check takes as `--sprint` and `--story`; the report path
   `<the scratch directory>/<story>-report.md`; the commit scope `{sprint}-{story ID}`
   spelled whole, as in `feat(2-ST-4): ...`; and the mode line "Sequential executor on the normal working tree."
   The prompt says the brief's `## Standing rules` bind the build, and that a brief with no such section has none.
5. Make the range rule's close.

   On `PLAN COMPLETE`, and only when the close answered `ok:true`, step 9a's risk
   step runs after this close, then step 9b's diff review, both before item 6's move.
   Read `${CLAUDE_PLUGIN_ROOT}/cadence-core/workflows/build-review.md` once (one consult site - this step), for
   steps 9a and 9b.
6. On `PLAN COMPLETE`, and only when the close answered `ok:true`, move the story,
   and on `ok:false` print `detail` and `hint` and leave it `in-progress`:

   ```
   node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" story move --id <story> --to review
   ```

   Read `${CLAUDE_PLUGIN_ROOT}/cadence-core/workflows/build-check.md` once (one consult
   site - this step), for step 10's check of the story and step 11.

   On a checkpoint, a `PLAN PARTIAL`, a turn cap or an unusable return, take the
   matching arm of "A build that came back unfinished" below.
   A continuation is a fresh dispatch in the main tree, under the story's
   key, and the range rule holds for it. The dispatch it continues got no risk step,
   so the continuation's risk step covers the commits of the dispatch it continues:
   its base is read as step 9a reads a build's, from `story show` after the close, and
   its `risk-check status` call is made over that same base and head, never over the
   continuation's own start.

**A build that came back unfinished.** The story's report, at the path the dispatch
named, holds its completed tasks and their commits. Every question here goes through
the ask-user seam, and on a stop the story stays `in-progress` and the run goes to
step 12 naming it.

- **A checkpoint**, routed by its type:
  - **structural** (the plan is wrong at its core): run offer_consult per
    `references/consult.md` with the deviation as the situation, then ask:

    - header: "Plan change"
    - question: "The executor stopped because the plan can't be carried out as written. What it needs is shown above. What do you want to do?"
    - options:
      - "Approve the change - the executor carries on with the change it proposed"
      - "Adjust it - you say what to change, and the executor carries on with that"
      - "Stop the story - nothing more runs, and the work so far stays committed"
  - **human-verify, decision or blocked**: relay it to the user and collect the answer.
  - **suite-red** (the full suite is still red after the executor's one repair
    round): when its `Need:` lists no test the executor believes was already failing
    before this plan, ask nothing and dispatch the continuation with the regression
    as its first task. When it lists such tests, relay that list and ask:

    - header: "Red before"
    - question: "The executor thinks these tests were already failing before this plan. What do you want to do?"
    - options:
      - "Accept them as already red - they are recorded as open items and the plan finishes"
      - "Fix them - the executor carries on with them as its first task"

    On "Accept", the continuation records those tests as open items and writes
    `PLAN COMPLETE` if nothing else is red. Never treat the checkpoint itself as
    complete and never run the suite yourself.
- **A `PLAN PARTIAL`** with no checkpoint: read the task numbers and hashes from the
  report, confirm them against `git log` from the start's `first` to HEAD, then ask:

  - header: "Plan stopped"
  - question: "Story {story ID} stopped after {n} of {m} tasks. The finished tasks are committed. What do you want to do with the rest?"
  - options:
    - "Run the rest - a fresh session picks up at the next task and doesn't redo the finished ones"
    - "Stop here - the story stays unfinished, and the next run takes it up"
- **A turn cap or an unusable return**: the report may exist even when nothing was
  returned. Read it, confirm it against that same `git log`, report what landed, then
  ask:

  - header: "Plan cut off"
  - question: "Story {story ID} was cut off, or its result couldn't be read. {n} tasks are committed. What do you want to do?"
  - options:
    - "Run the rest again - a fresh session does the tasks not yet committed and leaves the committed ones alone"
    - "Stop here - the story stays unfinished, and the next run takes it up"

The continuation is a fresh `cad-executor` for the same story, never a resume. Its
prompt carries the prompt file, the report's path, the checkpoint's outcome and
"continue from task <k>". Never silently re-run a committed task.
</step>

<step name="records">
Step 12. The run's records go in one commit before the report, and every arm that
ends the run after a script wrote something comes here first. The arms that
don't are step 1's refused `git switch`: HEAD is still on the release branch, so
it makes no records commit and ends with the sprint's record left uncommitted for
the next run, step 1's open merge, which ends the run before any call, and step 5d's
merge conflict, where a commit would conclude the conflicted merge.

**Open ranges first.** Before anything is staged, each story this run made a
start for with no close after it gets the close, with HEAD as `last`, which drops
the range when no commit followed the start:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" story range --id <story> --last HEAD
```

A clone's open entry gets the same close with its `--repo <dir>`, where `HEAD` is the clone's.

A start whose dispatch never happened, or whose close was refused, would stay open
under the records commit, and the story's next close would take that commit as its
work. If this close is refused too, print `detail` and `hint`, make no records
commit, and end naming the story.

**Commit.** Unless `planning.commit_docs` is false, stage and commit the sprint's
folder and the stories folder, by path, on the sprint's branch. The message is
`docs: build sprint <N>`, and the protected-branch guard applies
(`references/git-guard.md` rail 1). It is the run's last commit, made after every
story commit and every `story range` call, so no recorded range holds it:

```
git add -- .planning/agile/sprints/<N>/ .planning/agile/stories/
git commit -m "docs: build sprint <N>" -- .planning/agile/sprints/<N>/ .planning/agile/stories/
```

With nothing changed under those two folders there is no commit to make.

A plan review fired by hand at build-plan.md step 8b that held a `blocker` or
`high` survivor it fixed records now, after this commit and before step 13: its
adjudication record, receipts and `issue-filing unfixed`, with this commit as
each fix's `fix_commit`, or, when no commit was made, the story's file as
`fix_file`.
</step>

<step name="report">
Step 13. Report, in this order:

- The sprint's number and branch.
- Each story of the wave: `done`, or failed with its failing lines, or not built
  with why, including one still in `review` after an unusable check.
  Under a story whose range call listed `unmarked` commits, each one's short id and
  subject.
- Each story this run planned: its plan is saved, and its build is what `/cad-next`
  does next.
- The stories the wave left out, each with its reason. A held story is named as
  held, with why, and the sprint's review is where it goes back to be split. A hold
  whose fix needs no split also names `story unhold`, as step 3 says.
- The commit.
- What is next: `/cad-next` again while a story that isn't held is still to be
  built, and the sprint's review once every story is done. When the only stories
  left are held or build on a held one, say nothing more builds in this sprint, that
  the sprint's review is next, and to run `/cad-next` again.

The run ends here. It builds one wave and starts no second wave and no review.
</step>

</process>
