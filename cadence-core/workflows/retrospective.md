<purpose>
The retrospective, the agile path's step when a sprint's review has finished and
the sprint isn't closed: the Evidence the script worked out is shown, the user
settles What went well, What could we do better and Change next, and the script
writes them. A script makes every write, and the model opens no record itself.
The run is handed the sprint's number, N, from the `step` call's answer.
</purpose>

<process>

<step name="branch">
Step 1. The sprint's branch is merged or deleted by now, so the run works on the
release branch:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" release-branch
```

On `ok:false`, print `detail` and `hint`, one line each, and end, having asked
and written nothing. On `ok:true`, switch only when the answer's `on_branch` is
false: run `git switch '<branch>'` with the answer's `branch` single-quoted, and
if git refuses, print what git said and end. After a switch the records are the
release branch's, so run the `step` call again:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" step
```

When its answer isn't `retrospective` for sprint N, say what the answer is and
end with nothing written.
</step>

<step name="read">
Step 2. Read first, so a retrospective is never written twice:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" sprint retro --id <N>
```

On `ok:false`, print `detail` and `hint`, one line each, and end. When the
answer's `written` is true, an earlier run wrote the retrospective: print the
answer's `text`, say an earlier run wrote it, make no draft and no write call,
and go on to what follows the write.
</step>

<step name="draft">
Step 3. When `written` is false, print the Evidence from that answer alone. The
model opens no record and no run-record file itself, and prints no figure the
answer doesn't hold:

- each story: its acceptance results (`acceptance.lines` with each line's
  `ruling` and what it `showed`, and `acceptance.result_text` when it holds
  one), its marks (`no_commit`, `held`), its commit count (or why `commits` is
  unread) and its `findings` by state
- the stories that went back, and the held ones, when `sent_back` isn't null
- the sprint's own findings, and whatever is `unreadable`
- the dispatch figures in `run_record`, and what the answer says about a record
  that is absent, capped, rotated or cut

Then draft the three sections from that Evidence:

- What went well, a list of lines
- What could we do better, a list of lines
- Change next: each line is one change to how the work is done, worded to stand
  alone as a backlog item's name. No line at all is a valid draft.

Show the draft and ask once (`references/seam-ask-user.md`):

- header: "Retrospective"
- question: "Write the retrospective as shown? Its Change next lines join the backlog as items, and it is never rewritten."
- options:
  - "Write it as shown (recommended) - write the retrospective and its items"
  - "Change - I'll say what to change"

A change is applied and the draft shown again, then the same ask. Nothing is
written until the user says to write it.
</step>

<step name="write">
Step 4. Write the payload to a scratch file with the Write tool: one JSON object
holding `went_well`, `do_better` and `change_next`, each Change next entry an
object with its `line`. Evidence is the script's, worked out and stored by the
write, and never rides the payload:

```
{"went_well": ["<line>"], "do_better": ["<line>"], "change_next": [{"line": "<one change>"}]}
```

Then:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" sprint retro-write --id <N> --payload <file>
```

On `ok:false`, print `detail` and `hint`, one line each, and end: that call
wrote nothing. On `ok:true`, print each item the answer says was made.

The run ends after the write.
</step>

</process>
