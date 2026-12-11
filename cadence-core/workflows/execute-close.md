# cad-execute closing steps (cold branch)

A section of `execute.md`, the phase run. It holds the four closing steps, `goal_check`, `summary`, `state` and `done`, which run once every plan of the dispatch set is reported done. The core's `goal_check` step Reads it, and the four run in this order.

<step name="goal_check">
Light, inline, no subagent. Read the phase goal and
`git log --oneline {PHASE_START}..HEAD`, then write one honest paragraph:
does the sum of these commits plausibly deliver the phase goal? Name
anything that looks missing. Every concrete claim in the paragraph carries
its evidence inline - a file:line or a command output, drawn from
`git log --oneline`, the returned digests, or a direct look (the report files
open at `summary`, not here) - never an unevidenced "X now works". This is an
assessment, not a gate - gaps become SUMMARY open items, not a fix loop.
</step>

<step name="summary">
Write `.planning/phases/<N>/SUMMARY.md` from
`${CLAUDE_PLUGIN_ROOT}/cadence-core/templates/SUMMARY.md`, aggregating the
executor reports - read each plan's `<plandir>/records/reports/plan-<k>.md` once, at
this step: what shipped, commits per task with hashes, deviations, open items,
and the goal-check paragraph. Do not commit yet - the cursor lands in the
same docs commit (state step).

A deviation that REFUTES a numbered context decision - it cites a D-NN and
shows that decision's claim false against ground truth - also corrects the
record it refuted: append ` [corrected by plan-<k> deviation: <the true fact,
one clause>]` to that decision's line in `.planning/phases/<N>/CONTEXT.md`. A
deviation that merely adjusts scope or adds work touches nothing here; only a
refuted D-NN does.

An open item lives in `.planning/phases/<N>/SUMMARY.md`'s `## Open items`,
written by this step, and NOWHERE else. Nothing is filed onward from here: no
ask, no forge call.

Then run
`node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/planning.mjs" debt-harvest --root .`
so a `CADENCE-DEBT` marker planted during the phase lands in the queue on the
phase that planted it. BEST EFFORT: it rewrites its own `## Debt markers`
section and touches nothing else, and a non-zero exit is reported in one line
and never blocks the summary.
</step>

<step name="state">
Update the cursor through the seam:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/planning.mjs" cursor set --phase <N> --status executed --next "/cad-verify <N>"
```

**When this run DEFERRED a fire**, write the resume pointer to a scratch file
and pass its PATH.

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/planning.mjs" cursor set --phase <N> --status executed --next-file <path>
```

The pointer names the queue and its count beside the next action
(`/cad-verify <N> - 2 deferred findings queued, triage before landing`). A file
and not the inline flag because caller-derived text rides a path at every seam
flag that carries it (`references/conventions.md`).
Keep `--status executed` exactly as it is.

If `planning.commit_docs` is true, commit SUMMARY.md, STATE.md,
`.planning/records/state.json`, every plan's `<plandir>/records/reports/`
DIRECTORY, `.planning/phases/<N>/CONTEXT.md` if summary annotated a corrected
decision, and `.planning/CAPTURE.md` only if its debt harvest reported
`written` - `docs(<N>): phase <N> summary` - staging exactly those paths.

Stage `.planning/phases/<N>/records/DEFERRED-*.json` alongside them, and stage it
whatever that key says.

The DIRECTORY, never one report by name, with the flagged diff
(`plan-<k>-risk.diff`) left out by PATHSPEC:
`git add <plandir>/records/reports/ ':(exclude)<plandir>/records/reports/*.diff'`. With the key
false the reports stay uncommitted exactly like SUMMARY.md; the worktree path
commits regardless. With the key true, a run that reaches this step leaves the
cursor committed.
</step>

<step name="done">
Open the report with "Phase N of M: <phase name>", from the `status` envelope
`locate` holds (its `total` and the phase entry's `name`). Then report tersely:
the goal-check verdict FIRST, then plans executed, commits (count and range),
deviations count, open items. One suggestion max: `/cad-verify <N>` - safe to
`/clear` first, since SUMMARY.md and the STATE cursor are on disk.

Then mark the safe point, a no-op unless the session asked:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/clear-point.mjs" '/cadence:cad-verify <N>'
```
</step>
