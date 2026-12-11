# cad-plan planner dispatch (cold branch)

A section of `plan.md`, the phase plan run. It holds the planner's dispatch, `spawn_planner`, and the close of its bracket, `handle_return`. The core's `spawn_planner` step and its `inline_plan` step Read it, and the two run in this order.

<step name="spawn_planner">
Dispatch cad-planner. Resolve its model + agent file and write the dispatch
bracket in ONE call:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/route.mjs" resolve --role cad-planner \
  --attempt 1 --phase {N} \
  --bracket-read "<the phase input path>"
```

Dispatch the `agent_type` the resolve returns with its `model`; a `model` of
null sends no model parameter. This step needs nothing else from
`references/seam-spawn-agent.md`: open that file only when the resolve answers
`ok:false` or a warning says a retired routing key was ignored. Relay every `warnings[]` entry
the resolve returns to the user before dispatching, each distinct warning once
per workflow run (seam-spawn-agent.md's relay rule). `--bracket-read` is the read-set this site
causes the planner to read, one comma-separated value, never a repeated flag.
The resolve writes the dispatch event; handle_return writes the close. Then wait - do not read, edit, or plan anything else
while the subagent runs.

The planner reads one composed phase input in place of the four phase documents.

- **Compose.** Once per run, before the resolve above goes out, make this stretch's own scratch directory and print it: `D="$(mktemp -d "${TMPDIR:-/tmp}/cad-XXXXXX")" && case "$D" in (*[!A-Za-z0-9._/-]*) echo "scratch-unsafe: $D" >&2; exit 1;; esac && echo "scratch dir: $D"`. Never recall's directory. Keep the printed path as a literal, then run:

  ```
  node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/planning.mjs" brief --phase {N} --role phase --out-dir <the scratch directory>
  ```

  Keep the path the answer names as a literal too: `check_gate`, the `review` step and the revision re-dispatch name that same file and compose nothing more. The transcript gets the envelope, never the input. This session never opens the input, and reads the documents only where `load_phase` and an `--inline` `route` say.
- **Bracket.** Its `--bracket-read` value is `<the phase input path>`. In gaps mode it is that path plus `.planning/phases/{N}/UAT.md` and the existing PLAN* and SUMMARY* files.
- **Prompt.** The `Read before planning:` list names that file by its absolute path and keeps the gaps line and the source-files line. Gaps and revision modes reuse this prompt and so name the same file.
- **A refused or unreadable answer.** Print one line with what it names, and dispatch with the four document lines the prompt below lists. The bracket names those four.

Before assembling the prompt, recall prior-project memory when the effective
`memory.backend` read in `parse` is `builtin`; on `none`, issue no call. Batch
recall with the `route.mjs resolve` above in one message.

```
D="$(mktemp -d "${TMPDIR:-/tmp}/cad-plan-XXXXXX")" \
  && case "$D" in (*[!A-Za-z0-9._/-]*) echo "scratch-unsafe: $D holds a character a carried literal cannot survive" >&2; exit 1;; esac \
  && T="$$-$(date +%s)" && printf '%s' "$T" > "$D/run-token" \
  && node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/planning.mjs" recall "<key terms from the phase goal>" > "$D/surfaced.json" \
  && cat "$D/surfaced.json" \
  && echo "scratch dir: $D  run token: $T"
```

`surfaced.json` is the set `count_planned` and `count_committed` read. The query
is model-authored: NEVER re-run the search from re-typed terms at those steps.

Carry both printed values as literals at `count_planned` and `count_committed`
(`${CLAUDE_PLUGIN_ROOT}/cadence-core/references/conventions.md`'s carried-literal rule).

Parse its JSON line (`{ok, results:[{score, source, phase?, snippet}]}`) and
append a `<recalled_memory>` block at the END of the `<planning_context>` below,
one line per top result carrying the `snippet`, `source` file and `phase` (only
when present). These snippets ride the dispatch prompt, never the cad-planner
definition. On `none`, or empty results, omit the block.

Prompt:

```markdown
<planning_context>
Phase: {N} - {name}
Mode: {standard | gaps | revision}
Goal: {goal line from ROADMAP.md}
Requirements: {phase requirement IDs}
Plan shape (from CONTEXT, directive): {one plan | multiple plans | split - deferred slice | not specified}
Task ceiling: {workflow.max_plan_tasks} tasks per plan.
Byte ceiling: {workflow.max_plan_bytes} bytes across the files a plan's `files:` declares.

Read before planning:
- {the phase input path}
- {refused compose, instead:
  - .planning/ROADMAP.md (this phase's entry and its dependencies)
  - .planning/REQUIREMENTS.md
  - .planning/PROJECT.md
  - .planning/phases/{N}/CONTEXT.md (locked user decisions - if present)}
- {gaps mode: .planning/phases/{N}/UAT.md plus existing PLAN* and SUMMARY* files}
- The actual source files your tasks will touch

Write the plan files in .planning/phases/{N}/.

{gaps mode: write .planning/phases/{N}/{the plan filename plan-gaps.md step 3 resolved}.}

<recalled_memory>{one line per recalled result: snippet - source file, phase (when present); this block is present only under memory.backend builtin with non-empty results}</recalled_memory>
</planning_context>

(Never restate the return markers or report shape in the dispatch tail: they
are the agent's own definition.)
```

When `testing.scope` is set, the prompt carries the `<testing_policy>` block
below, directly before `<recalled_memory>`, or before `</planning_context>` when
that block is absent; unset, none of it. Gaps and revision modes reuse this
prompt and so carry the block. The CI-task sentence is added only when
`gate_found` is `false`.

```text
<testing_policy>
A testing policy is active for this project. Read ${CLAUDE_PLUGIN_ROOT}/cadence-core/references/test-policy.md once and follow it.
{gate_found false: No CI job enforces the policy yet, so this plan's first task builds or extends the CI jobs, including any required job no workflow defines yet, such as a packaging job, from the values `test-policy.md` says how to read.}
</testing_policy>
```

When `planning.code_map` read in `parse` is `true`, the prompt carries a code map block. Before assembling the prompt, make the scan once:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/planning.mjs" codemap scan
```

On a good answer, print one line with its `stale` and `unbuilt` counts and `/cad-map`: `Code map: {stale} stale, {unbuilt} unbuilt. /cad-map builds or refreshes it.` Then place the block below where `<testing_policy>` goes, and after it when both are present. On `ok:false`, or output that won't parse, print nothing about it, leave the block out and go on planning. This step starts nothing else: a refresh is `/cad-map`'s and the user's to type. Gaps and revision modes reuse this prompt and so carry the block, with no second scan. With the key not `true` the prompt carries none of it.

```text
<code_map>
A code map is available. Read ${CLAUDE_PLUGIN_ROOT}/cadence-core/references/code-map.md once and follow it.
</code_map>
```

The prompt carries a plan-graph block, placed after `<testing_policy>` and `<code_map>` when those are present. Gaps and revision modes reuse this prompt and so carry the block.

```text
<plan_graph>
Plans here can be run by a workflow. Read ${CLAUDE_PLUGIN_ROOT}/cadence-core/references/plan-graph.md once and follow it.
</plan_graph>
```

Revision mode: dispatch a fresh cad-planner, a new spawn per seam-spawn-agent.md,
with the checker's issues appended verbatim in a `<checker_issues>` block.
</step>

<step name="handle_return">
Close the bracket before anything else, per seam-spawn-agent.md's bracket rule.
On the empty-or-unmarked arm below, that return goes to a scratch file and rides
`--detail-file <path>`:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/planning.mjs" trace close --phase <N> --plan cad-planner --role cad-planner --agent-id <the id on the subagent return> --tokens <the token count on the subagent return> --turns <the tool-call count on the subagent return> --duration-ms <the wall clock on the subagent return>
```

- `## PLANNING COMPLETE` - confirm the listed files exist on disk, continue.
- `## PHASE TOO BIG` - rejoin at `too_big` in `plan.md`.
- Empty or unmarked return - if phases/<N>/PLAN*.md exists on disk, treat
  the files as authoritative and continue; otherwise report the failed
  spawn and stop.
</step>
