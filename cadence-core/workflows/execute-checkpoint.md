# cad-execute checkpoint routing (cold branch)

A section of `execute.md`, the phase run. It holds the body of `handle_checkpoint`: how a checkpoint return is routed by type, the missing-PLAN arm and the fresh continuation. The step that gets a checkpoint return Reads it.

<step name="handle_checkpoint">
A checkpoint return carries the digest, the checkpoint type, the current task
and what the executor needs; the completed tasks are in
`<plandir>/records/reports/plan-<k>.md`. Open every relay below with the
position line `locate` states. Route by type:

- **structural** (the plan is wrong at its core) -> a consult dead-end: run
  offer_consult per references/consult.md with the deviation as the situation,
  then ask (ask-user seam):

  - header: "Plan change"
  - question: "The executor stopped because the plan can't be carried out as written. What it needs is shown above. What do you want to do?"
  - options:
    - "Approve the change - the executor carries on with the change it proposed"
    - "Adjust it - you say what to change, and the executor carries on with that"
    - "Stop the phase - nothing more runs, and the work so far stays committed"
- **human-verify / decision / blocked** (the plan or a blocker forced a
  pause) -> relay to the user, collect the answer.
- **suite-red** (the full suite is still red after the executor's one repair
  round) -> when its `Need:` lists no test the executor believes was already
  failing before this plan, no ask: dispatch the continuation, carrying the
  report file's path, which names the failing output, with the regression as
  its first task. When it lists such tests, relay that list and ask (ask-user
  seam):

  - header: "Red before"
  - question: "The executor thinks these tests were already failing before this plan. What do you want to do?"
  - options:
    - "Accept them as already red - they are recorded as open items and the plan finishes"
    - "Fix them - the executor carries on with them as its first task"

  On "Accept", dispatch the continuation with that outcome: it records those
  tests as open items and writes `PLAN COMPLETE` if nothing else is red. On
  "Fix", dispatch it as for a regression. Either way, do NOT treat the
  checkpoint itself as complete and do NOT run the suite yourself.

**A missing PLAN on the parallel path.** A `blocked` halt naming a MISSING PLAN
file is routed after `execute-parallel.md`'s steps 3 and 4 have merged every
branch and removed every worktree. With `worktree.baseRef` proven `head`, its
cause is a fork commit without this phase's plans. Re-dispatch that
plan once in the main tree, which holds them on disk, and record the path change
as the `escalation` lifecycle event the spawn seam states. If it halts on a
missing PLAN again, the main tree lacks the plan file: tell the user so.

Then dispatch a FRESH cad-executor for the same plan, its prompt carrying the
report PATH `<plandir>/records/reports/plan-<k>.md`, the checkpoint outcome, and
"continue from task <k>". Fresh context each time - never resume, and never
re-inline the table. Bracket it under worker key `<k>`, as "The worker key of
a SECOND dispatch" states.
</step>
