# /cad-next build: the plan section

A section of `build.md`, the agile path's build. It holds steps 6 to 8c, `plan`, `plan-write`, `plan-brief`, `plan-check`, `plan-review` and `plan-done`: planning, checking and reviewing a story before it is built. The step that sends the run here Reads it, and every call runs in the main tree on the sprint's branch.

<step name="plan">
Step 6. A story the wave answer lists with `planned: true` was planned, checked and
reviewed by an earlier run, and steps 6 to 8c are skipped for it: it goes on from
step 9, or side by side to step 5a's moves. Every other story starts here.

**Every plan goes through the plan-wave workflow.** Steps 7 to 8c are what it runs for
each story, through Cadence's own commands, and this session runs one of them itself
only for a story the workflow hands back. Without the `Workflow` tool in this session
no story is planned: say that planning needs it, and the run goes to step 12.

**The prep.** Before any story is built, this call is made once for the wave, and it
tests step 5a's conditions in code. One at a time, a later story of the answer
reaches this step with no plan, and the call names it with `--story <story>`:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" sprint plan-prep --id <N> --main-root <the main tree's root> --out-dir <the scratch directory>
```

On `ok:false`, print `detail` and `hint`, and no story is planned. Relay each
`warnings[]` entry once, and print `why` when `side_by_side` is false. Each story in
`left` isn't built, named with its reason. An empty `plan` plans nothing now: the run
goes on from step 9 with the first story the wave answer lists with `planned: true`,
or to step 12 when there is none.

For each story in `plan`, the call composes the story's input into the scratch
directory (`story brief --role story`), resolves the planner with `--attempt 1`
(`route.mjs resolve --role cad-planner`), and writes the planner's prompt. **The
planner agent plans every story.** It writes the plan to the story's plan
file, `<the scratch directory>/<story>-plan.md`, and every later step names that
path instead of retyping the plan. The story's `size` is only an estimate of the
work, and nothing in the build's six files reads it to decide a step. The prompt:

```markdown
<planning_context>
Sprint: {N}, story {story ID}
Mode: {standard | revision}
Goal: {what the story delivers}
Plan file: {the story's plan file, by its absolute path}
Task ceiling: {workflow.max_plan_tasks} tasks.
Byte ceiling: {workflow.max_plan_bytes} bytes across the files the plan's `files:` declares.
{the Build line: side by side, in the story's own worktree, what the host refuses there, and that only a task that truly must work outside it sets `main_tree: true`; or in the main tree, one story at a time}

Read before planning:
- {the story input, by its absolute path}
- The actual source files your tasks will touch
- ${CLAUDE_PLUGIN_ROOT}/cadence-core/references/plan-graph.md, once, for its task fields section only

The story input's `## Standing rules` bind the plan; an input with no such section has none.

Write the plan to the plan file with the Write tool, and write no other file. Return
only your marker and the plan's task count, never the plan. When the work needs a
file the story's `files` doesn't hold, plan it with that file and list it under
`Files to add:` with why, in your return after the marker. The plan's `files:` names
no other path outside the story's `files`, and a task's `Decisions` names spine
decisions from the story input.
</planning_context>
```

With `testing.scope` set, the prompt carries this block before the closing tag:

```text
<testing_policy>
A testing policy is active for this project. Read ${CLAUDE_PLUGIN_ROOT}/cadence-core/references/test-policy.md once and follow it.
</testing_policy>
```

**The launch.** Launch `Workflow` by its named entry `cadence:plan-wave`, or
`scriptPath` `${CLAUDE_PLUGIN_ROOT}/workflows/plan-wave.js`, with `args` as answered.
Keep the scratch directory and the story IDs as literals and end the turn. A refused
launch prints one line, no story is planned, and the run goes to step 12.

On the notice, route and report on each story's record read in one call, never on
the notice alone:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" sprint wave-state --id <N> --stories <the story IDs, comma separated>
```

A story whose `planned` is true is planned. Any other is handed back with the
notice's `reason`, or `not-reached` where the notice is cut short, and goes on in the
wave's order as the table says. The report names each story's advisory findings file
(`findings`), a plan over the byte ceiling (`bytes`), and each of the notice's
`warnings`. Then step 8c's end.

| `reason` | Where the story goes on |
|---|---|
| `planner-unusable` | An empty or unmarked return: the story isn't built and isn't held. Name it with what came back. |
| `too-big` | The hold below the table. |
| `files-to-add` | The files add below. |
| `over-ceiling` | Step 7's hold over the task ceiling, with the notice's `detail` as the numbers. |
| `brief-refused` | Step 8's second refusal: the story isn't built. |
| `checker-unusable` | Step 8a's empty or unmarked return. |
| `blocker-standing` | Step 8a's revision ended on `plan-revision.md`'s last ask, with the re-check's report as `detail`. |
| `review-gate` | Step 8b by hand, at the gate `detail` names. Then step 8c. |
| `edit-refused`, `size-refused`, `mark-refused`, `step-unusable` | The story isn't built, named with `detail`. |
| `not-reached` | Not planned this run; the next `/cad-next` plans it. |

**The hold.** `## PHASE TOO BIG`: hold the story with what the planner said as why, and it
isn't built. That reason is agent output, so it rides a file: write it with the
Write tool to `<the scratch directory>/<story>-why.txt` and run

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" story hold --id <story> --why-file <that file>
```

**Back into the workflow.** A story whose hand-back is settled so that its plan
goes on takes the prep again, by itself, from the step that follows, and a new launch
with that answer's `args`:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" sprint plan-prep --id <N> --main-root <the main tree's root> --out-dir <the scratch directory> --story <story> --from <write | review>
```

`--from write` puts the plan already in the story's plan file through steps 7 to 8c;
`--from review` takes it from step 8b. On `ok:false`, print `detail`, and the story
isn't planned this run.

**Files to add.** A return that lists `Files to add:` needs files the story's `files`
doesn't hold, and the build adds them without asking. The story isn't sent to the
sprint's review for that. Print one line naming the story and each added path with
its why. Write the story's whole `files` list, as `story show --id <story>` answers
it, with the new paths at its end, as the `files` field of one JSON object, to a
scratch file with the Write tool, and run
`story edit --id <story> --payload <that file>` before the plan is written. Then the
story goes back into the workflow `--from write`.

- **The edit answers `ok:false`.** The add is refused: print `detail` and `hint`, and
  take the hold above, with the paths, their why and the refusal as why.
- **The prep answers `not-in-wave`.** An added file is in the `files` of a story
  earlier in the sprint's order that is still in the wave, so the wave leaves this
  story out. It isn't planned this run and isn't held: name it with the added
  paths, and the next `/cad-next` whose wave holds it plans it from step 6. When
  this story is the earlier one, it stays in the wave and the other story leaves
  it; that story's plan, if marked, is kept and built in a later wave.
</step>

<step name="plan-write">
Step 7. The workflow's clerk runs `sprint plan-step --step write`, which makes the
three calls of steps 7 and 8. Write the plan the planner left in the story's plan file into the story's
record:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" story edit --id <story> --plan-file <the story's plan file>
```

The script is the plan's only writer, and the run writes no PLAN.md. The answer
names the fields that changed and carries no plan. On `ok:false` the story is handed
back as `edit-refused` and isn't built. Then its size:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" story size --id <story> --max-tasks <workflow.max_plan_tasks> --max-bytes <workflow.max_plan_bytes>
```

Over the task ceiling the story is handed back as `over-ceiling`, and this session
holds it with both numbers as why, so it isn't built:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" story hold --id <story> --why "<the plan's tasks against the ceiling>"
```

A held story stays `ready`, and the report says the sprint's review is where it
goes back to be split. A story is one plan, so nothing is dispatched again to
split it. Over the byte ceiling, the workflow names the figure in the story's `bytes`
and goes on.
</step>

<step name="plan-brief">
Step 8. Check the executor's brief, which composes nothing:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" story brief --id <story> --sprint <N> --role executor
```

On `ok:false`, the workflow has the plan fixed once: `--step revise` resolves the
planner with `--attempt 2` and writes its prompt, and the workflow dispatches the
planner once more as step 6 does, with `Mode: revision`, the same
plan file, which it edits in place, changing only what the issues name, and the refusal verbatim in a
`<checker_issues>` block. Write that plan as step 7 does, size it again and make
this call again. A second refusal means the story isn't built: it is handed back as
`brief-refused`. Every later write of the plan, after a warning's fold or a
revision in step 8a, makes this call again with the same one fix and the same
hand-back.
</step>

<step name="plan-check">
Step 8a. The plan checker runs for every story when `workflow.plan_check` is true,
and for none when it is false. It reads no field of the story. When it is false,
this step is skipped.

The workflow's clerk runs `sprint plan-step --step check`, which resolves the
checker, with the sprint file and the story's file, and writes its prompt; each
`warnings[]` entry comes back in the notice's `warnings`:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/route.mjs" resolve --role cad-plan-checker \
  --sprint <the sprint file> --story <the story's file>
```

The workflow dispatches the `agent_type` it returns,
the way `plan-checks.md`'s `check_gate` does, with the sprint where it names the phase and
the story where it names the plan. The prompt:

```markdown
<verification_context>
Sprint: {N}, story {story ID}
Goal: {what the story delivers}
Task ceiling: {workflow.max_plan_tasks} - the resolved value, for dimension 6.
Rung: {the `effort` the resolve above returned} - that value, never a rung named here.
{testing.scope set: Testing policy: active. Read ${CLAUDE_PLUGIN_ROOT}/cadence-core/references/test-policy.md once.}

Read:
- {the story's file, by its absolute path}: its `plan` field is the plan under review
- {the story input, by its absolute path}
</verification_context>
```

The workflow handles the return as `check_gate` does:

- `## VERIFICATION PASSED`: go on to step 8b.
- `## ISSUES FOUND` with only WARNINGs: the planner, resolved by `--step fold`, folds
  the worthwhile ones into the plan file, or notes why not in the notice's `warnings`,
  and the run goes on. No revision and no re-check for warnings alone.
- **Any BLOCKER:** one revision, and no more, as
  `${CLAUDE_PLUGIN_ROOT}/cadence-core/references/plan-revision.md` states it,
  with the story where it names the plan, and the sprint file and the story's file
  on each resolve where it names the phase and the plan. Before the revision, `--step revise` copies
  the plan file to `<the scratch directory>/<story>-plan-before.md` as `cp` would. The
  narrowed re-check, resolved by `--step recheck`, reads the plan's text before and after the revision,
  those two files by path, with the blocker list. The revision is the planner once
  more in `Mode: revision` as step 8 dispatches it. A BLOCKER the re-check still
  finds hands the story back as `blocker-standing`, and this session asks that
  reference's last ask with the report in `detail`: on proceed, the story goes back
  into the workflow `--from review`. If the user stops at that
  reference's last ask, the story isn't built.
- An empty or unmarked return, from the checker or the re-check, hands the story back
  as `checker-unusable`: say so, and ask whether to go on without the check
  or stop. On going on, the story goes back into the workflow `--from review`. On stop, the story isn't built.

**Every change to the plan** the checker causes, a warning's fold and a
revision's fixes alike, is made in the plan file and written through step 7's
`story edit` call, and followed by step 7's size call again with its hold for a
plan over the task ceiling, then step 8's brief call: a refusal has the planner
fix the plan once, and a second refusal hands the story back as `brief-refused`.
A held story isn't built. After a BLOCKER's revision the brief's fix waits for the
narrowed re-check, so the re-check reads the plan before and after that revision,
and comes before any hand-back, since `--from review` writes nothing and checks no
brief. No re-check follows the brief's fix, as none follows a fold; step 8b reviews
the plan as it then stands.
</step>

<step name="plan-review">
Step 8b. The plan review fires for every story as its gate resolves, after the
checker and before the story is built, and it reads no field of the story. The
workflow's clerk runs `sprint plan-step --step review`, which resolves the gate. At
`off` it fires nothing and makes step 8c's mark. At `advisory` with the reviewer set
`claude-subagent` alone, it writes the reviewer's prompt, with the findings path
`REVIEW-plan.md` in the story's records folder, and makes step 8c's mark, and the
workflow dispatches the reviewer without waiting on it. Any other gate, or an advisory set that names a cross-model provider, hands
the story back as `review-gate`, and this session fires the review by hand. Fire
the `plan` trigger as `references/review-triggers.md` states, a story's fire, with
the sprint and the story where it names the phase and the plan. Its artifact paths
are the story's file, whose `plan` field is the plan under review, and the story
input, and the payload names both and says how the story builds, from `worktree`
in `<the scratch directory>/<story>-build.json`: true is side by side in the story's
own worktree, false is the main tree, one story at a time.

The gate comes from the fire's own resolve, and a gate resolved `off` fires
nothing: say so in one line and go on to step 8c. The others act as
`references/triage-gate.md` and the gate file it names state them, with the story in
place of the plan file:

- **advisory:** fire, and the run goes on without waiting.
- **blocking:** fire and wait. On FAIL this session fixes the findings in the
  plan file, or the user overrides, as `references/triage-gate-blocking.md` states;
  the story isn't built before one of them.
- **adjudicated:** fire and wait, then triage the survivors and apply only what
  the user picked.

What the user picks, and what a blocking FAIL has fixed, is made in the plan file
and written through step 7's `story edit` call before the story is built, and
followed by step 7's size call again with its hold for a plan over the task
ceiling, then step 8's brief call: a refusal there means the story isn't built,
named with `detail`. Do not run the checker again afterward.

**When the fire records.** A blocking or adjudicated fire that held a `blocker` or
`high` survivor writes its adjudication record and receipts, and runs
`issue-filing unfixed`, only once each one is settled
(`references/review-triggers.md` step 5), and a fix made in the plan reaches git
only in `build.md` step 12's records commit, `docs: build sprint <N>`, which
stages the stories folder and with it the story's file. Step 8c sends the run
there, so the fire records at step 12, right after that commit and before step
13's report: each fixed survivor names that commit, `git rev-parse HEAD` read
just after it, as `fix_commit`. When step 12 makes no commit, with
`planning.commit_docs` false, each names the story's file, repo-relative, as
`fix_file`, as `references/triage-gate-adjudicated.md` states for a record git
doesn't track. A fire whose every such survivor was overridden, and a fire with
none, records at its settle, before step 8c. The record lands in the story's
records folder after step 12's commit, so the next run's records commit carries
it.
</step>

<step name="plan-done">
Step 8c. When the story isn't held, mark its plan checked and reviewed. The review
step marks it for the workflow; after a review this session fired by hand, write
`{"planned": true}` to a scratch file with the Write tool and run

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" story edit --id <story> --payload <file>
```

On `ok:false`, print `detail` and `hint`, and the story isn't built. Then the run
ends without building what it planned, so a host that clears on its own can clear
before the build: one at a time, it goes to step 12 before this story's step 9;
side by side, the workflow plans every story of the wave, and after the last one goes to step 12
before step 5a's moves. The plan is saved in the story's record, and the next
`/cad-next` builds it.
</step>
