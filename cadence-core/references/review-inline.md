# Running the reviewers in this session

`review-triggers.md` step 4 sends a review here when it doesn't run as a workflow.

## A gate that waits (`blocking`, `adjudicated`)

Send every reviewer in one message.

**`claude-subagent`:** dispatch the step-1 `agent_type` and `model`, with the instruction
and the artifact as its prompt. It opens the artifact itself and returns
`{"findings": [...]}`.

**Any other name** is an outside model. One call runs all of them. It builds the request,
picks the model and effort, finds the key and waits:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/outside-review.mjs" run --trigger <trigger> <whose review it is> (--range <base>..<head> [--repo <dir>] | --path <plan> --against <file>) --instruction-file <file> --out <a file in the scratch folder>
```

Repeat `--against` for each file. Give the Bash call a timeout of 600000. Name each
entry in `dropped` with its reason. `--out` holds each reviewer's findings under
`voices[].returned`, with `redactions`, the number of spans that looked like a password
or a key and were cut out before sending, and `warnings`. Say both when they are there.

When every reviewer dropped out and `claude-subagent` wasn't one of them, send it now.
When no reviewer of any kind ran, the gate couldn't be evaluated.

Then judge the findings yourself, as step 5 says. Open the code each one cites, and try
to prove it wrong: the guard a line above, the caller that can't pass that input, the
test that already covers it. For each survivor write the six texts
`review-record.md` lists.

## An `advisory` gate

The findings go to one file in `<home>`: `REVIEW-plan.md` for a plan, and
`REVIEW-<trigger>-<name>.md` for a range.

1. When `claude-subagent` is in the set, dispatch it with one more line in its prompt,
   `Findings path: <that file by its full path>`, and go on with the work. For a
   sprint's own review add `Put "gate": "advisory" beside "findings" in that file.`, or
   the sprint's review takes its findings for open ones.
2. When an outside model is in the set, run the call above with `--advisory <that file>`
   added, in the background. It adds its findings to the same file, so start it after
   the local reviewer has come back, or at once when there is none. Start it before the
   run's report at the latest.

The step that reports them reads the file. One that isn't there yet is "still running,
and its findings will be in <path>", never a clean review.
