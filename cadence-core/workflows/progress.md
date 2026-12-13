<purpose>
Answer "where am I and what's next" from the filesystem and git: report,
reconcile the cursor, and route to the skill that does the next piece of work.
</purpose>

<process>

<step name="derive">
Parse `$ARGUMENTS` for `--stats`.

Run the planning seam:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/planning.mjs" status
```

Its one JSON line carries everything this workflow reads. Its derivation is
authoritative: never trust the STATE.md cursor over it, and never re-derive by
hand what `status` already returned.

- `phases[]` - each phase's derived status: **unplanned** (no PLAN) ->
  **planned** (PLAN, no SUMMARY) -> **executed** (SUMMARY, UAT not fully
  passed) -> **complete**, with UAT counts where a checklist exists. Its `plan` (`k`, `j`, `name?`)
  is the derived next plan, present only while one is unfinished.
- `current` - the lowest non-complete phase (null when all are complete).
- `cycle` - present and `"none"` ONLY when the phase list is a derived closed
  milestone (the window between a close and the next cycle). There, `current`
  is null because no cycle is OPEN, not because every phase is complete - do
  not conflate the two. Grammar:
  `${CLAUDE_PLUGIN_ROOT}/cadence-core/references/roadmap-phases.md`.
- `cursor` - the parsed STATE.md hint, with `agrees` already computed.
  When its status is `paused`, its `next` is the resume pointer /cad-pause
  wrote - the one-line "where I was".
- `drift[]` - contradictions, by kind: `cursor`, `roadmap-box`, `req-status`,
  `phase-dir` (a `phases/<N>/` dir surviving a milestone close),
  `phase-dir-grammar` (a `phases/` entry outside the directory grammar),
  `phase-dir-collision` (two LEGAL names parsing to one number, `1.1`/`1.10`),
  `plan-report` (a report says `PLAN COMPLETE` and the state has that plan
  unfinished).
- `deferred` - the unadjudicated review queue: `members[]` (each with `phase`,
  `trigger`, `discriminator`, `round`, `path` and its own `findings` count),
  the total `findings`, and `unreadable[]`. ALWAYS present, unlike `cycle` and
  `drift`: an absent key means a seam that predates the queue, never "nothing
  is deferred". The count this workflow reports comes from HERE and never from
  the cursor's `Next:` text.
- `outstanding` - the plans a phase still has to DISPATCH: one `{phase, plans}`
  entry per phase with work left, a `/cad-plan --gaps` plan written after the
  SUMMARY included. ALWAYS present, the same rule `deferred` carries: an absent
  key means a seam that predates the field, never "nothing is outstanding".

On `ok:false` with `invalid-state` and a hint naming `state-rebuild`, go to
the reconcile step's first arm. On any other `ok:false`, relay `reason`/`hint`
(e.g. `no-planning-dir` -> "No Cadence project here. /cad-new-project starts
one from a blank page; /cad-adopt starts one from a repo that already has code
and history.") and stop.

On `--stats`, branch straight to the stats step now and do NOT walk reconcile:
`--stats` must write nothing. Otherwise (the normal path) batch a `git log --oneline -8` for
the report's Recent line in the SAME message as `status`.
</step>

<step name="reconcile">
- `invalid-state` naming `state-rebuild`: the state file does not parse. Run

  ```
  node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/planning.mjs" state-rebuild
  ```

  then `status` again and go on with that answer. Never repair the file by
  hand. A refused rebuild: relay its `reason`/`hint` and stop.
- Drift kind `cursor`, or no `cursor` in the answer (no STATE.md, or a
  rebuilt state that had none to keep): rewrite the cursor to the
  derivation through the seam - only through `cursor set`, never by hand:

  ```
  node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/planning.mjs" cursor set \
    --phase <current> --status <derived> --next-file <path>
  ```

  The routed action comes from the table below, and on a `paused` row that is
  the user's own pause note carried forward - so write it to a scratch file and
  pass the PATH (caller-derived text - references/conventions.md).
  Status mapping: unplanned -> `ready to plan`, planned -> `planned`,
  executed -> `executed`; all complete -> `phase complete` (with `--phase`
  = the last phase). A `paused` cursor always agrees - leave it.
- Closed milestone (`cycle` is `none`) with cursor drift: rewrite it with
  `cursor set`, as `--phase 1 --status "ready to plan" --next "/cad-phase add"`,
  no `--name`/`--total`; the cursor then reads as no cycle open.
- Drift kind `plan-report`: run
  `planning.mjs replay-check --phase <N>` for the phase the entry names, which
  folds the finished report into the state, then `status` again. Write no file
  by hand.
- Drift kind `phase-dir`: the prune was interrupted - route to
  `/cad-milestone` to finish it, NOT to `/cad-verify {N}`.
- Drift kinds `phase-dir-grammar` / `phase-dir-collision`: name the entries
  in the report. Renaming a directory is the user's call, never made here.
- Drift kind `roadmap-box` ("state says X, derived Y"), by direction:
  - X lags Y and neither is `complete` (the artifacts are ahead): run
    `planning.mjs replay-check --phase <N>` for the phase the entry names, then
    `status` again, as the `plan-report` arm does. Write no file by hand.
  - `complete` on either side, or X ahead of Y: do NOT edit ROADMAP here.
    Note the drift in the report ("ROADMAP shows phase N open but it is complete")
    and route to `/cad-verify N` to repair it.
- Drift kind `req-status`: do NOT edit REQUIREMENTS here. Note the drift
  in the report and route to `/cad-verify N` to repair it.
</step>

<step name="stats">
(`--stats` only.) Print a summary derived on demand, then stop - no routing,
nothing stored:

- Phases: {complete}/{total} from the status output, one line per phase
- Commits: total on this branch; per-phase counts where the commit message
  scope or touched paths identify a phase (approximate by design)
- Timeline: first commit date, latest commit date, days elapsed
</step>

<step name="report">
Compact status, no banners:

```
# {project} - {position}

{one line per phase: number, name, status}

Recent: {2-3 recent commit subjects}
Paused: {the cursor's Next line}   (only when Status is paused)
Deferred: {deferred.findings} finding(s) across {deferred.members.length} queued fire(s)
```

`{position}` is read off phase N's `phases[]` entry in the `status` envelope,
never the cursor's `Plan:` line (a cursor line naming another plan is not drift
and is no reason to rewrite the cursor): "Phase {N} of {total}, plan {k} of {j}:
{plan name}" when the entry has `plan` (ending at "plan {k} of {j}" with no
`name`), else "Phase {N} of {total}: {name}".

One read serves the report and the route:
`config.mjs get testing.scope workflow.skip_discuss`. Under an accepted testing
policy (`testing.scope` set), a phase line whose status is complete adds its CI state,
read once per such phase off the `ci` field of
`node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/planning.mjs" uat status --phase <N>`:
"CI-verified at `<sha>`" when `ci` is present, and "complete locally, not
CI-verified" otherwise. A phase is never called CI-verified without a recorded
`ci`. With `testing.scope` unset, no line adds anything and that call is not made.

The `Deferred:` line prints only when `deferred.findings` is non-zero or
`deferred.unreadable` is non-empty, and both figures are read off the `status`
envelope's `deferred` block - never counted by hand and never taken off the
cursor's `Next:` text, even when that text names the queue.

When `cycle` is `none`, the header is `# {project} - milestone closed - no
active cycle` and there is no phase list to print.
</step>

<step name="route">
Pick the next step from the status output, first match wins, one suggestion
only:

| Condition | Next step |
|---|---|
| Paused cursor pointing at the current phase | resume at the cursor's next action |
| Lowest **planned** phase | /cad-execute {N} |
| Lowest **executed** phase `outstanding` names | /cad-execute {N} |
| Lowest **executed** phase | /cad-verify {N} |
| `current` is **unplanned** | /cad-context {N}, or /cad-plan {N} when the report's read of `workflow.skip_discuss` is true |
| `deferred.findings` non-zero, or `deferred.unreadable` non-empty | triage the queue (`${CLAUDE_PLUGIN_ROOT}/cadence-core/references/triage-gate.md`, the `deferred` arm) - never /cad-land |
| Drift kind `phase-dir` (interrupted prune) | /cad-milestone |
| `cycle` is `none` (milestone closed) | /cad-phase add |
| `current` is null (all complete) | /cad-milestone |

The planned and executed rows scan ALL phases lowest-first, not just the
cursor's phase. A pause note pointing at a different phase than the derivation
is shown as context but does not route.

An executed phase with nothing outstanding still routes to /cad-verify {N}. Read
the outstanding set off the one `status` answer - do NOT spawn a `replay-check`
per phase for it.

The `deferred` row's next step is not a skill: the ask-user offer below reads
"triage the queue" and this workflow invokes nothing.

Offer the suggestion through the ask-user seam (references/seam-ask-user.md):
1. Continue now - invoke the suggested skill
2. Stop here - report only
</step>

<step name="handoff">
If the user chose to continue, invoke the suggested skill and end this
workflow. cad-progress never does the work itself.
</step>

</process>

<guardrails>
- Report and route only - never plan, execute, verify, or fix anything here.
- Never invoke a spine skill without the user accepting the offer.
- Store no analytics or progress artifacts.
</guardrails>
