<purpose>
The agile path's next step: one read-only call names it, and the run acts on
that answer. Only refinement is built so far.
</purpose>

<process>

<step name="step">
One call, which writes nothing:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" step
```

On `ok:false`, print `detail` and `hint`, one line each, and end, having asked
nothing.
</step>

<step name="act">
Act on the answer's `step`, never on your own reading of the records:

- `refinement`: Read `${CLAUDE_PLUGIN_ROOT}/cadence-core/workflows/refine.md`
  and follow it.
- `sprint-planning`, `build`, `review` or `retrospective`: name the step, with
  the answer's `sprint` number for the last three, say it isn't built yet, and
  end with nothing written.
- `nothing`: say nothing is waiting, name `/cad-agile` and `/cad-capture`, and end.

The run ends after the one step it took and starts no other.
</step>

</process>
