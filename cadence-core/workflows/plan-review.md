# cad-plan plan review (cold branch)

A section of `plan.md`, the phase plan run. It holds the `review` step, which fires the `plan` review trigger once the checks on the written plan have run. The plan-phase workflow's `review` step fires it as far as a gate that waits on nobody: `off`, or `advisory` with the reviewer set `claude-subagent` alone. Any other gate hands the phase back as `review-gate`, and the core's `review` step Reads this and follows it.

<step name="review">
Fire the `plan` review trigger per references/review-triggers.md with the
payload the stretch below names. A refused
compose's payload is the PLAN file(s) plus the three artifacts the reviewer
checks them against: `.planning/ROADMAP.md`, `.planning/REQUIREMENTS.md` and
`.planning/phases/{N}/CONTEXT.md`. Every entry is a REFERENCE PATH the reviewer
resolves itself, never inlined text.

`.planning/phases/{N}/CONTEXT.md` may be absent for a phase - name it optional
in the payload, as `check_gate` does. Its absence is not a resolve failure and
must not come back as the `blocker` an unresolvable reference earns.

The payload is the PLAN file(s) plus the phase input in place of the three artifacts.

- **Input.** Name the phase input `spawn_planner`'s stretch composed. When no earlier step of this run composed it, run that stretch's compose step first as it is written there, its directory and its call, and never spell the call here.
- **Payload.** That path stands in place of the three, beside the PLAN file(s).
- **A refused or unreadable answer.** Print one line with what it names, and fire with the three artifacts as the paragraphs above name them.

The gate comes from the routing bundle; act on it.
The schema default is `advisory`, raised to `blocking` by the plan-time risk
floor and beaten by any `review.triggers.plan.gate` a layer sets. A gate
resolved `off` fires nothing (review-triggers.md step 1), and `done`'s Review
line reports it as off, not as a pass:

- **advisory** (the default) -> fire in the SAME message as the
  `commit` step's seam calls rather than waiting. The dispatch names the
  advisory findings path (references/review-inline.md): the reviewer writes its
  findings to `.planning/phases/<N>/records/REVIEW-plan.md`. `done` reads
  that file if it is on disk by then; otherwise its Review line names the path
  as in flight - never a clean pass.
- **blocking** -> fire and WAIT; halt on FAIL until findings are fixed or the
  user overrides.
- **adjudicated** -> fire and WAIT - triage precedes the commit.
  Triage the survivors, then apply ONLY the ones the user picked to the plan
  file(s) and leave the rest recorded in this step's report. The survivors are
  a numbered list with NONE as the default - RE-READ
  `${CLAUDE_PLUGIN_ROOT}/cadence-core/references/triage-gate.md`
  before presenting. On the workflow
  path (`references/review-workflow.md`) that wait is the launch ending the
  turn and the notice resuming this step, with nothing else dispatched in
  between, and the triage and the applying continue from the notice.

Do not re-enter the checker loop afterward.
</step>
