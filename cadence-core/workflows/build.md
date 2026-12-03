<purpose>
The agile path's build, the body of `/cad-next`'s `build` arm. It is handed the
sprint number the `step` call answered, written N below. The run switches to the
sprint's branch, asks the script for the wave and moves a planned sprint to
building. Every call runs in the main tree on the sprint's branch, and a script
makes every write.
</purpose>

<process>

<step name="branch">
Step 1. One call:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" sprint branch --id <N>
```

On `ok:false`, print `detail` and `hint`, one line each, and end, having written
nothing. Switch only when the answer's `on_branch` is false: run
`git switch '<branch>'` with the answer's `branch` single-quoted, and if git
refuses, print what git said and end.

A run started from the release branch after the sprint's first build gets the
sprint's own branch from this call like any other, with `on_branch` false, so the
switch follows and the run goes on from that branch's records. Nothing else tells
the cases apart, and this file never deletes or renames a branch.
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
  wave leaves it out. When every story left is held or builds on a held one
  (`held_on`), also say that `/cad-next` keeps answering the build step for this
  sprint until the sprint's review is built.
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
</step>

<step name="scratch">
Step 5. Once, before the first story, make the run's scratch directory and keep
the printed path as a literal, because each Bash call starts with `$D` empty:

```
D="$(mktemp -d "${TMPDIR:-/tmp}/cad-XXXXXX")" && case "$D" in (*[!A-Za-z0-9._/-]*) echo "scratch-unsafe: $D" >&2; exit 1;; esac && echo "scratch dir: $D"
```

Then the settings, in one call:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/config.mjs" get workflow.max_plan_tasks workflow.max_plan_bytes testing.scope
```

Steps 6 to 8 run for one story of the answer's `stories` at a time, in the
answer's order, each story planned just before it is built and never the whole
sprint up front. A story already `in-progress` has its plan and goes on at the
build; one in `review` is left alone and named in the report. A story that isn't
built keeps its status, and the report names it.
</step>

<step name="plan">
Step 6. Compose the story's input into the scratch directory, and keep the path
the answer names. This session never opens it:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" story brief --id <story> --sprint <N> --role story --out-dir <the scratch directory>
```

On `ok:false`, print `detail` and `hint`, and the story isn't built. The goal
line of the prompt below is `delivers` from this call:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" story show --id <story>
```

Resolve and bracket the planner, with the answer's `sprint_file` and the story's
`file` from the answer:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/route.mjs" resolve --role cad-planner --attempt 1 \
  --sprint <the sprint file> --story <the story's file> \
  --bracket-read "<the story input path>"
```

Relay each `warnings[]` entry once for the run, and dispatch the `agent_type` it
returns as `references/seam-spawn-agent.md` states. The prompt:

```markdown
<planning_context>
Sprint: {N}, story {story ID}
Mode: {standard | revision}
Goal: {what the story delivers}
Task ceiling: {workflow.max_plan_tasks} tasks.
Byte ceiling: {workflow.max_plan_bytes} bytes across the files the plan's `files:` declares.

Read before planning:
- {the story input, by its absolute path}
- The actual source files your tasks will touch
- ${CLAUDE_PLUGIN_ROOT}/cadence-core/references/plan-graph.md, once, for its task fields section only

Return the plan and write no file. The plan's `files:` names no path outside the
story's `files`, and a task's `Decisions` names spine decisions from the story input.
</planning_context>
```

With `testing.scope` set, the prompt carries this block before the closing tag:

```text
<testing_policy>
A testing policy is active for this project. Read ${CLAUDE_PLUGIN_ROOT}/cadence-core/references/test-policy.md once and follow it.
</testing_policy>
```

Close the planner's bracket before anything else, with the story's two flags and
the return's figures. An unmarked return goes to a scratch file and rides
`--detail-file`:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/planning.mjs" trace close --sprint <the sprint file> --story <the story's file> --role cad-planner --agent-id <the id on the subagent return> --tokens <the token count on the subagent return> --turns <the tool-call count on the subagent return> --duration-ms <the wall clock on the subagent return>
```

- `## PLANNING COMPLETE`: step 7.
- `## PHASE TOO BIG`: hold the story with what the planner said as why (step 7's
  hold call), and it isn't built.
- An empty or unmarked return: the story isn't built and isn't held. Name it with
  what came back.
</step>

<step name="plan-write">
Step 7. Write the plan as returned, without its marker lines, to a scratch file
with the Write tool as the `plan` field of one JSON object, and run:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" story edit --id <story> --payload <file>
```

The script is the plan's only writer, and the run writes no PLAN.md. On
`ok:false`, print `detail` and `hint`, and the story isn't built. Then its size:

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
Step 8. Compose the executor's brief into the scratch directory, and keep the path
the answer names:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" story brief --id <story> --sprint <N> --role executor --out-dir <the scratch directory>
```

On `ok:false`, say what it names and dispatch the planner once more as step 6
does, with `--attempt 2`, `Mode: revision` and the refusal verbatim in a
`<checker_issues>` block. Write that plan as step 7 does, size it again and make
this call again. A second refusal means the story isn't built.
</step>

<step name="report">
Step 9. At the run's end, name each story the wave listed that isn't built: its
ID, its status, and why. A held story is named as held, with the sprint's review as
where it goes back to be split. The run ends here and starts no other step.
</step>

</process>
