# cad-verify walk (cold branch)

A section of `verify.md`, the UAT verification run. It holds the `walk` and `await_ci` steps: the two-pass walk of the checklist, and the wait on the required CI jobs. The core's `walk` step Reads it and follows it, and `verify-deep.md`'s `dispatch` Reads it for the suite-command rule.

<step name="walk">
TWO passes: the model executes and cites everything it can, then the user is
asked about only what is left.

**Under a testing policy.** With `testing.scope` unset, skip this block. With it
set, no required item is offered to a person: this block replaces the bar and
pass 2 for every required item. Read
`${CLAUDE_PLUGIN_ROOT}/cadence-core/references/test-policy.md` once, then:

- Run `node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/planning.mjs" test-policy check --root .`
  once. A failing answer is appended once as an item through `uat refresh`
  (named "Testing policy agrees with the workflow files", expected: `test-policy
  check` passes) and recorded `fail` with `--source model`, its `detail` as
  `cause` through `--fields-file`.
- Run the project's suite once yourself, in this session's shell (the deep pass's
  verifier makes its own run): `config.mjs get workflow.test_command`, or where
  that is null the project's manifest runner, saying which. Cite its command and
  result as the evidence for the items it settles. A red suite is appended and
  recorded `fail` the same way, as one item named for the suite.
- Pass 1 runs every pending item. A check that cannot run locally, including a
  `(ci: <required job>)` criterion, is recorded `pending_ci`, never `pass`: write
  `{"job": "<required job>", "commit": "<git rev-parse HEAD>", "evidence": "<why
  it cannot run here>"}` to a scratch file and pass its PATH as `--fields-file`
  to `uat record --result pending_ci --source model`.
- An item whose `expected` carries the `(human-verify: ...)` suffix, and a
  `why_human` item, run their automated check, or are recorded `fail` with a
  `cause` saying no automated check exists. Only the user's explicit decision
  makes one optional, then `skipped` with that decision as its reason; no step
  here records `skipped` by itself. `blocked` is not used: a check an
  environmental cause stops is `pending_ci` when CI can run it, and `fail` with
  that cause otherwise.
- The required jobs enforce coverage thresholds; do not re-measure them.
- For an acceptance criterion, read its test function: when it asserts nothing
  the criterion cares about, or stubs the thing it claims to test, record `fail`
  with a `cause` naming which. The completion rule in `test-policy.md` bounds
  what that reading may ask for.
- List optional observations under the results table, never as results.

Then print the one results table (below) and continue to `await_ci` and
`route_failures`. Pass 2 does not run.

**The bar.** An item is a HUMAN check only when the model cannot execute it -
it is irreversible against real data, or it is outside the model's reach
(credentials it does not hold, a GUI, hardware, another machine). Everything
else the model runs. ONE kind of item is ALREADY judged; its reason stands, is
not re-litigated, and it goes straight to pass 2 without pass 1 running it:

- an item whose `expected` carries the CONTEXT-time
  `(human-verify: needs <tool/service>)` suffix, written precisely when that
  tool is known absent on THIS machine.

A `why_human` item is NOT that kind: READ its reason and apply the bar to it.
It goes straight to pass 2, unrun, only when the reason names irreversibility
against real data or a resource outside the model's reach. Anything else - "no
probe ran", "not exercised by a named test" - goes to pass 1 and is executed.

Pass 1 records `blocked` ONLY for an item that cleared the bar and then failed
on an environmental cause the bar did not predict, and the results table says it
needs the user's answer. A later run puts each `blocked` item to the user
through the ask-user seam before pass 2, with three answers - pass, skip with a
reason, or fail - and records the answer.

**Pass 1 - execute and cite.** Read `.planning/phases/<N>/UAT.md` ONCE, before
the chain starts, for the pending items and their `expected` text.

Then, before offering ANY item, run the check for every pending item that
clears the bar and record each the moment it is settled. Write
`{"evidence": "<the command and the output that settles it>"}` to a scratch
file and pass its PATH (caller-derived text - references/conventions.md); the
enum flags stay inline on the same call:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/planning.mjs" uat record --phase <N> --item <k> --result <r> \
  --fields-file <path> --source model
```

One call per item, never a `uat merge` payload: merge would clobber the deep
pass's findings envelope.

Then print ONE results table, so the executed items are visible in the
transcript and not only on disk:

```
| # | Item | Result | Evidence |
|---|---|---|---|
| 3 | Lease check refuses | pass | `node --test x.test.mjs` -> `262 pass 0 fail` |
```

A pass-1 `fail` routes to `route_failures` unchanged - the walk fixes nothing
itself.

**Pass 2 - the ask.** Walk only the items that survive the bar, from the `next`
item each seam call returns - no UAT.md re-reads between items. This needs
nothing new: an item recorded in pass 1 is no longer `pending`, so `next` stops
offering it. Present one item:

```
## {n}/{total}: {name}

Expected: {expected}
```

End the turn by asking in plain words: name what to run and what they should
see, then ask what happened. Never an abstract "does this match", and never
phrase it as though the user has already run it (ask-user seam, open-ended
prose - free-text pass/fail/describe answers do not fit a structured
choice). Infer the result from the reply; never show pass/fail buttons,
never ask severity:

| Reply looks like | Record |
|---|---|
| empty, "yes", "y", "ok", "pass", "next" | `pass` |
| "skip", "can't test", "n/a" | `skipped` + reason if given |
| "blocked", "server not running", "need device/build" | `blocked` + reason |
| anything else | `fail` + verbatim reply + inferred severity |

Severity inference (default major): crash/error/unusable -> blocker;
doesn't work/wrong/missing -> major; slow/weird/small -> minor;
color/spacing/visual -> cosmetic.

Record each reply through the seam. The reply and the reason ride ONE scratch
file - `{"reported": "<verbatim reply>", "reason": "<why>"}`, either key left
out when there is nothing to record - and the call carries its PATH:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/planning.mjs" uat record --phase <N> --item <k> --result <r> \
  [--fields-file <path>] [--severity <s>]
```

The output's `next` field is the next pending item - present it, or
continue to `route_failures` when `next` is null or the user stops.
</step>

<step name="await_ci">
Runs only with `testing.scope` set and at least one item `pending_ci` in the
UAT.md the walk read or recorded; otherwise go straight to `route_failures`.
Every `uat record` here passes its text by `--fields-file`.

1. Take `git rev-parse HEAD`. Re-record `pending_ci` on each such item whose
   `commit` is not that head, with the new `commit` and the same `job`.
2. Use the `publish_authorized` and `enforcement` fields of the walk's
   `test-policy check` answer (present on a failing answer too).
   - `enforcement: unavailable` (another forge, or none set): say so and why,
     from the answer's `note`. Push nothing and read nothing. The items stay
     required and pending until they run some other automated way or the user
     explicitly makes one optional.
   - `publish_authorized` false: push nothing, and name the ways on:
     `/cad-config --testing` to authorize publishing for verification, or
     publishing through `/cad-land`. The commit may already be on GitHub, so go
     to step 4 and read once, without `--wait`. With no runs, the items stay
     pending.
3. Authorized: push with
   `node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/git-publish.mjs" verify-publish`.
   On a refusal, relay its `reason` and `detail` and leave the items pending,
   with no fall back to a raw `git push`.
4. Read the jobs, with a Bash timeout of 600000:
   `node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/planning.mjs" test-policy ci-status --commit <sha> --phase <N> --wait 540 --root .`
   A pending answer leaves the items pending and the phase `partial`.
5. For each job in the answer, record every `pending_ci` item naming that job:
   `pass` with `{"evidence": "<job> concluded <conclusion> at <sha>"}`, or `fail`
   with `{"cause": "<job> concluded <conclusion> at <sha>"}`, each `--source
   model`. A job still pending leaves its items as they are. On an overall pass
   the seam itself records the commit as the phase's `ci`.
</step>
