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

On `ok:false` with reason `release-version-unanswered`, a release was cut after
the sprint's review and no release is open: ask once, in plain prose with no
options, and end the turn on the question (`references/seam-ask-user.md`, the
open-ended arm): "What version is the next release? Type v then the number, such
as v1.2.0." Suggest none. Go on only with the next message's text, and make the
call again with it single-quoted:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" release-branch --version '<version>'
```

A text holding a single quote, a space or nothing, or, from this `--version`
call, an answer with reason `bad-version` or `release-branch-released`, is
refused: say its `detail` and ask again. On any other `ok:false`, print `detail` and `hint`, one line each, and
end: that call wrote nothing. On `ok:true`, switch only when the answer's
`on_branch` is false: run `git switch --no-overwrite-ignore '<branch>'` with the answer's `branch`
single-quoted, since git's default writes over an ignored local file the target branch
tracks, and if git refuses, print what git said and end. After a switch the records are the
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
and go on to what follows the write. Step 4a takes its links from that answer's
stored `record`.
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

Before the draft is shown, read the lessons of the other sprints' retrospectives:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" sprint lessons --id <N>
```

On `ok:false`, print `detail` and `hint`, one line each, and end: that call wrote
nothing. On `ok:true`, print each lesson with its `sprint`, its `lesson` position
and its `line`, and whatever the answer names as `unreadable`.

Then draft the three sections from that Evidence:

- What went well, a list of lines
- What could we do better, a list of lines
- Change next: each line is one change to how the work is done, worded to stand
  alone as a backlog item's name. No line at all is a valid draft.

For each Change next line, propose which earlier lesson it repeats, naming that
lesson's `sprint` and `lesson` from the answer above, or propose none. Show the
proposals with the draft.

Show the draft and ask once (`references/seam-ask-user.md`):

- header: "Retrospective"
- question: "Write the retrospective as shown? Its Change next lines join the backlog as items, and it is never rewritten."
- options:
  - "Write it as shown (recommended) - write the retrospective and its items"
  - "Change - I'll say what to change"

The same ask takes the user's yes or no on each proposed match, one question for
each, batched into the call within the seam's cap of four questions. The write question
takes one of the four, so with more than three proposed matches the matches go in
further calls of up to four questions each, the write question riding the last
call that has room and a call of its own when none has. Every proposed match is
asked before anything is written. Only a match the user confirms rides the payload. A change to the draft or to a proposal is
applied and the draft shown again, then the same ask. Nothing is written until the
user says to write it.
</step>

<step name="write">
Step 4. Write the payload to a scratch file with the Write tool: one JSON object
holding `went_well`, `do_better` and `change_next`, each Change next entry an
object with its `line`. An entry whose match the user confirmed also holds
`repeats`, the `sprint` and `lesson` of the lesson it repeats as step 3's answer
gave them, and an entry with no confirmed match holds none. Evidence is the
script's, worked out and stored by the write, and never rides the payload:

```
{"went_well": ["<line>"], "do_better": ["<line>"], "change_next": [{"line": "<one change>"}]}
```

An entry with a confirmed match:

```
{"line": "<one change>", "repeats": {"sprint": <its sprint>, "lesson": <its lesson>}}
```

Then:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" sprint retro-write --id <N> --payload <file>
```

On `ok:false`, print `detail` and `hint`, one line each, and end: that call
wrote nothing. On `ok:true`, print each item the answer says was made.
</step>

<step name="promote">
Step 4a. Promote the lessons that carry a link. A lesson is a Change next
entry, counted from 1 in the order the retrospective holds them, and it carries a
link when its entry holds `repeats`: the payload's entries when step 4 wrote, the
stored `record`'s `change_next` when step 2 found it written. A lesson with no
link gets no call, and a run with no linked lesson goes on to step 5. The model
never edits the rules file.

For each lesson with a link, name the commit whose diff shows the lesson, a commit
of one of the sprint's stories. A story's `range` comes from:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" story show --id <story>
```

and its commits from git's own log of that range. On a sent-back sprint, the
release branch's copy of one of those commits counts, found in git's log of that
branch. When no commit of the sprint shows the lesson, say so and make no call for
it. Otherwise:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" sprint promote --id <N> --lesson <position> --commit <commit>
```

The script tests only that the lesson's link names another sprint's lesson and
that the commit is one of the sprint's stories' own commits or, on a sent-back
sprint, a landed copy of one; it never reads the diff. The match the user
confirmed is what makes the lesson a rule, and the commit is its
citation. The script's test decides, and the user is not asked to confirm the diff. On
`ok:true`, print the answer's `rule`, and when `added` is false, say the lesson was
already a rule. On `ok:false`, print `detail`, say the lesson stays a backlog item,
and go on: a refused promotion never stops the close.
</step>

<step name="records">
Step 5. The sprint is still in review here, so a stop before or during this
commit is taken up by the next `/cad-next`. Read `planning.commit_docs`:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/config.mjs" get planning.commit_docs
```

Unless it is false, stage and commit the backlog and the sprint's `retro.json`,
by path, on the release branch. The message is `docs: retrospective for sprint
<N>`, and the protected-branch guard applies (`references/git-guard.md` rail 1).
When `git status --porcelain -- .planning/agile/backlog.md` prints a line that
starts `D ` (an earlier run staged the removal) or ` D` (not staged yet), the
write moved the old capture file: run this line, which stages the removal and
does nothing when it is already staged, and add the path to the
`git diff --cached --quiet` and `git commit` lines below, so its removal lands with the
backlog. Never add it to `git add`, which refuses a path gone from both the index
and the tree. Run this line only on that status, since it untracks a file still
on disk:

```
git rm --cached --quiet --ignore-unmatch -- .planning/agile/backlog.md
```

When `.planning/agile/rules.json` exists, add its path to the end of each path
list below, so a rule lands while the sprint is still in review and a resumed run
takes it up. The commands:

```
git add -- .planning/agile/backlog.json .planning/agile/sprints/<N>/retro.json
git diff --cached --quiet -- .planning/agile/backlog.json .planning/agile/sprints/<N>/retro.json
git commit -m "docs: retrospective for sprint <N>" -- .planning/agile/backlog.json .planning/agile/sprints/<N>/retro.json
```

Run the commit only when the `git diff --cached --quiet` line exits 1, which
means there is something staged. When it exits 0 there is nothing to commit: an
earlier run already committed the records, so make no commit. Any other exit is
git refusing, and so is a refused `git add` or `git commit`: print what git said
and end.

</step>

<step name="close">
Step 6. The retrospective is written and its records are committed, so the sprint
closes. An accepted sprint and a sent-back one close with the same call, which
refuses a close before the retrospective. It is the run's last write:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" sprint move --id <N> --to closed
```

On `ok:false`, print `detail` and `hint`, one line each, and end: that call
wrote nothing, and the next `/cad-next` takes the close up from here.
</step>

<step name="closed-commit">
Step 7. Unless `planning.commit_docs` is false, as step 5 read it, stage and
commit the closed sprint's record alone, by path, on the release branch. The
message is `docs: close sprint <N>`, and the protected-branch guard applies
(`references/git-guard.md` rail 1). Run the commit only when the
`git diff --cached --quiet` line exits 1:

```
git add -- .planning/agile/sprints/<N>/sprint.json
git diff --cached --quiet -- .planning/agile/sprints/<N>/sprint.json
git commit -m "docs: close sprint <N>" -- .planning/agile/sprints/<N>/sprint.json
```

If git refuses, print what git said and end, saying the closed record is
uncommitted and these lines commit it once git's problem is fixed: no later step
commits it.
</step>

<step name="report">
Step 8. The sprint's number, that it is closed, the items its Change next lines
became (each with its ID), the rules promoted and the lessons whose promotion was
refused or had no commit to cite, and the commits made.

The run ends here. It starts no refinement and no sprint planning, and reads no
other workflow file.
</step>

</process>
