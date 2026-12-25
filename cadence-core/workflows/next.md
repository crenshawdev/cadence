<purpose>
Takes the project's next step, which a script names, and only that one.
</purpose>

<process>

<step name="step">
```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" step
```

On `ok:false`, print `detail` and `hint` and end. Show each `warnings[]` entry once, on `ok:false` too. Go by the `step` it answers, never by
your own reading of the records.
</step>

<step name="act">
| `step` | What to do |
|---|---|
| `refinement` | Get onto the release's branch, as below. Then Read `${CLAUDE_PLUGIN_ROOT}/cadence-core/workflows/refine.md` and follow it. |
| `sprint-planning` | Get onto the release's branch, as below. Then Read `${CLAUDE_PLUGIN_ROOT}/cadence-core/workflows/sprint-planning.md` and follow it. |
| `build` | Read `${CLAUDE_PLUGIN_ROOT}/cadence-core/workflows/build.md` and follow it, with the answer's `sprint`. |
| `review` | Read `${CLAUDE_PLUGIN_ROOT}/cadence-core/workflows/review.md` and follow it, with the answer's `sprint`. |
| `retrospective` | Read `${CLAUDE_PLUGIN_ROOT}/cadence-core/workflows/retrospective.md` and follow it, with the answer's `sprint`. |
| `nothing` | Say that nothing is waiting. `/cad-agile` adds an epic, `/cad-backlog add` a single item, and `/cad-release` ships what was accepted. End. |

**The release's branch:** Read
`${CLAUDE_PLUGIN_ROOT}/cadence-core/references/release-branch.md` and do it. When that
switched branches, run the `step` call again, and if it names another step, take that one
instead.

When the conversation is compacted during a step, read that step's file again before going
on. The run ends after the one step.
</step>

</process>
