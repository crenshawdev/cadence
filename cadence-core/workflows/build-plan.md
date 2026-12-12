# /cad-next build: the plan section

A section of `build.md`, the agile path's build. It holds steps 6 to 8c, `plan`, `plan-write`, `plan-brief`, `plan-check`, `plan-review` and `plan-done`: planning, checking and reviewing one story before it is built. The step that sends the run here Reads it, and every call runs in the main tree on the sprint's branch.

<step name="plan">
Step 6. A story the wave answer lists with `planned: true` was planned, checked and
reviewed by an earlier run, and steps 6 to 8c are skipped for it: it goes on from
step 9, or side by side to step 5a's moves. Every other story starts here.

Compose the story's input into the scratch directory, and keep the path
the answer names:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" story brief --id <story> --sprint <N> --role story --out-dir <the scratch directory>
```

On `ok:false`, print `detail` and `hint`, and the story isn't built. The goal
line of the prompt below is `delivers` from this call:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" story show --id <story>
```

**The planner agent plans every story.** It writes the plan to the story's plan
file, `<the scratch directory>/<story>-plan.md`, and every later step names that
path instead of retyping the plan. The story's `size` is only an estimate of the
work, and nothing in the build's six files reads it to decide a step.

Resolve the planner, with the answer's `sprint_file` and the story's `file` from
the answer:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/route.mjs" resolve --role cad-planner --attempt 1 \
  --sprint <the sprint file> --story <the story's file>
```

Relay each `warnings[]` entry once for the run, and dispatch the `agent_type` it
returns as `references/seam-spawn-agent.md` states. The prompt:

```markdown
<planning_context>
Sprint: {N}, story {story ID}
Mode: {standard | revision}
Goal: {what the story delivers}
Plan file: {the story's plan file, by its absolute path}
Task ceiling: {workflow.max_plan_tasks} tasks.
Byte ceiling: {workflow.max_plan_bytes} bytes across the files the plan's `files:` declares.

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

- `## PLANNING COMPLETE`: step 7, after the files ask below when the return lists
  `Files to add:`.
- `## PHASE TOO BIG`: hold the story with what the planner said as why, and it
  isn't built. That reason is agent output, so it rides a file: write it with the
  Write tool to `<the scratch directory>/<story>-why.txt` and run

  ```
  node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" story hold --id <story> --why-file <that file>
  ```
- An empty or unmarked return: the story isn't built and isn't held. Name it with
  what came back.

**Files to add.** A return that lists `Files to add:` needs files the story's `files`
doesn't hold. The story isn't sent to the sprint's review for that. Print each path with its why and ask
once, through the ask-user seam (`references/seam-ask-user.md`), with no option
recommended:

- header: "Files"
- question: "The plan for {story} needs these files added to the story. Add them, or hold the story? Nothing is written until you answer."
- options:
  - "Add them - the story takes these files and its plan goes on"
  - "Hold the story - it isn't built, and the sprint's review is where its files are settled"

On "Add them", write the story's whole `files` list with the new paths at its end, as
the `files` field of one JSON object, to a scratch file with the Write tool, and run
`story edit --id <story> --payload <that file>` before the plan is written. On `ok:false`, print
`detail` and `hint`, and the story isn't built. Side by side, when an added file is in
the `files` of another story of this wave, this story leaves the wave once step 8c has
marked its plan, and the next run's wave call places it. On "Hold the story", take the
`## PHASE TOO BIG` arm above, with the files and that answer as why.
</step>

<step name="plan-write">
Step 7. Write the plan the planner left in the story's plan file into the story's
record:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" story edit --id <story> --plan-file <the story's plan file>
```

The script is the plan's only writer, and the run writes no PLAN.md. The answer
names the fields that changed and carries no plan. On `ok:false`, print `detail`
and `hint`, and the story isn't built. Then its size:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" story size --id <story> --max-tasks <workflow.max_plan_tasks> --max-bytes <workflow.max_plan_bytes>
```

Over the task ceiling, hold the story with both numbers as why, so it isn't built:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" story hold --id <story> --why "<the plan's tasks against the ceiling>"
```

A held story stays `ready`, and the report says the sprint's review is where it
goes back to be split. A story is one plan, so nothing is dispatched again to
split it. Over the byte ceiling, say the figure and go on.
</step>

<step name="plan-brief">
Step 8. Check the executor's brief, which composes nothing:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" story brief --id <story> --sprint <N> --role executor
```

On `ok:false`, say what it names, and have the plan fixed once: dispatch the
planner once more as step 6 does, with `--attempt 2`, `Mode: revision`, the same
plan file, which it edits in place, and the refusal verbatim in a
`<checker_issues>` block. Write that plan as step 7 does, size it again and make
this call again. A second refusal means the story isn't built.
</step>

<step name="plan-check">
Step 8a. The plan checker runs for every story when `workflow.plan_check` is true,
and for none when it is false. It reads no field of the story. When it is false,
this step is skipped.

Resolve the checker, with the sprint file and the story's file, and relay each
`warnings[]` entry once for the run:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/route.mjs" resolve --role cad-plan-checker \
  --sprint <the sprint file> --story <the story's file>
```

Dispatch the `agent_type` it returns as `references/seam-spawn-agent.md` states,
the way `plan.md`'s `check_gate` does, with the sprint where it names the phase and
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

Handle the return as `check_gate` does:

- `## VERIFICATION PASSED`: go on to step 8b.
- `## ISSUES FOUND` with only WARNINGs: fold the worthwhile ones into the plan file
  with the Edit tool, or note why not, and go on. No revision and no re-check for warnings alone.
- **Any BLOCKER:** one revision, and no more. Read
  `${CLAUDE_PLUGIN_ROOT}/cadence-core/references/plan-revision.md` and follow it
  with the story where it names the plan, and the sprint file and the story's file
  on each resolve where it names the phase and the plan. Before the revision, copy
  the plan file to `<the scratch directory>/<story>-plan-before.md` with `cp`. The
  narrowed re-check's artifact is the plan's text before and after the revision,
  those two files by path, with the blocker list. The revision is the planner once
  more in `Mode: revision` as step 8 dispatches it. If the user stops at that
  reference's last ask, the story isn't built.
- An empty or unmarked return: say so, and ask whether to go on without the check
  or stop. On stop, the story isn't built.

**Every change to the plan** the checker causes, a warning's fold and a
revision's fixes alike, is made in the plan file and written through step 7's
`story edit` call, and followed by step 7's size call again with its hold for a
plan over the task ceiling. A held story isn't built.
</step>

<step name="plan-review">
Step 8b. The plan review fires for every story as its gate resolves, after the
checker and before the story is built, and it reads no field of the story. Fire
the `plan` trigger as `references/review-triggers.md` states, a story's fire, with
the sprint and the story where it names the phase and the plan. Its artifact paths
are the story's file, whose `plan` field is the plan under review, and the story
input, and the payload names both.

The gate comes from the fire's own resolve, and a gate resolved `off` fires
nothing: say so in one line and go on to step 8c. The others act as `plan.md`'s
`review` step states them, with the story in place of the plan file:

- **advisory:** fire, and the run goes on without waiting.
- **blocking:** fire and wait. On FAIL the story isn't built until the findings
  are fixed or the user overrides.
- **adjudicated:** fire and wait, then triage the survivors as
  `references/triage-gate.md` states, and apply only what the user picked.

What the user picks, and what a blocking FAIL has fixed, is made in the plan file
and written through step 7's `story edit` call before the story is built, and
followed by step 7's size call again with its hold for a plan over the task
ceiling. A held story isn't built. Do not run the checker again afterward.
</step>

<step name="plan-done">
Step 8c. When the story isn't held, mark its plan checked and reviewed: write
`{"planned": true}` to a scratch file with the Write tool and run

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" story edit --id <story> --payload <file>
```

On `ok:false`, print `detail` and `hint`, and the story isn't built. Then the run
ends without building what it planned, so a host that clears on its own can clear
before the build: one at a time, it goes to step 12 before this story's step 9;
side by side, it plans the next story, and after the last one goes to step 12
before step 5a's moves. The plan is saved in the story's record, and the next
`/cad-next` builds it.
</step>
