<purpose>
The sprint's review: show what the sprint delivered and ask whether it is accepted. An
accepted sprint is merged into the release's branch. One that isn't goes back or is fixed.

It is handed the sprint's number, N below. Scripts make every write to the records, and one
call shows the sprint: open no record yourself. On an `ok:false` that no step names, print
`detail` and `hint` and end. When git refuses a switch or a commit, print what it said and
end: the next step would read the wrong branch. Every `git switch` here carries `--no-overwrite-ignore`, which
keeps git from writing over an ignored local file the branch tracks.

Two parts are read when a run gets there: `review-landing.md` sends a sprint back, and
`review-fix.md` fixes it. When the conversation is compacted, read this file again, and the
part you were in.
</purpose>

<process>

<step name="standing">
Where does it stand? A run may have stopped halfway:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" sprint standing --id <N>
```

- **`no-outcome`:** start at the next step.
- **`accepted-not-merged`:** the user accepted it, and the merge didn't finish. Don't show it
  or ask again. When `git rev-parse -q --verify MERGE_HEAD` prints a commit, a merge is open:
  list the paths from `git diff --name-only --diff-filter=U`, say to settle, stage and commit
  them, and end. Otherwise switch to the answer's `branch` and go to the accepted step, from
  its commit.
- **`sent-back-not-landed`:** Read
  `${CLAUDE_PLUGIN_ROOT}/cadence-core/workflows/review-landing.md` and go to its step for the
  answer's `next`.
- **`finished`:** say that the review is done and the retrospective is next, and end.
</step>

<step name="open">
```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" sprint show --id <N>
```

`record.branch` is the sprint's branch. When it is empty, say that the sprint has none and
end. Switch to it when HEAD isn't there (`git branch --show-current`), end if git refuses,
and after a switch make the call again. Then, by `record.status`:

- `building`: start the review.

  ```
  node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" sprint move --id <N> --to in-review
  ```
- `in-review`: go on.
- anything else: say what it is, and end.
</step>

<step name="sprint-diff">
Every run comes through here before the sprint is shown, one that was picked up again too.

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/config.mjs" get review.triggers.diff.when review.triggers.diff.gate planning.commit_docs
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" sprint review --id <N>
```

**Is there one to do?** With the gate `off`, no. With `when` at `phase_end`, yes. With any
other value the build reviewed each story, so no, unless the gate is `blocking` or
`adjudicated` and a done story that made commits has no `diff` review of this sprint in its
`fires` (one whose `phase` is `agile/sprints/<N>/sprint.json`). That story was built under
the other setting: say which, and do the sprint's review.
A gate of `deferred`, from an older config, counts as `blocking`.

**What it covers.** In the project, from `git merge-base '<the release's branch>' '<the
sprint's branch>'` to the sprint's tip. Read
`${CLAUDE_PLUGIN_ROOT}/cadence-core/references/release-branch.md` for the first name, but
don't switch. For each repository in the answer's `ranges`, a review of its own there, with
`--repo <dir>`, from the oldest `first` to the newest `last` in that repository's history.

**Has it been done?** Look in `.planning/agile/sprints/<N>/sprint.json.records/` for this
range, with both ends as `git rev-parse --short=16` prints them there:

- `ADJUDICATION-diff-<base>-<head>.json`: it is settled.
- `REVIEW-diff-<base>-<head>.md` alone: it ran and wasn't settled. Go on from it, at the gate.
- neither: fire `diff` as a sprint's review, as
  `${CLAUDE_PLUGIN_ROOT}/cadence-core/references/review-triggers.md` says.

**At the gate, nothing is fixed here.** A fix to a finished sprint is a story of its own, so
that it is planned, checked and reviewed like the rest. The user can override a finding, and
every other `blocker` or `high`, and any finding they pick to fix, stays open: leave the
review file as it is and write no record and no receipt. The sprint can't be accepted while
one is open. When nothing is left open, record the review as usual.
</step>

<step name="show">
Make the `sprint review` call again when a review ran, and print the sprint from that answer
alone:

- The sprint's number and status, and each backlog item's `done_when` lines.
- Each story: its ID, what it delivers, its status, and each acceptance line with its
  ruling and what the check showed. When `acceptance.result_text` isn't empty, print it
  whole. Say when a story is held, and why, and when it made no commit.
- The reviews of each story and of the sprint: the trigger, the range, the repository when it
  isn't this one, and each finding with its severity, file, line, claim and `mark`. Say `open` for one that still stands,
  what fixed a `fixed` one, and that the user let an `overridden` one stand. An advisory
  review's findings were raised and never judged, so don't call them open or fixed. Leave out
  the findings of a review marked `replaced`, and say how many there are. A story with no
  review has none: don't say nothing was found.
- Each entry of `unreadable`: what couldn't be read, and why.
</step>

<step name="ask">
The sprint can't be accepted when:

- `not_done` names a story: name each one, and say when it is held;
- a `blocker` or `high` of the sprint's own review is `open`, or a finding the user picked to
  fix: name them;
- a settled review of this range is in `unreadable` with the gate `blocking` or
  `adjudicated`: say that repairing or removing that file lets the next run review it again,
  and end.

In the first two, go to the not-right step. Otherwise ask, with none recommended
(`references/seam-ask-user.md`):

- header: "Review"
- question: "Is sprint {N} accepted, or is something not right? Nothing more is written until you answer."
- options:
  - "Accepted - the sprint is what I wanted"
  - "Something isn't right - I'll say what"
</step>

<step name="accepted">
1. Record it:

   ```
   node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" sprint outcome --id <N> --to accepted
   ```

2. Unless `planning.commit_docs` is false, commit the records on the sprint's branch, under
   the protected-branch guard (`references/git-guard.md`, rail 1). The merge reads the
   outcome from this commit. With nothing changed there, go on without one:

   ```
   git add -- .planning/agile/sprints/<N>/ .planning/agile/stories/
   git commit -m "docs: review sprint <N>" -- .planning/agile/sprints/<N>/ .planning/agile/stories/
   ```

3. Get onto the release's branch, as `references/release-branch.md` says, and merge:

   ```
   node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" sprint merge-back --id <N>
   ```

**`collision`:** both branches changed the same lines. Print `files`. They are settled on the
sprint's branch, where the script combines the backlog itself. Switch there, then:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" sprint catch-up --id <N>
```

With `open: true`, the merge is open and each path in its `files` is for the user. Report each
`renumbered` item now, as below, because the merge that follows won't know it. Say to
settle them, stage them and commit, not to touch the backlog, which is settled and staged,
and then to run `/cad-next`. With `merged: true`, nothing else clashed, so make the switch and
the `merge-back` call once more.

**`records-collision`:** both branches changed the same record differently, such as an item's
done-when lines. Print `detail` and `hint`. The user says which side is right.

When any of this stops, abort nothing. `/cad-next` goes on from here once what was named is
settled.

**Report** that sprint N is accepted, the merge commit, or that there was nothing left to
merge, and each `renumbered` item as `BL-<old> is now BL-<new>`. When the answer to the show
step had `ranges`, say that the commits in those repositories stay on the branch they are on
there, with the repository and the stories. The sprint's branch is kept, and the
retrospective is next. The run ends.
</step>

<step name="not-right">
After "Something isn't right", ask what, in one open question, and end the turn. When the
run came here without that answer, what stands is already named: ask what else there is,
which can be nothing. Then ask, with none recommended, whatever the user's words seem to
choose:

- header: "Not right"
- question: "Send sprint {N} back, or fix it inside the sprint? Nothing is written until you answer."
- options:
  - "Send it back - the stories you're satisfied with land on the release branch, the rest return to the backlog as ready, and the sprint ends"
  - "Fix it inside the sprint - a fix story is added, and the sprint stays open until it's accepted"

When a story is held, say in the question which and why, that it isn't built while it is
held, that `agile.mjs story unhold --id <story>` lifts the hold once its reason is settled,
and that sending the sprint back takes it out so it can be split.

- **Send it back:** Read `${CLAUDE_PLUGIN_ROOT}/cadence-core/workflows/review-landing.md` and
  start at its first step.
- **Fix it inside:** Read `${CLAUDE_PLUGIN_ROOT}/cadence-core/workflows/review-fix.md` and
  follow it.
</step>

</process>
