# Running the reviewers as a workflow

`review-triggers.md` step 4 sends a review here. The `review-panel` workflow runs every
reviewer, and then one checker for each reviewer that raised something, which tries to
prove its findings wrong. Judging what they leave open, the merge, the gate and the
record stay with you.

## 1. Start it

Pass `args`:

- `trigger`, and `instruction` as text.
- `reviewers`, `agent_type` and `model` from the step-1 answer. `model` is null when it
  gave none.
- `artifact`: one string, the diff command or the plan's path.
- `checker_artifact`: the path of a file, because a checker can't run a command. For a
  range, write the diff to a file in the scratch folder. For a plan, it is the plan.
- `context`: what the reviewer was told besides, and the files the artifact is checked
  against, by their full paths.
- `repo`: the nested repository's folder, when the range is in one.
- For each outside model in `reviewers`, an entry in `providers` under its name:
  `{"line", "envelope", "timeout_ms"}`. `line` is `review-inline.md`'s
  `outside-review.mjs run` call with `--provider <name>` and `--out <envelope>`, every
  path written in full, because the agent that runs it has no `CLAUDE_PLUGIN_ROOT`.
  `envelope` is a new file in the scratch folder, and `timeout_ms` is 600000.
- With any outside model, `wrapper_agent_type`: the `agent_type` printed by
  `node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/route.mjs" agent-type --stem cad-reviewer-low`.

Launch `Workflow` with the named entry `cadence:review-panel`, or `scriptPath`
`${CLAUDE_PLUGIN_ROOT}/workflows/review-panel.js`. Keep the `Transcript dir` and the
`Run ID` it prints, and end the turn. Start nothing else meanwhile.

When the launch is refused, or the script says it started no agent, compare `args` with
this list, correct them and launch once more. If that fails too, say so and run the
review as `${CLAUDE_PLUGIN_ROOT}/cadence-core/references/review-inline.md` says.

## 2. Read the result

The notice holds counts and no findings. This call reads them from the run's files:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/planning.mjs" workflow-run (--sprint <sprint file> | --phase 0) --run-file <session>/workflows/<Run ID>.json --out-dir <the scratch folder> [--answers-file <file>]
```

`<session>` is the folder `Transcript dir` is in. The call writes `payload.json`, every
finding and its ruling, for the record, and `survivors.json`, for the review file. It can
be run again at any time.

- Print each line of `notes`, each entry of `dropped` with its reason, and what a
  reviewer's `redactions` and `warnings` say.
- `unruled` lists findings nobody ruled on. Open the code each one cites, rule on it, and
  write the six texts for one that survives.
- `needs_answer` lists each `blocker` and `high` still waiting for a fix or an override.
  Those answers come from the gate, so go on without them.

**Answers** go in a file, and the same call takes it with `--answers-file`. Earlier
answers are kept:

```json
{"answers": [
  {"voice": "openai", "index": 2, "ruling": "refuted",
   "counter_evidence": {"file": "src/a.js", "line": 40, "note": "the caller checks for null"}},
  {"voice": "claude-subagent", "index": 0, "fix_commit": "9d03e7f2b6c84e10"}
]}
```

`voice` and `index` are the ones the call printed. A ruling is `survived`, `downgraded`
with a lower `severity`, or `refuted` with `counter_evidence`. A settled finding has one
of `fix_commit`, `fix_file` or `"overridden": true`. An override of a downgraded finding
needs `"ruling": "survived"` in the same answer.

Repeat until `unruled` is empty. Then merge duplicates in `survivors.json`: join their
`voices` into one entry, and give survivors with one cause the same one-line
`root_cause`. Go on at step 6 of `review-triggers.md`, with `survivors.json` as the
review file's payload and `payload.json` as the record's.

**An answer to a merged finding goes to every finding merged into it,** one answer for
each `voice` and `index`, or the record stays open. The record is written when the call
answers `ready: true`.

When this call is refused, the agents have already run and been paid for. Print the
reason, and ask whether to run the review once more or stop. A run whose findings can't
be read is never a clean one.

Two reviews can be running at once. Each has its own scratch folder and its own
`Run ID`. Finish one before asking about the next, and say in the question which one it
is about.
