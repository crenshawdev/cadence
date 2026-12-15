<purpose>
Read the phase goal (plus CONTEXT.md if /cad-context ran) -> spawn cad-planner
-> optional cad-plan-checker gate -> fire the `plan` review trigger -> commit
docs, all inside the plan-phase workflow. Research is /cad-context's job; second
opinions belong to the review subsystem.
</purpose>

<process>

<step name="parse">
Parse `$ARGUMENTS`:

- `[phase]` - phase number. If omitted, run
  `node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/planning.mjs" status` and
  take `current`; if the current phase is already planned, its `phases[]`
  entries show which phases still need plans - ask (ask-user seam):

  - header: "Phase"
  - question: "Which phase do you want to plan?"
  - options:
    - "Phase {N}: {phase name}" - one option for each phase the status read shows without a plan, up to four. When more qualify, name every phase left out in the last option's description and say its number can be typed under Other

  Anything else the person types is taken as a phase number.

  Instead of that ask, an `ok:true` carrying `cycle: "none"` with an empty `phases[]` is a derived
  closed milestone, not a planning target: stop with "The milestone is
  closed - no active cycle. /cad-phase add opens the next one."
- `--skip-check` - skip the plan-checker gate even when workflow.plan_check
  is true.
- `--inline` - retired in 5.1.0: cad-planner writes every plan. Print "--inline
  is retired: cad-planner writes every plan now." and go on as without it.
- `--gaps` - Read `${CLAUDE_PLUGIN_ROOT}/cadence-core/workflows/plan-gaps.md`
  and follow it (it rejoins at prep).
</step>

<step name="prep">
**Every plan goes through the plan-phase workflow.** It runs the planner, the
checks on the written plan, the checker with its one revision, the plan review,
the seed, the cursor and the commit through Cadence's own commands, and this
session runs a step of it only for a hand-back. Without the `Workflow` tool in
this session no phase is planned: say that planning needs it, and stop.

Make the run's scratch directory and prep the phase in one call:

```
D="$(mktemp -d "${TMPDIR:-/tmp}/cad-plan-XXXXXX")" && case "$D" in (*[!A-Za-z0-9._/-]*) echo "scratch-unsafe: $D" >&2; exit 1;; esac && echo "scratch dir: $D" && node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/planning.mjs" plan-prep --phase {N} --out-dir "$D"
```

Keep the printed directory as a literal. Add `--skip-check` when it was passed,
and `--gaps-file <file>` in a `--gaps` run (plan-gaps.md step 4). The call reads
the config, runs `test-policy check` when `testing.scope` is set, sizes the
phase (`plan-size --max-reqs 12`, a fixed rail, not a config key), composes the
phase input (`brief --role phase`), recalls prior-project memory from the phase's
name and goal into `<the scratch directory>/surfaced.json` when `memory.backend`
is `builtin`, scans the code map when `planning.code_map` is `true`, resolves the
planner with `--attempt 1` and writes its prompt as `plan-spawn.md` states it.
This session never opens the input or the prompt.

On `ok:false`, print `detail` and `hint` and stop: `no-phase` is "Phase {N} is
not in ROADMAP.md." Relay each `warnings[]` entry once. With `codemap`, print
`Code map: {stale} stale, {unbuilt} unbuilt. /cad-map builds or refreshes it.`
Then, before the launch, settle what the answer names, in this order:

- `too_big` (the requirement count and its ceiling): go to `too_big`.
- `plans_exist` (the phase's plan files; a `--gaps` run never has it): ask
  (ask-user seam). Never overwrite silently.

  - header: "Plans exist"
  - question: "Phase {N} already has plan files. Do you want to plan it again from scratch?"
  - options: "Plan again - the new plans replace the existing plan files" / "Stop - leave the existing plans as they are"

  On "Stop", abort.
- `guard` (a commit here needs the user's word): references/git-guard.md
  rail 1's ask for its `kind`, asked now so the run commits without stopping.
  On a new branch, make it and launch; on "Commit here anyway", launch with
  `commit_here` set to `true` in `args`; on "Stop", launch with `commit` set to
  `false`, so the plans are written and nothing is committed. A `kind` of
  `refuse` asks nothing: say so in one line, and the run commits nothing.
</step>

<step name="too_big">
Reached from prep's `too_big` or a `too-big` hand-back (a `## PHASE TOO BIG`
return).

A hand-back whose reason opens with `Missing information` or `Needs` is not a
size problem: print the planner's reason as it gave it, say what the user has
to supply or build first, and stop without the question below.

Otherwise, state the measurement first, in one line - the requirement count and the
ceiling, or the planner's own reason - then ask (ask-user seam) with these
three options, the first marked `(recommended)`:

- header: "Too big"
- question: "This phase is bigger than one plan should carry. How do you want to handle it?"
- options:
  1. "Split into plans (recommended) - the work is divided into several plans inside this phase. Plans that touch the same files run in order. The phase keeps one goal, one verification and one landing."
  2. "Split into phases - use this when the phase holds more than one deliverable. Planning stops here. You add the new phases, then plan each one. Phases that don't depend on each other can run side by side, and each is checked and landed on its own."
  3. "Plan it all anyway - the planner writes plans for the full scope. The result may be over the size limit, and Cadence says so instead of letting it pass quietly."

What each option does:

1. Prep again with `--too-big split` and launch: the planner writes `PLAN-1.md`,
   `PLAN-2.md`, ... each within the task ceiling.
2. Stop; the user runs `/cad-phase add`, then `/cad-plan` per phase.
   Independent phases can run concurrently (`parallelization.max_concurrent_agents`).
3. Prep again with `--too-big all` and launch; the run reports the overrun.

A prep with `--too-big` asks nothing again: it keeps the answers the first one
settled, `commit_here` and `commit` included.

Do NOT claim option 1 is unavailable because plans share files: `plan-overlap`
reports a shared path as sequential plans and never refuses the split.

This is a consult dead-end: before that ask, run offer_consult per
references/consult.md with the split problem as the situation.
</step>

<step name="launch">
Launch `Workflow` by its named entry `cadence:plan-phase`, or `scriptPath`
`${CLAUDE_PLUGIN_ROOT}/workflows/plan-phase.js`, with `args` as prep answered
them and the asks above settled. End the turn. A refused launch prints one line
and nothing is planned.

The workflow runs, through `planning.mjs plan-step`, what `plan-spawn.md`,
`plan-checks.md`, `plan-review.md` and `references/plan-revision.md` state: the
planner, `check_size`, `check_brief` and `check_census` with their one
re-dispatch each, `count_planned`, the checker, where WARNINGs alone are folded by
the planner and a BLOCKER gets one revision and a narrowed re-check, the review
fire up to a gate that waits on nobody, then `commit` with the read-back
count's second point.

The notice is the phase's state. `planned` goes to `done`. Anything else is
handed back with its `reason` and `detail`, and this session goes on where the
table says:

| `reason` | Where this session goes on |
|---|---|
| `too-big` | `too_big`, with the planner's reason as the measurement. |
| `planner-unusable` | An empty or unmarked return with no plan file on disk: report the failed spawn with what came back, and stop. |
| `census-refused` | `check_size` below: `plan-checks.md`'s `check_census` by hand, then a launch with `args.from` set to `checks`. |
| `checker-unusable` | `check_size` below: `check_gate`'s "No check" ask. On going on, a launch with `args.from` set to `review`. |
| `blocker-standing` | `check_size` below: `plan-revision.md` step 3's ask, with `detail` as the remaining blockers. On proceed, a launch with `args.from` set to `review`. |
| `review-gate` | `review` below, at the gate `detail` names, then `commit`. |
| `step-unusable` | A step refused or printed nothing readable: print `detail`, and stop. |
| `not-reached` | The run ended before the phase was settled: say so, and `/cad-plan {N}` plans it again. |

A launch after a hand-back keeps the same `args` and scratch directory, with only
`from` changed, and runs no planner again.
</step>

<step name="check_size">
Reached only from a `census-refused`, `checker-unusable` or `blocker-standing`
hand-back. Read `${CLAUDE_PLUGIN_ROOT}/cadence-core/workflows/plan-checks.md` (one consult site - this step) and follow the arm the reason names: `check_census` for `census-refused`, `check_gate` for the other two.
</step>

<step name="review">
Reached only from a `review-gate` hand-back. Read `${CLAUDE_PLUGIN_ROOT}/cadence-core/workflows/plan-review.md` (one consult site - this step) and follow it.
</step>

<step name="commit">
The workflow's `commit` step makes this one call. After a `review-gate`
hand-back, once the review is settled, this session makes it:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/planning.mjs" plan-step --phase {N} --out-dir <the scratch directory> --step commit --commit --commit-here
```

Drop `--commit` when `args.commit` is false, and `--commit-here` when
`args.commit_here` is. It seeds this phase's Traceability rows (`seed-reqs`), sets
the cursor to planned with `/cad-execute {N}` next, commits the plan file(s),
STATE.md, `.planning/records/state.json` and `.planning/REQUIREMENTS.md` when
rows were seeded as `docs: plan phase {N} - {name}`, staging exactly those files,
with references/git-guard.md rail 1 checked in code, then makes the read-back
count at its second point (`cite-count --point committed`) on the plan as it
finally stands. Seeding is not a gate: a refused seed is reported in
`traceability` and the run goes on.

A review fire that held a `blocker` or `high` survivor records now: its
adjudication record, receipts and `issue-filing unfixed` waited for this
commit (`references/review-triggers.md` step 5), which is the `fix_commit`
of a fix, or the plan file as `fix_file` when nothing was committed.
</step>

<step name="done">
Report from the notice, or from the commit call's answer after a hand-back:

```
Phase {N} of {M}: {K} plans written
Plan(s): {files, task counts}
Checker: {passed | passed after revision | passed, warnings folded | skipped | overridden with N open issues}
Review: {plan trigger outcome}
Traceability: {seeded ids | none seeded | orphan_ids: [...] | no_active_section}
Citations: {planned C of S} -> {committed C of S}; {the search was off | it surfaced nothing | it surfaced S and the plan cited ZERO of them}{, record not written: <reason>}
Commit: {hash | not committed (the reason)}
```

M is `total`; K is the plan files THIS run wrote (a `--gaps` run writes one),
never the phase's total. K of 1 reads "Phase {N} of {M}: 1 plan written". Each of
the notice's `notes` and `warnings` gets one line: a plan over the task or byte
ceiling, a brief still refused, a warning the planner left unfolded and why.

The Review line names the advisory findings file (the review's `findings`) when it is
on disk, and otherwise names the path as in flight - never a clean pass; a gate
resolved `off` reads off, not a pass.

NAME the three citation states apart: the search was off (`backend: none`), it
surfaced nothing (`surfaced` 0 with no `backend`), or it surfaced a non-empty set
the plan cited ZERO of. Where `trace.written` is false, name its reason on the
same line. The counts are advisory: add no new ask and no branch on the count.

Report `orphan_ids` to the user: a declared id with no `## Active` bullet is
scope creep or a typo. Report `no_active_section` apart: the milestone's
`## Active` section is absent, so the fix is to open it, not to edit the plan.

With prep's `testing` false (`testing.scope` unset), print one more line before
the suggestion: "No testing policy is accepted; `/cad-config --testing` sets
one." With it true, print nothing.

One suggestion only: `/cad-execute {N}` - safe to `/clear` first: the plan is
on disk and each executor runs in a fresh context.

Then mark the safe point, a no-op unless the session asked:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/clear-point.mjs" '/cadence:cad-execute {N}'
```
</step>

</process>

<guardrails>
- Planner, checker and reviewer run in fresh contexts inside the plan-phase
  workflow. Never perform the checker role in the main context, and never spawn
  any reviewer outside the `plan` trigger.
- One PLAN.md is the default; more than one comes with the planner's
  one-line reason.
- Config keys only as named in `cadence-core/config.schema.json` - nothing invented.
</guardrails>
