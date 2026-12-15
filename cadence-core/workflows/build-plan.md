# /cad-next build: planning

Part of `build.md`. Stories are planned by the plan-wave workflow: a planner writes the
plan, the script saves it and adds any file it names to the story, a checker tests it,
one revision closes what the checker stopped on, and the plan review runs as its gate
says. This session starts it and settles what it hands back. A run that plans a story
doesn't build it, so the conversation can be cleared in between.

Planning needs the `Workflow` tool. Without it, say so and go to `build.md`'s records
step.

<step name="plan">
```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" sprint plan-prep --id <N> --main-root <the main tree's root> --out-dir <the scratch folder>
```

When a wave is being built one at a time and the next story has no plan, add
`--story <story>`.

On `ok:false`, go to the records step. Show each `warnings[]` entry once, and print
`why` when `side_by_side` is false. Name each story in `left` with its reason. When
`plan` is empty, the first story of the wave is planned already: go to `build.md`'s
one-at-a-time step.

Launch `Workflow` with the named entry `cadence:plan-wave`, or `scriptPath`
`${CLAUDE_PLUGIN_ROOT}/workflows/plan-wave.js`, and `args` as answered. Keep the scratch
folder and the story IDs, and end the turn. When the launch is refused, say so and go to
the records step.

When the notice comes, read where each story stands, because the notice can be cut
short:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" sprint wave-state --id <N> --stories <the story IDs, comma separated>
```

A story with `planned: true` is finished. Any other was handed back: take each one, in
the wave's order, through the next step, with the reason in the notice, or
`not-reached`. Then go to the records step.

The report also takes from the notice, for each story: the files added (`added`), the
findings file (`findings`), a plan that reaches more bytes than the setting (`bytes`,
which is only reported), and `warnings`.
</step>

<step name="handed-back">
| `reason` | What to do |
|---|---|
| `too-big` | Hold it, with the planner's reason. |
| `over-ceiling` | Hold it, with the two numbers in `detail`. |
| `blocker-standing` | Read `${CLAUDE_PLUGIN_ROOT}/cadence-core/references/plan-revision.md` and ask its question. The report is in `detail_file`, or in `detail` when there is none. To build it anyway, send it back from `review`. |
| `checker-unusable` | The checker gave no usable answer. Say so, and ask whether to go on without the check or leave the story out. To go on, send it back from `review`. |
| `review-gate` | Fire the plan review here, as below. |
| `not-reached` | It wasn't planned. The next `/cad-next` plans it. |
| any other | It wasn't planned. Name it with `detail`. |

**Holding a story.** It goes to the sprint's review, where it can be split. Write the
reason to `<the scratch folder>/<story>-why.txt` with the Write tool:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" story hold --id <story> --why-file <that file>
```

Report it as held only when this answers `ok:true`. Otherwise print why it wasn't.

**Sending a story back into the workflow.** Run `sprint plan-prep` again with
`--story <story> --from review`, or `--from write` when the plan file was changed, and
launch with the `args` it answers. On `ok:false`, print `detail`: the reason says whether
the story left the wave, is planned already, or something else.
</step>

<step name="plan-review">
A gate that waits for an answer is fired in this session, once for each story. Read
`${CLAUDE_PLUGIN_ROOT}/cadence-core/references/review-triggers.md` and fire `plan` for
the story:

- What is reviewed: `<the scratch folder>/<story>-plan.md`.
- What it is checked against: `<the scratch folder>/<story>-story-input.md`.
- What the reviewer is told besides: how the story builds. `worktree` in
  `<the scratch folder>/<story>-build.json` is true for its own worktree beside other
  stories, and false for the main tree, one at a time.

The plan isn't built before the gate is settled. Make every fix in the plan file. Then
save the plan and test its size and its brief:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" sprint plan-step --id <N> --story <story> --out-dir <the scratch folder> --step write
```

On `ok:false` or `brief_ok: false`, the story isn't built: name it with `detail` or
`brief_detail`. With `over_tasks: true`, hold it. The checker doesn't run again.

When it passes, write `{"planned": true}` to a scratch file with the Write tool and mark
it:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" story edit --id <story> --payload <that file>
```

**Recording it.** With no finding fixed in the plan, record the review as soon as it
settles. A fix in the plan reaches git only with the run's records commit, so record
that one in `build.md`'s records step, right after the commit. Name the commit as each
fix's `fix_commit`. When no commit was made, name the story's file as `fix_file`.
</step>
