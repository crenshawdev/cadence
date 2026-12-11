# cad-plan checks on the written plan (cold branch)

A section of `plan.md`, the phase plan run. It holds the five checks on the written plan, `check_size`, `check_brief`, `check_census`, `count_planned` and `check_gate`, which run once the plan is on disk. The core's `check_size` step Reads it, and the five run in this order.

<step name="check_size">
The written plan against the ceiling the planner was handed, run after
`handle_return` and before `check_gate`:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/planning.mjs" plan-size --phase {N} \
  --max-tasks {workflow.max_plan_tasks} --max-bytes {workflow.max_plan_bytes}
```

`plan-too-many-tasks` names the PLAN file and both numbers. Say them out loud -
"PLAN.md carries 8 tasks against a ceiling of 4" - and re-dispatch ONCE
instructed to split this plan's tasks across more plans.

`plan-too-many-bytes`, the BYTES that plan's `files:` frontmatter declares, is
reported and the run goes on: say the figure - "PLAN-1.md declares 712,004
bytes against a ceiling of 675,000" - with no re-dispatch. Read the `absent`
count beside it first: a low byte count beside a non-zero `absent` is a plan
whose declared files are not on disk yet, not a cheap dispatch.

The task ceiling is not a hard halt: one re-dispatch, or the user's word (option 3 at `too_big` is
one), then continue.
</step>

<step name="check_brief">
Check each plan's brief, after `check_size` and before `check_census`.

Once per plan file the phase has, because `--plan` names one plan file:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/planning.mjs" brief --phase {N} --plan <k>
```

In a `--gaps` run, skip a plan whose `records/reports/plan-<k>.md` opens `PLAN COMPLETE`: `/cad-execute` never dispatches it. If its brief would have been refused, say so in one line and re-dispatch nothing for it.

With no `--out-dir` it writes nothing. An `ok:true` answer may carry `reads_missing`, the `Reads` entries the index lacks, or `reads_unchecked`: relay either in one line per plan and re-dispatch nothing for it. On `ok:false`, say what the answer names out loud, and re-dispatch ONCE:

- A bad id goes to a fresh revision-mode planner on an `--attempt 2` resolve whose `--bracket-read` value is the phase input path, or the four documents when the compose was refused, closed the way `handle_return` closes a planner's return, with the refusal in its `<checker_issues>`.
- A brief over its ceiling gets `check_size`'s instruction: split this plan's tasks across more plans.

Not a hard halt. After the one re-dispatch, or the user's word, continue: `/cad-execute` runs a plan whose brief is refused from the full documents.
</step>

<step name="check_census">
The plan's lease against the repository's hand-maintained COUNTS. Run after
`check_size`, once the plan is on disk, before any executor dispatch and ahead
of `count_planned`.

Once per plan file, as `check_brief` says:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/planning.mjs" lease-check --phase {N} --plan <k> --plan-time
```

It answers `ok:true` or REFUSES one of three ways, each with its own remedy. A
refusal offers no options and asks nothing; re-run this check until it answers
`ok:true`, and do not continue to `count_planned` or dispatch anything before.

- `census-at-risk`: each `censuses_at_risk` entry names a FILE the lease is
  missing, what that file's count counts, and the site asserting it. Add each
  named file to that plan's `files:` list, and say each out loud beside its
  census - "PLAN-2.md does not declare tests/trace.test.mjs (cadence-tests
  repository), which holds the count of the four refusing trace flags' sentences".
- `unparsed-lease` (a `frontmatter_issues` list of the frontmatter lines that
  could not be read) and `empty-lease` (no files declared, usually a missing or
  misspelled `files:` key): the list could not be READ, so nothing was
  measured. Repair that plan's frontmatter, NOT add a file.
</step>

<step name="count_planned">
The first read-back count: how many of the prior decisions, captures and
deviations `spawn_planner` surfaced the new plan cites. Run after
`handle_return`, before `check_gate`.

Both `<the echoed ...>` placeholders are the LITERALS `spawn_planner` printed,
never a fresh `mktemp` and never a `$(...)`. Check the token FIRST, in the same
invocation.

```
[ "$(cat "<the echoed scratch directory>/run-token" 2>/dev/null)" = "<the echoed run token>" ] || { echo "scratch-stale: that directory belongs to another run" >&2; exit 1; }
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/planning.mjs" cite-count --phase {N} --point planned --payload "<the echoed scratch directory>/surfaced.json"
```

When `memory.backend` is `none`, no scratch directory exists: drop the token
check and the `--payload` flag, and the seam answers with its backend-off state,
distinct from a run that surfaced nothing.

Read the one JSON line and hold `surfaced.count`, `cited.count` and `trace` for
`done`. ADVISORY, both here and at `count_committed`: this never refuses the
plan, never re-dispatches the planner and never edits a plan file to add a
citation, and a non-zero exit from either call is REPORTED and the workflow
CONTINUES to its next step.
</step>

<step name="check_gate">
Skip when workflow.plan_check is false or `--skip-check` was passed.

Dispatch cad-plan-checker the way `spawn_planner` dispatches the planner, the
bracket on its resolve:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/route.mjs" resolve --role cad-plan-checker \
  --phase {N} \
  --bracket-read ".planning/phases/{N}/PLAN*.md,<the phase input path>"
```

Relay every `warnings[]` entry the resolve returns to the user before dispatching, as `spawn_planner` states.

`--phase {N}` is EXPLICIT here and not left to the cursor, which still names
phase N-1. No `--plan` - the checker reviews every plan of the phase.

The checker reads the plan files and the phase input in place of the phase documents.

- **Input.** Name the phase input `spawn_planner`'s stretch composed. When no earlier step of this run composed it, as on an `--inline` run, run that stretch's compose step first as it is written there, its directory and its call, and never spell the call here.
- **Bracket.** Its `--bracket-read` value is `.planning/phases/{N}/PLAN*.md,<the phase input path>`.
- **Prompt.** The `Read:` list keeps its plans line and names that file by its absolute path. The input carries every CONTEXT decision, so a locked decision no task implements still shows.
- **A refused or unreadable answer.** The planner's arm: print one line with what it names, and dispatch the checker with the documents the prompt below lists, and the bracket names them beside the plans.

Prompt:

```markdown
<verification_context>
Phase: {N} - {name}
Goal: {goal from ROADMAP.md}
Requirements: {phase requirement IDs}
Task ceiling: {workflow.max_plan_tasks} - the resolved value, for dimension 6.
Rung: {the `effort` the resolve above returned} - that value, never a rung named here.
{testing.scope set: Testing policy: active. Read ${CLAUDE_PLUGIN_ROOT}/cadence-core/references/test-policy.md once.}

Read:
- .planning/phases/{N}/PLAN*.md (the plans under review)
- {the phase input path}
- {refused compose, instead:
  - .planning/ROADMAP.md and .planning/REQUIREMENTS.md
  - .planning/phases/{N}/CONTEXT.md (if present)}
</verification_context>
```

Close its bracket before reading a single severity, per seam-spawn-agent.md's
bracket rule. An empty or unmarked return goes to a scratch file and rides
`--detail-file <path>`:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/planning.mjs" trace close --phase <N> --plan cad-plan-checker --role cad-plan-checker --agent-id <the id on the subagent return> --tokens <the token count on the subagent return> --turns <the tool-call count on the subagent return> --duration-ms <the wall clock on the subagent return>
```

Handle the return:
- `## VERIFICATION PASSED` -> continue.
- `## ISSUES FOUND` -> read the severities, each BLOCKER or WARNING:
  - Only WARNINGs, no BLOCKER -> fold the worthwhile ones into the plan in the
    main context (or note why not) and continue. Do NOT spend the revision loop
    or a re-check on warnings alone.
  - Any BLOCKER -> ONE revision, maximum. Read
    `${CLAUDE_PLUGIN_ROOT}/cadence-core/references/plan-revision.md` (one
    consult site - this step) and follow it to the ask that ends the arm.
- Empty or unmarked return -> report it, then ask (ask-user seam):

  - header: "No check"
  - question: "The plan checker came back with nothing usable, so these plans have not been checked. Do you want to go on without the check?"
  - options: "Go on unchecked - the plans go ahead as written" / "Stop - the plans stay as written and nothing more runs"

  On "Stop", abort.
</step>
