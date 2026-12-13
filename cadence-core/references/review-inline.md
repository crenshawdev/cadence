# Review: running the reviewers off the workflow path

Step 4 of `references/review-triggers.md` sends a fire here when it does not take
the workflow path. The path decision and the cross-model bullet stay in that step.

Issue the resolved set in ONE message (seam-spawn-agent.md Concurrent
dispatch). Per backend:

- **claude-subagent**: dispatch the `agent_type` and `model` the step-1 resolve
  returned, through the spawn-agent seam, with the payload as its prompt. The
  payload names the reference step 2 assembled - the file path(s) for shape (c),
  the `<base_ref>..<head_ref>` pair for shapes (a) and (b), the named scope for
  an in-context artifact - and resolving it is step one of the reviewer's own
  contract (`skills/cad-reviewer-contract`), so it produces the artifact itself
  in this cwd. Parse the JSON object it returns.

  **An `advisory` gate writes its findings to a file.** No fire site halts on an
  advisory return, and an overlapped fire (`plan`'s advisory arm, `diff`'s
  advisory arm on a non-final plan) can end its session before it lands. So
  when step 1 resolved the gate `advisory`, the DISPATCH PROMPT names a findings
  path and the reviewer writes there the same JSON object it returns. BEFORE the
  dispatch this site makes the phase's records folder (the reviewer's heredoc
  makes no parent folder; a link there is refused), with `<N>` the phase in
  hand, or the STATE cursor's phase for a milestone-scoped trigger:

  ```
  node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/planning.mjs" records-dir --phase <N>
  ```

  The findings path is `.planning/phases/<N>/records/REVIEW-<trigger>.md` (a
  per-plan fire suffixes it: `REVIEW-diff-plan-<k>.md`; a `risk_surface` fire
  and a story's `diff` fire take their discriminator, so a resumed story can tell
  the review over its range already ran). The step that reports advisory findings reads the
  FILE; a path not yet on disk is reported as "review in flight - findings land
  at <path>", never as a clean pass.

  That agent is the reviewer rung `roles.cad-reviewer.effort` names -
  `cad-reviewer-medium` on the schema default, whichever of the five rungs a
  config layer wrote instead, and one rung higher on an `--attempt 2` fire when
  `model.escalate_on_failure` is on. The resolve's own `agent_type` dispatches;
  its bare `agent` is what any mismatch line names. The per-trigger `effort`
  cannot be passed - the seam's surface is `(agent_name, prompt, model?)` - so
  the reviewer runs at the `effort:` its own rung file pins.
  **When the RESOLVED per-trigger effort differs from the rung actually
  dispatched, say so in one line before dispatching**, e.g. "`diff` resolves at
  effort `low`; `roles.cad-reviewer.effort` picks `cad-reviewer`, pinned at
  `high`, so it runs `high` - per-trigger effort reaches cross-model reviewers
  only". One line per fire, not per reviewer, and nothing when the two agree.
  Do not "fix" it by editing the config or by pretending the effort applied.
