# cad-verify completion (cold branch)

A section of `verify.md`, the UAT verification run. It holds the `complete` step: the session verdict, the two status flips on a complete session, the docs commit and the report. The core's `complete` step Reads it and follows it.

<step name="complete">
Ask the seam for the session result:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/planning.mjs" uat status --phase <N>
```

`result: complete` means every item passed or was skipped with a reason;
anything else is `partial`. Record that verdict either way:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/planning.mjs" trace append --phase <N> --family outcome --event uat_verdict --detail "<complete or partial>"
```

On **complete**, this skill is the only writer of a persisted phase status
beyond `Pending`; row creation at `Pending` is `/cad-plan`'s. Two seam calls,
then one commit:

1. `node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/planning.mjs" phase-done --n <N>` - checks the phase's
   ROADMAP box and flips its traceability rows to Complete (Deferred rows
   exempt), reporting exactly what changed. Its `capture` field lists what
   `.planning/CAPTURE.md` still holds and gates nothing: print each `items[]`
   entry - section, line and text - and say these are items this phase did not
   resolve. Resolving one means REMOVING it, filed on the tracker or dropped,
   never annotating it or moving it to another heading. `capture.unread` means
   run `capture-check` for the reason.
2. `node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/planning.mjs" cursor set --phase <N> --status "phase complete"
   --next "<next phase's /cad-context, or /cad-milestone if this was the last
   - the audit gate precedes any ship>"`

On a **partial** session, do neither - the phase is not done.

If `planning.commit_docs` is true (`config.mjs get planning.commit_docs`),
commit UAT.md, `phases/<N>/records/FINDINGS.json` and
`phases/<N>/records/verifier-findings.json` if a deep pass wrote them, plus
whichever of STATE.md, ROADMAP.md, REQUIREMENTS.md and
`.planning/records/state.json` changed:
`docs: phase <N> UAT - {passed} passed, {failed} failed`.

Report tersely, as below. With `testing.scope` set, its first line is "CI-verified
at `<sha>`" when `uat status` returned `ci`, or else "complete locally, not
CI-verified" when `result` is `complete`, and a non-zero `counts.pending_ci` adds
a "Pending CI {n}" line after the Passed line.

```
UAT {complete|partial}: {position}
Passed {n}/{total} ({v} auto-verified, {m} model-executed) | Failed {n} | Skipped {n} | Blocked {n}
Reworked {n} (items that failed first pass, then were fixed)
{open failed items, one line each, if any}
```

Omit the Reworked line when the count is zero.

`{position}` is "Phase <N> of <M>: <phase name>", or with a plan field "Phase <N>
of <M>, plan <K> of <J>: <plan name>" (ending at "plan <K> of <J>" with no name).
On **complete** take it from the `cursor` of step 2's `cursor set` envelope. On
**partial** run
`node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/planning.mjs" status` once, right
before the report, and use its `total` and phase <N>'s `phases[]` entry (`name`,
and `plan` when present).

One suggestion max: the resume command if partial, the next phase if
complete. Either way, safe to `/clear` first: UAT.md and the STATE cursor
hold the result and the next command starts fresh.

Then mark the safe point, a no-op unless the session asked. Pass the suggestion
with its leading `/` swapped for `/cadence:`, so `/cad-context 4` goes as
`/cadence:cad-context 4`:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/clear-point.mjs" '/cadence:{the suggestion without its leading /}'
```
</step>
