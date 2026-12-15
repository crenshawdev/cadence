# After a review: the gate

For a `blocking` or `adjudicated` review whose findings are judged and whose review file
is written (`review-triggers.md`, steps 5 and 6). Ask with `references/seam-ask-user.md`.
The site that fired the review says who makes a fix.

## Settling a `blocker` or `high`

Each one that survived ends fixed, or overridden by the user with a reason. Until then
nothing is recorded and the work doesn't go on.

**`blocking`:** with none, the gate passes. Otherwise show them and have them fixed,
without asking first. For a suspected one, make the check it names first, and mark the
result in the review file. A refuted one drops out. Any other is fixed like the rest.
The user can say at any point that one may stand.

**`adjudicated`:** show every survivor in a numbered list, with its severity, file and
line, what breaks, why it matters, what is still uncertain and your recommendation, and
the review file's path. Then ask about each `blocker` and `high` directly, up to four in
one call:

- header: "Still open"
- question: "{finding title} ({severity}, {file and line}) has to be fixed or overridden before the work goes on. What do you want to do?"
- options:
  - "Fix it - Cadence makes the fix, and the finding is recorded with it"
  - "Override it - leave it unfixed and continue, and the finding is recorded with the reason you give"

A suspected one is asked this instead:

- header: "Suspected"
- question: "The reviewer suspects this problem but hasn't proved it: {finding title}. How do you want to settle it?"
- options:
  - "Run the check - run the check the review names, and the finding is judged again from the result"
  - "Fix it - Cadence makes the fix, and the finding is recorded with it"
  - "Override it - leave it unfixed and continue, and the finding is recorded with the reason you give"

After a check, mark the result in the review file. Refuted settles it. Anything else goes
to the first question.

**The others,** under `adjudicated`: ask which of the `medium` and `low` survivors to act
on, as a multi-select. Skip this when there are none. Each question takes three findings,
with None first in each:

- header: "Findings"
- question: "Which of these findings do you want to act on? Nothing is changed for a finding you don't pick."
- options:
  - "None of them - act on none of these findings"
  - "Finding {number} - {severity}, {file and line}" - one for each finding in this question

When None is picked together with a finding, ask that one question again and take the
second answer. When the user asks about a number, answer from the review file and ask
again. When nothing survived, say that the review ran and which findings it refuted, and
ask nothing.

## Checking a fix

A fix for a `blocker` or `high` is reviewed once more, whatever the gate was. First see
whether that round is spent. `<base>` and `<head>` are the two ends of the first review:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/planning.mjs" rearm-count <whose> --trigger <trigger> --base <base> --sha <head> [--repo <dir>]
```

When the call is refused, run it once more, then ask whether to review the fix or stop.
With `spent` 0, record the round and fire again:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/planning.mjs" trace append <whose> --family outcome --event rearm --trigger <trigger> --base <base> --sha <head> [--repo <dir>]
```

That line only spends the round. The fix's own review is what clears it.

The second review is the same trigger and gate, over the fix alone:

- A range: from the HEAD before the fix to the HEAD after it, named by those two ends.
- A plan: the changed plan, with the same `<name>` and `--round 2`.

Its instruction lists the findings the fix was for and asks whether each one is closed
and whether the fix broke anything.

When a `blocker` or `high` survives that too, or `spent` was already 1, don't fix and
don't review again. Ask:

- header: "Fix failed"
- question: "The fix was reviewed once and {n} serious problems still stand: {each, in a few words}. What do you want to do?"
- options:
  - "Stop here - you fix it by hand, and the work waits"
  - "Go on anyway - they stay unfixed, and each is recorded with the reason you give"

A fix for a `medium` or `low` isn't reviewed again by this gate.

## Recording it

When every `blocker` and `high` is settled, and every other finding picked for a fix has
its commit, Read
`${CLAUDE_PLUGIN_ROOT}/cadence-core/references/review-record.md` again if it isn't in
front of you, and write the record and then the receipt: first for the review that raised
the findings, with each fix's commit, then for the fix's own review.

Then see what is left unfixed:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/issue-filing.mjs" unfixed --payload <the record's payload>
```

When it answers any finding, Read
`${CLAUDE_PLUGIN_ROOT}/cadence-core/references/triage-gate-unfixed.md`. When it answers
none, ask nothing and go on.
