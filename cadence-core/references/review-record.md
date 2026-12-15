# The review's files

The review file is for people and is written before the gate. The record and the receipt
are for scripts and are written when every `blocker` and `high` is settled. `<whose>`
and `<name>` are from `review-triggers.md` step 2. Add `--repo <dir>` to every call
about a review in a nested repository. Add `--round 2` to all three only for
the re-check of a plan. A range's re-check has its own two ends and so its own name.

Payloads are files. Write them with the Write tool in the scratch folder, since a
finding's text can hold any quote.

## The review file

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/planning.mjs" review-file <whose> --trigger <trigger> --discriminator <name> --base <base> --head <head> --payload <file>
```

It writes `<home>/REVIEW-<trigger>-<name>.md`. The payload, with survivors in the order
they are shown:

```json
{"raised": 3, "survivors": [
  {"file": "src/a.js", "line": 42, "severity": "high", "voices": ["openai"],
   "what_breaks": "...", "why_care": "...", "what_triggers": "...",
   "what_proves": "...", "what_uncertain": "...", "recommendation": "..."}
]}
```

All six texts are needed, and `root_cause` is optional. When nothing survived,
`survivors` is empty.

When a suspected finding is checked afterwards, mark it with the same flags, `--mark <its
number>` and a payload of `{"ruling": "proved", "found": "what the check showed"}`, or
`"refuted"`.

## The record

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/planning.mjs" adjudication <whose> --trigger <trigger> --discriminator <name> --base <base> --head <head> --payload <file>
```

It writes `<home>/ADJUDICATION-<trigger>-<name>.json` and answers the counts. A workflow
review's payload is `payload.json`, ready as it is. Otherwise write one block for each
reviewer that ran, also for one that raised nothing:

```json
{"voices": [
  {"voice": "openai", "model": "gpt-5.5",
   "returned": {"findings": [
     {"file": "src/a.js", "line": 42, "severity": "high",
      "claim": "a null id crashes the save", "failure_scenario": "save(null) -> TypeError"},
     {"file": "src/b.js", "line": 7, "severity": "medium",
      "claim": "the retry never stops", "failure_scenario": "a 500 reply -> endless loop"}]},
   "rulings": [
     {"finding": 0, "ruling": "survived",
      "claim": "a null id crashes the save", "failure_scenario": "save(null) -> TypeError",
      "fix_commit": "9d03e7f2b6c84e10"},
     {"finding": 1, "ruling": "refuted",
      "claim": "the retry never stops", "failure_scenario": "a 500 reply -> endless loop",
      "counter_evidence": {"file": "src/b.js", "line": 12, "note": "stops after 3"}}]}
]}
```

- `returned` is what the reviewer returned, unchanged.
- There is one ruling for each finding. `finding` is its position, counted from 0, and
  `claim` and `failure_scenario` are copied exactly. A ruling has no `severity`.
- A `survived` `blocker` or `high` needs one of these, and any other finding that was
  fixed takes the first or second too:
  - `fix_commit`: the commit that fixed it.
  - `fix_file`: the file's path from the repository's root, when git doesn't track it and
    there is no commit, such as a plan in an ignored `.planning/`.
  - `"overridden": true`: the user let it stand. The reason goes on the receipt.
- A `survived` `medium` or `low` that wasn't fixed takes none of them.
- `counter_evidence` is required on `refuted`, with `file` and, when they help, `line`
  and `note`.

An existing record is never overwritten.

## The receipt

`risk-check status` lets a range through when a receipt names its two ends. Write one for
each range reviewed, right after its record, with the counts the record call answered:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/planning.mjs" trace append <whose> --family outcome --event <event> --trigger <trigger> --base <base> --sha <head> --raised <n> --survivors <n> --downgraded <n> --refuted <n>
```

`<event>` is the first that fits:

- `override`: the user let a `blocker` or `high` stand. Add `--detail-file <file>` with
  the user's own words, which can't be empty. When one answer covered two ranges, write a
  receipt for each with the same `--authorization-id <any id>`.
- `gate_pass`: no `blocker` or `high` survived.
- `adjudication`: some did, and every one was fixed. This is the receipt for the first
  range after its fix. The fix's own range gets its own receipt from its re-check.

A receipt is missing when the answer says `written: false`. Print its `reason`: the range
stays blocked until one is written.
