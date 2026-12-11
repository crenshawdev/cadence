<purpose>
The user tests, Claude records. Plain-text answers.

All checklist persistence goes through the planning seam's `uat` subcommands
- the model extracts and words items and infers results; the seam owns the
file and its invariants (first_pass set once, verifier never overwrites a
user result, counts recomputed every write).

`--sweep` folds the cross-phase audit in (cold branch: verify-sweep.md).
`--deep` adds a goal-backward codebase pass (cold branch: verify-deep.md).

Each step's reasons and rejected designs live in `docs/rationale/verify.md`:
read it before editing this file.
</purpose>

<process>

<step name="parse">
Parse `$ARGUMENTS`: optional phase number, `--sweep`, `--deep`.

- `--sweep` -> Read `${CLAUDE_PLUGIN_ROOT}/cadence-core/workflows/verify-sweep.md`
  and follow it (it returns here on resume).
- Phase number given -> that phase.
- Neither -> `planning.mjs cursor get` for the current phase. No cursor and
  no argument: ask which phase to verify (ask-user seam).

  - header: "Phase"
  - question: "Which phase do you want to verify?"
  - options: none, you type the phase number
</step>

<step name="build_or_resume">
Read `testing.scope` once:
`node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/config.mjs" get testing.scope`. Set
means a testing policy is active, and `walk` and `complete` use this value. Unset
means no policy was accepted, and every policy sentence in this file is skipped.

Check the checklist state:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/planning.mjs" uat status --phase <N>
```

**If it exists** (`ok:true`): announce progress from `counts`
("{tested}/{total} tested, {failed} failed so far"). Then refresh: extract
the acceptance criteria (sources below), and pipe any criterion not already
covered as a new item:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/planning.mjs" uat refresh --phase <N>
   stdin: [{"name":"...","expected":"...","criterion":"AC3"}]
```

Refresh appends only new names; an item whose source criterion no longer
exists stays in place (tell the user so they can skip it deliberately). Continue to `deep_check`.

**If it does not exist** (`no-uat`): extract the items from the phase's
acceptance criteria, in this source order:

1. `.planning/phases/<N>/CONTEXT.md` acceptance criteria, if present.
2. Else: each verification in `.planning/phases/<N>/PLAN.md` (the per-task
   "running X shows Y" lines) plus the phase's success criteria from
   `.planning/ROADMAP.md`.

Also read `SUMMARY.md` if present for user-observable deliverables the
criteria miss - each becomes an item too. Read the applicable source docs in
ONE batch - CONTEXT.md + SUMMARY.md, or the PLAN.md + ROADMAP.md + SUMMARY.md
fallback - not both branches.

Item rules (the model's judgment, before the seam call):
- One item per observable behavior: name + expected (what the user should
  SEE, specific and falsifiable). Skip internal criteria (refactors, type
  changes) - execution already covered those.
- **Carry the criterion id.** An item built from a CONTEXT criterion sends
  `"criterion":"AC<N>"` - the id at the head of the bullet it came from. This
  is the ONLY place the link is created: the wording is yours, so nothing
  downstream can recover which criterion an item came from by comparing
  strings. `/cad-audit` FAILs on a criterion no item names
  (`references/acceptance-criteria.md`).
- An item built from any other source carries `"origin"` instead of
  `criterion`: the cold-start smoke item below sends `"origin":"smoke"`, and
  an item from the PLAN+ROADMAP fallback branch or a SUMMARY-derived
  deliverable sends neither field - `/cad-audit` reports it as untraced
  without moving the verdict.
- A CONTEXT whose criteria carry no `AC<N>` ids yields no `criterion` values
  at all. Those items report as `untraced`, which is additive.
- Deduplicate: a PLAN verification restating a ROADMAP criterion is one
  item, worded as the ROADMAP criterion (the contract).
- A criterion tagged `(human-verify: needs <tool/service>)` in CONTEXT keeps
  that suffix in its item's `expected`.
- Cold-start smoke test: if the phase touched server/service entry
  points, database/migration/seed files, or startup/container config,
  PREPEND an item: "Stop everything, clear ephemeral state, start from
  scratch - boots clean, migrations/seeds complete, one primary query
  returns real data." Fresh-start bugs pass against warm state and break
  in production.
  With a policy active, this item instead names the required job from
  `testing.required_jobs` that starts the service from clean state, as
  `(ci: <required job>)`, separate from the packaging job
  (`references/test-policy.md`).

Then create the checklist in one call:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/planning.mjs" uat init --phase <N>
   stdin: [{"name":"...","expected":"...","criterion":"AC1"}, ...]
```

Continue to `deep_check`.
</step>

<step name="deep_check">
Run the goal-backward cad-verifier pass when `--deep` was passed or the user
asks for it. `workflow.verifier: false` (`config.mjs get workflow.verifier`)
always skips it. Otherwise run it when this is the FIRST UAT session for the
phase AND the resolve says to:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/route.mjs" resolve --role cad-verifier --phase <N>
```

Relay every `warnings[]` entry that resolve returns to the user before running
the pass, each distinct warning once per run
(`references/seam-spawn-agent.md`).

`verify` on that line is `on` or `off`: `on` exactly when the plan-time risk
floor raised - the phase's plans declare a file touching an answered risk
surface, or a declared scope could not be read. No config key sets it directly.

When `verify` is `off`, say so in one line - "no risk surface in this phase's
plans, so the deep verify pass is off; run `/cad-verify --deep` to force it" -
rather than skipping silently.

To run it: Read `${CLAUDE_PLUGIN_ROOT}/cadence-core/workflows/verify-deep.md`
and follow it. Otherwise skip to `walk`.
</step>

<step name="walk">
Read
`${CLAUDE_PLUGIN_ROOT}/cadence-core/workflows/verify-walk.md` (one
consult site - this step) and follow it.
A run whose `verify-deep.md` `dispatch` already Read it on this run follows it without reading it again.
</step>

<step name="route_failures">
Read
`${CLAUDE_PLUGIN_ROOT}/cadence-core/workflows/verify-failures.md` (one
consult site - this step) and follow it.
</step>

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

</process>

<guardrails>
- A pass comes from the user's own answer, cited cad-verifier evidence, or a
  walk-executed check whose command and output are cited on the item
  (`source: model`) - never from assuming a criterion holds because the code
  "should" work.
</guardrails>
