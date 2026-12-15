<purpose>
The agile path's sprint review, the body of `/cad-next`'s `review` arm. It is
handed the sprint number the `step` call answered, written N below. The run
switches to the sprint's branch, moves a building sprint to in-review once, with
`review.triggers.diff.when` at `phase_end` fires one diff review over the sprint's
branch, shows what the sprint delivered from one read-only call and asks whether
it is accepted. Every call runs in the main tree, on the sprint's branch until a step
switches to the release branch or a landing branch, and a script makes every write. It starts by asking where the sprint's review stands, so a run that
stopped after the outcome was recorded is taken up again from where it stopped.
</purpose>

<process>

<step name="standing">
Step 0. Where the review stands (D-26). The first call, which writes nothing:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" sprint standing --id <N>
```

On `ok:false`, print `detail` and `hint`, one line each, and end. The run acts on the
answer's `standing` and never on its own reading of a record, a branch or the landing
file.

- `no-outcome`: go on to step 1, with nothing changed there.
- `finished`: say that sprint N's review has finished and that the retrospective is
  next, and end with nothing written.
- `accepted-not-merged`: say that sprint N was accepted and that its merge didn't
  finish. The user already accepted, so the run doesn't show the sprint again, fires
  no review, asks nothing and doesn't call `sprint outcome` again. Then make these, in
  this order, each after the one before it passed:
  1. Test for an open merge before anything else, with `git rev-parse -q --verify
     MERGE_HEAD`. When it prints a commit, step 5's catch-up merge is still open: say the
     collision isn't settled yet, print what `git diff --name-only --diff-filter=U` lists,
     and end. The run aborts nothing and commits nothing, since the open merge holds the
     script's backlog and may hold the user's work.
  2. Run `git branch --show-current`. When HEAD isn't on the answer's `branch`, run
     `git switch --no-overwrite-ignore '<branch>'` with the branch single-quoted, and if
     git refuses, print what git said and end. Every `git switch` in this file carries
     the flag, since git's default writes over an ignored local file the target branch
     tracks.
  3. Read `planning.commit_docs` as step 5's call 2 does. Unless it is false, run
     `git status --porcelain -- .planning/agile/sprints/<N>/ .planning/agile/stories/`.
     When it prints anything, make step 5's call 2 commit, `docs: review sprint <N>`,
     with its three lines and under its guard. When it prints nothing, make no commit.
  4. Make step 5's calls 3 and 4, the release-branch call and its switch and then
     `sprint merge-back --id <N>`, with that step's refusals and its report.
- `sent-back-not-landed`: say that sprint N was sent back and that its landing didn't
  finish, name the answer's `next`, and go into step 7 from there. The user already
  chose, so the run shows nothing again and doesn't ask which choice. Every later call,
  switch, commit and report is step 7's and step 7a's as written, and the run calls
  `sprint outcome` nowhere. Where those steps read the start's answer, a resumed run
  reads this answer's `landing` (`landing_branch`, `landing_base`, `going_back`,
  `accepted`) and its `release_branch`. Wherever the arm makes the suite call, an answer
  of `suite-failed` or `suite-killed` goes to step 7b, and a finish that answers
  `collision`, `release-moved` or `sprint-branch-moved` goes to step 7c, as in any run
  (D-35). By `next`:
  - `landing-start`: no landing is started, whether none ever was or one was dropped
    (D-35), which read the same. Switch to the answer's `branch` when HEAD isn't on it.
    Unless `planning.commit_docs` is false, run the `git status --porcelain` line of the
    accepted arm, and make step 7's call 2 commit only when it prints anything. Then make
    step 3's `sprint review --id <N>` call, which this run never made, and print nothing
    from it, since the user has seen the sprint. Keep its answer's `stories`, `not_done`
    and each story's `held`: step 7d's ask and step 7's question for the stories read them.
    On `ok:false`, print `detail` and `hint`, one line each, and end. Then go to
    step 7d's both-choices ask, since the user's choice after a drop is still owed, and
    go on from there.
  - `landing-pick`: `git switch --no-overwrite-ignore '<landing_branch>'` when HEAD isn't on it, then
    `landing-pick`, and on with the suite call and the calls after it. A pick that
    answers `collision` goes to step 7a, as in any run.
  - `landing-pick-settled`: `git switch --no-overwrite-ignore '<landing_branch>'` when HEAD isn't on it. When
    `git rev-parse -q --verify CHERRY_PICK_HEAD` prints a commit, a cherry-pick is open:
    say the collision isn't settled yet and end, aborting nothing, since the open pick
    may be the user's work. When HEAD is the `landing_base`, nothing is settled yet, as
    a held fix and an open pick the agent left both put the branch back there: say so,
    fire nothing, and make the plain `landing-pick`, whose `collision` answer goes to
    step 7a as in any run. Otherwise fire the `diff` trigger as step 7a fires it for an
    agent's fix, with its gate handling: a sprint's fire with `landing_base` as `base_ref`
    and HEAD as `head_ref`, unless that fire's settled record for that base and head is
    already in the sprint's records folder, tested as step 2a tests one. Then
    `landing-pick --id <N> --settled`, the suite call, and on.
  - `landing-suite`: `git switch --no-overwrite-ignore '<landing_branch>'` when HEAD isn't on it, then
    `landing-suite`, and on to step 7's call 5.
  - `landing-finish`: `git switch --no-overwrite-ignore '<release_branch>'` when HEAD isn't on it, then
    `landing-finish`, step 7's records commit and its report.
  - `records-commit` (D-33): the finish ran and what it carried isn't committed. `git
    switch --no-overwrite-ignore '<release_branch>'` when HEAD isn't on it, then step 7's
    call 6 as written, the agile folder by path with the message `docs: send sprint <N> back` and under the same
    guard, then a report of what the answer holds: that the records are committed and the
    sprint's branch is deleted, with no story lists and no merge commit, since no finish
    ran in this run. The run makes no landing call here and reads no landing file. A
    commit git refuses prints what git said and ends.

The run settles no collision itself. It ends after the merge and starts no other step.
</step>

<step name="branch">
Step 1. One call, which writes nothing:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" sprint show --id <N>
```

On `ok:false`, print `detail` and `hint`, one line each, and end. The answer's
`record.branch` is the sprint's branch. When it is empty, say in one line that
sprint N records no branch, and end.

Run `git branch --show-current`. When HEAD isn't on that branch, run
`git switch --no-overwrite-ignore '<branch>'` with the branch single-quoted, and if git refuses, print
what git said and end. After a switch the records are the sprint branch's, so
make the `sprint show` call again and read `record.status` from that answer.
</step>

<step name="move">
Step 2. Act on the sprint's `record.status`:

- `building`: move it, once:

  ```
  node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" sprint move --id <N> --to in-review
  ```

  On `ok:false`, print `detail` and `hint`, one line each, and end.
- `in-review`: make no move. A run started again after the move finds the sprint
  here and goes on to step 3.
- any other status: say in one line that sprint N is that status and has no
  review to show, and end.
</step>

<step name="sprint-diff">
Step 2a. The sprint's diff review. Read the key and its gate:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/config.mjs" get review.triggers.diff.when review.triggers.diff.gate
```

At `phase_end` the run fires one `diff` review over the sprint's branch now, before
the sprint is shown. At any other value, `null` included, it fires nothing, says
nothing and goes on to step 3: at `per_plan` the build fired each story's review,
unless the key was changed after the build (below). Risk reviews are not fired here,
they stay per story in the build. The run makes no fix here either: a fix the
review calls for is a fix story.

**A key changed after the build.** At a value other than `phase_end`, with the gate
read above at `deferred`, `blocking` or `adjudicated` (`off` and `advisory` leave no
record to test), the run makes one more check before it skips. It makes step 3's call
below, which writes nothing, and looks at each story in `stories` that isn't in
`not_done` and whose `no_commit` is false. When any of them has no `diff` fire of this sprint in its
`fires`, it was built at `phase_end` and no review of its own covers it, so the run
fires the sprint's review as at `phase_end`, over the same range, and says in one line
which stories had none. A story's records folder holds the fires of every sprint it
passed through, so a `diff` fire counts only when its `phase` is
`agile/sprints/<N>/sprint.json`, and a story rebuilt here whose `diff` fires name
another sprint or none has none. When every one has a `diff` fire of this sprint, it
skips as above.

**The range** is the sprint's start to its tip. The release branch's name:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" release-branch
```

On `release-version-unanswered` (a release was cut while this sprint waited), ask
for the next version and make the call again with it, exactly as `next.md`'s
`refinement` arm does. The answer's `branch` is the release branch, and the
sprint's branch is the `record.branch` step 1 read. Then, with both names single-quoted:

```
git merge-base '<release branch>' '<sprint branch>'
git rev-parse '<sprint branch>'
```

The first line prints the base, the commit the sprint's branch was made at, and the
second the head, the sprint branch's tip. The discriminator is `<short base>-<short
head>` at every gate, `deferred` included, as a story's `diff` is named, each end as
`git rev-parse --short=16` prints it.

**A review that already settled** isn't fired a second time over the same range. A
run started again tests, before the fire, that the fire's settled record for that
base and head is in the sprint's records folder,
`.planning/agile/sprints/<N>/sprint.json.records/`, and reads nothing in it:

- `blocking` and `adjudicated`: `ADJUDICATION-diff-<short base>-<short head>.json`.
- `deferred`: the fire's queue member, `DEFERRED-diff-<short base>-<short head>.json`.

The gate for this test is the `review.triggers.diff.gate` read above, and `off`
fires nothing. `advisory` leaves no record, so it fires again. At `blocking` and
`adjudicated` the queue member a fire that held the sprint left for that base and
head (below) stops a second fire too: the sprint is still held by what it lists, so
the run goes on to step 3, and then to "something isn't right".

**The fire** is the `diff` trigger as `references/review-triggers.md` states it, a
sprint's fire: `--sprint <the sprint's file>` alone wherever a call takes a scope,
with no `--story`, and the sprint's file is
`.planning/agile/sprints/<N>/sprint.json`. The refs `{base_ref, head_ref}` are the
base and head above. The gate comes from the fire's own resolve, and `off` fires
nothing. Its records go to the sprint's own records folder, and step 3's read lists
them under the sprint.

**A gate that asks for a fix.** The gate acts as `references/triage-gate.md` routes
it, with one difference: the review run never makes the fix itself (D-13, D-31). When
a blocking fire fails, or the user picks findings to fix under `adjudicated`, the
fire holds the sprint, and the run does this before it goes on:

1. It writes the findings that hold the sprint to the sprint's records (D-38), as
   the fire's queue member. Make the run's scratch directory, keep the printed path
   as a literal, and write the findings to a file in it as their reviewers returned
   them, `{ "findings": [...] }`:

   ```
   D="$(mktemp -d "${TMPDIR:-/tmp}/cad-XXXXXX")" && case "$D" in (*[!A-Za-z0-9._/-]*) echo "scratch-unsafe: $D" >&2; exit 1;; esac && echo "scratch dir: $D"
   ```

   ```
   node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/planning.mjs" deferred record --sprint <the sprint's file> --trigger diff --discriminator <short base>-<short head> --base <base> --head <head> --payload <the scratch directory>/sprint-diff-findings.json
   ```

   It is a queue member and no adjudication record, because that record refuses a
   surviving `blocker` or `high` that has no fix commit, fix file or override, and
   none of the three exists until the fix story is built. On `ok:false`, print
   `detail` and `hint`, one line each, and end.
2. It goes on to step 3. The read lists the member's findings under the sprint with
   the mark `deferred`, and step 4 names them as open.

The next review fires again over the sprint's new range and settles that range only.
The member this fire wrote stays in the queue, and step 3 keeps listing it as
`deferred`, until a later fire rules it (below) or the sprint is sent back, and `/cad-land`
stops on it until then.
An override the user gives under a blocking gate is recorded as that gate's own file
states, and the review goes on to its ask.

**A later fire rules what an earlier one held** (D-38). At `blocking` and `adjudicated`,
once the fire over the sprint's present range has settled without holding the sprint,
because its gate passed or the user picked nothing to fix, the run rules the members
earlier fires left, before step 3's call. At any other gate, or when the present fire
held the sprint, it rules none.

1. Name them:

   ```
   node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/planning.mjs" deferred list
   ```

   Each entry of `members` whose `path` is in the sprint's records folder and whose
   discriminator is not the present range's is one. The run opens its file for the
   findings it rules, as the queue's triage does.
2. Rule each one at the member's own trigger, discriminator, round, base and head:

   ```
   node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/planning.mjs" adjudication --sprint <the sprint's file> --trigger diff --discriminator <the member's discriminator> --base <the member's base> --head <the member's head> --payload <the scratch directory>/sprint-diff-ruled.json
   ```

   Pass `--round <the member's round>` when it is not 1. This is the later triage of a
   queue member that step 5 of `references/review-triggers.md` names, with the payload
   and the receipts as `references/review-record.md` states them, and `--sprint` alone,
   with no `--story`. The record supersedes its member.

A finding the fix story closed is ruled `survived` with `fix_commit` naming the commit on
the sprint's branch, made after the held fire's head, that closed it. A finding that
proved wrong is ruled `refuted` with its counter-evidence. When the run can name neither
for a finding, it writes no record for that member, says which finding is still unruled,
and goes on: the member stays in the queue. The run makes no fix here: the narrowed round
and the fix dispatch a queue's triage can lead to are never taken in the review run
(D-13, D-31), and a finding that still stands is the present fire's to hold. Step 3's
read then lists a settled finding once, from its record, as `fixed` with its commit.
On `ok:false` from either call, print `detail` and `hint`, one line each, and end.
</step>

<step name="show">
Step 3. One call, which writes nothing:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" sprint review --id <N>
```

On `ok:false`, print `detail` and `hint`, one line each, and end. Print the
sprint from this answer alone: the model opens no record file itself, and works
nothing out from the backlog or the story files.

- The sprint's number, its status and its review outcome.
- The `done_when` lines, under the backlog item each entry names, in the
  answer's order.
- Each story in `stories`, in the answer's order: its ID, what it `delivers`
  and its `status`. Under it, each line of `acceptance.lines` with its `ruling`
  and what its check `showed`. A line with no ruling has no result yet, and when
  `acceptance.result_text` isn't empty, print that text whole, since the lines
  didn't pair with it. Then its `held` reason when it isn't empty, and that the
  story has the no-commit mark when `no_commit` is true.
- The stories in `not_done`, named together, as what the sprint doesn't deliver
  as it stands.
- Each story's `fires`, and `sprint_fires` for the sprint's own: the `phase`
  it names, which is the sprint it came from, then the trigger,
  discriminator and round, the `range`, and how many findings it `raised`. Under
  each, every finding with its file and line, its severity and its claim, and
  its `mark`. Beside `survived`, say so when the finding is `downgraded` or
  `overridden`, and beside `fixed`, name its `fix_commit` or `fix_file`. A finding of
  `sprint_fires` marked `deferred` is printed as open, with the `range` of the fire
  that raised it. A fire whose `source` is `advisory` is an advisory review's: it has
  no ruling and no range, so print its findings as raised and not ruled on, and never
  call them open or fixed. A story
  with no fires has no review record: say that, and never that it had no
  findings.
- Each entry of `unreadable`, with its story (the sprint's own when the story is
  empty), its path and its detail, as something that could not be read. A review
  with no recorded outcome is printed as one that ran and was never settled.
</step>

<step name="ask">
Step 4. Ask once after the sprint is shown, through the ask-user seam
(`references/seam-ask-user.md`), with no option recommended. Before the ask,
nothing has been written but the move to in-review and the records the sprint's own
diff review wrote. Step 3's answer and step 2a decide whether to ask:

- When its `not_done` names any story, make no ask. Name those stories, say
  sprint N can't be accepted as it stands, and go to "something isn't right"
  in step 6.
- When the gate is `blocking` or `adjudicated` and step 2a's fire held the sprint,
  or found the queue member an earlier fire left for this range, make no ask. Name
  that member's findings as open, say sprint N can't be accepted while they stand,
  and go to "something isn't right" in step 6, where fixing them inside the sprint
  is a fix story. At `deferred` a member found for this range means the fire settled,
  and the ask goes ahead.
- When the gate is `blocking` or `adjudicated` and step 3's `unreadable` names the
  settled record step 2a's test found for this base and head, make no ask. Name that
  file and its detail, say the review of that range has no ruling that reads, so sprint
  N can't be accepted yet, and say that repairing or removing the file lets the next
  run fire the review again. End with nothing written. This doesn't go to "something
  isn't right", since there is no finding to send back or fix. At `deferred`,
  `advisory` and `off` the ask goes ahead.
- Otherwise ask:
  - header: "Review"
  - question: "Is sprint {N} accepted, or is something not right? Nothing more is written until you answer."
  - options:
    - "Accepted - the sprint is what I wanted"
    - "Something isn't right - I'll say what"
</step>

<step name="accepted">
Step 5. On "Accepted", the sprint lands on the release branch. Make these calls,
in this order, each after the one before it passed.

1. Record the outcome:

   ```
   node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" sprint outcome --id <N> --to accepted
   ```

2. Read `planning.commit_docs`:

   ```
   node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/config.mjs" get planning.commit_docs
   ```

   Unless it is false, stage and commit the sprint's folder and the stories
   folder, by path, on the sprint's branch. The message is `docs: review sprint
   <N>`, and the protected-branch guard applies (`references/git-guard.md`
   rail 1). This commit holds the move to in-review as well as the outcome, and
   the merge in call 4 reads the sprint's record from it:

   ```
   git add -- .planning/agile/sprints/<N>/ .planning/agile/stories/
   git diff --cached --quiet -- .planning/agile/sprints/<N>/ .planning/agile/stories/
   git commit -m "docs: review sprint <N>" -- .planning/agile/sprints/<N>/ .planning/agile/stories/
   ```

   Run the commit only when the `git diff --cached --quiet` line exits 1, which
   means there is something staged. When it exits 0 there is nothing to commit:
   an earlier run of this step already committed the outcome, so go on to call 3
   with no commit. Any other exit is git refusing.

3. Find the release branch and switch to it:

   ```
   node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" release-branch
   ```

   On `release-version-unanswered`, ask for the next version and call again with
   it, as the range's call above does. The answer's `branch` is the release
   branch. Run `git switch --no-overwrite-ignore '<that branch>'`
   with the branch single-quoted.

4. Merge the sprint back:

   ```
   node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" sprint merge-back --id <N>
   ```

On `ok:false` from any call, or when git refuses the switch or the commit, print
`detail` and `hint`, one line each (what git said, for git), and for a
collision each path in `files`, and end, unless the answer is merge-back's `collision`,
which goes on to the route below after that print. Retry nothing, abort nothing and
resolve nothing. Once what the answer names is settled, `/cad-next` takes the sprint
up again.

**A merge-back that answers `collision`**. The collision is settled on the sprint's
branch, where the script supplies the backlog and no one else touches it. The route puts no
question to the user, settles no file itself (D-20) and makes no `sprint outcome` call,
since the outcome is recorded. Make these, in this order, each after the one before it
passed:

1. Switch to the sprint's branch, `record.branch` from step 1 or the standing answer's
   `branch` in a run taken up again, single-quoted:

   ```
   git switch --no-overwrite-ignore '<the sprint's branch>'
   ```

2. Bring the release branch in:

   ```
   node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" sprint catch-up --id <N>
   ```

On `ok:false`, or when git refuses the switch, print `detail` and `hint`, one line each
(what git said, for git), and end. On `ok:true` with `open` true the merge is open: print
each path in the answer's `files`, and for each item in `renumbered` the line `BL-<old> is
now BL-<new>` (D-32). Say that the backlog is already settled and staged and isn't to be
edited, that the listed files are settled, staged and committed with `git commit`, and
that `/cad-next` then takes the sprint up again. On `ok:true` with `merged` true nothing
else collided and the merge is made: print the same `renumbered` lines, and say that
`/cad-next` takes the sprint up again. With neither, print the answer's `detail`. The run
ends here, aborts nothing and starts no other step.

On `ok:true`, report: the sprint's number, that it was accepted, the release
branch, the merge commit the merge-back answer names in `commit` (when it is
null, that there was nothing left to merge), and that the retrospective is the
sprint's next step. When the answer's `renumbered` lists items, print one line for
each: `BL-<old> is now BL-<new>`, its number on the sprint's branch and its new
one. When it lists none, print nothing about it. The sprint's branch is not
deleted. The run ends here and starts no other step.
</step>

<step name="not-right">
Step 6. The sprint can't be accepted as it stands. The run gets here from "Something
isn't right" in step 4, from step 4's naming of stories that aren't done, and from
step 4's naming of the findings the sprint's diff review holds. All of them go to the
one ask below. Step 4 is the only way in: a later review of a sprint that came back
from a fix is asked step 4's ask like any other, and comes here only by one of those
three.

What isn't right is the user's to say, in their own words. After "Something isn't
right" the run asks what in one open question and ends the turn. Where step 4 sent the
run here with no ask, the stories or findings it named are already said, and the
question asks what else, which may be nothing. The run takes those words as they are
and decides nothing from them.

Then ask once, through the ask-user seam, with no option recommended:

- header: "Not right"
- question: "Send sprint {N} back, or fix it inside the sprint? Nothing is written until you answer."
- options:
  - "Send it back - the stories you're satisfied with land on the release branch, the rest return to the backlog as ready, and the sprint ends"
  - "Fix it inside the sprint - a fix story is added, and the sprint stays open until it's accepted"

**A held story is named in the ask.** When a story in step 3's `stories` has a
`held` reason, the question says, before the two options, which story is held, that it
can't be built in this sprint while it is held, that `story unhold --id <story>` lifts a
hold whose fix needs no split once that fix is made, and that only a send-back takes it
out of the sprint.
Both options are still offered, and fixing inside stays a choice the user can make.

**The ask is made every time** (D-19), at every way into this step, and the run never
picks for the user. It asks even when the user's words already seem to name one of the
two, and no setting, no earlier answer and no default answers for the user.

"Send it back" goes to step 7 and "Fix it inside the sprint" goes to step 8.
</step>

<step name="send-back">
Step 7. Send it back. The sprint goes through the landing's four calls, in
phase 5's order, and the run switches branches between them from each answer, since
no call checks one out. The run moves no story and edits no record itself: the finish
does both.

**Which stories.** The user names the stories that aren't right, by their IDs from what
step 3 showed. The run asks for them in one open question and ends the turn. The
question lists by ID each story in step 3's `stories` that isn't in `not_done`, asks
which of those aren't right, and says that every story in `not_done` goes back
whatever the answer. None is an answer only when `not_done` names a story, since a
send-back needs one story going back. Every story in step 3's `not_done` is always
among them. An ID the sprint doesn't list is named back to the user and asked for
again, and nothing is written until the list stands.

Make these calls, in this order, each after the one before it passed:

1. Record the outcome:

   ```
   node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" sprint outcome --id <N> --to sent-back
   ```

2. Commit it as step 5's call 2 does, on the sprint's branch: read
   `planning.commit_docs`, and unless it is false, stage and commit the sprint's
   folder and the stories folder, by path, with the message `docs: review sprint
   <N>`, under the protected-branch guard. The landing reads the committed record
   (D-10), so this commit comes before the start.
3. Start the landing, with every ID the user named and every story in `not_done`:

   ```
   node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" sprint landing-start --id <N> --back <the IDs, comma separated>
   ```

   Print the answer's `going_back`, every story going back, naming apart any the user
   didn't name (the script added it because it builds on one going back), and its
   `accepted`.
4. Unless the answer's `nothing_to_land` is true, pick and prove the landing branch.
   With `nothing_to_land` true the run makes no pick and no suite call, and goes to
   call 5. Switch to the landing branch the start's answer names in `landing_branch`,
   with the branch single-quoted:

   ```
   git switch --no-overwrite-ignore '<landing_branch>'
   ```

   ```
   node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" sprint landing-pick --id <N>
   ```

   ```
   node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" sprint landing-suite --id <N>
   ```

   A pick that answers `collision` goes to step 7a. When step 7a's fix ends in a
   settled pick, the run goes on from this call's suite call. A suite call that answers
   `suite-failed` or `suite-killed` goes to step 7b (D-35).
5. Switch to the release branch the answer names in `release_branch`, then finish:

   ```
   git switch --no-overwrite-ignore '<release_branch>'
   ```

   ```
   node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" sprint landing-finish --id <N>
   ```

   A finish that answers `collision`, `release-moved` or `sprint-branch-moved` goes to
   step 7c (D-35). One that answers `records-collision`, an agile file both branches changed (D-30), prints its `files` and
   ends, as the refusals below say.

6. The records. Unless `planning.commit_docs` is false, stage and commit the agile
   folder, by path, on the release branch, with the message `docs: send sprint <N>
   back`, under the protected-branch guard (`references/git-guard.md` rail 1). The
   finish carries every agile file the sprint's branch changed, so the
   commit takes the whole folder and not only the sprint's and the stories' folders.
   Run the commit only when the `git diff --cached --quiet` line exits 1:

   ```
   git add -- .planning/agile/
   git diff --cached --quiet -- .planning/agile/
   git commit -m "docs: send sprint <N> back" -- .planning/agile/
   ```

**Refusals.** On `ok:false` from any call but a pick's collision, a suite call's
`suite-failed` or `suite-killed` and a finish's `collision`, `release-moved` or
`sprint-branch-moved`, or when git refuses a switch or the commit, print `detail` and `hint`, one line each, and each path in
`files` when the answer lists them, as the finish does for a file both branches
changed (D-30), and end. Every ending of this step
that isn't its report says one more sentence: `/cad-next` takes the landing up from
there once what the answer names is settled.

**The report.** The stories that landed and the merge commit the finish names in
`commit`. The stories that went back, and that they wait at the top of the backlog as
ready. A held story is named as held, with refinement as where its hold is settled. When the
answer's `renumbered` lists items, print one line for each: `BL-<old> is now
BL-<new>`, its number on the sprint's branch and its new one. When it lists none,
print nothing about it. When the answer's `left_behind` names members, print one line for
each: those findings were about the sprint's branch, which is gone, and didn't come onto
the release branch. A member whose discriminator starts with the landing's short base
(step 7a's noted base, or the standing answer's `landing_base`) is the exception: its
fire covered the picks, which landed, so say that, and that its file is now in
`.planning/agile/sprints/<N>/sprint.json.left-behind/`. That the sprint's branch is deleted.
That the sprint stays in review as sent back, and that the
retrospective is its next step (D-22). The run ends here and starts no other
step (D-06).
</step>

<step name="collision">
Step 7a. A pick answered `collision`. The pick has aborted, so the landing
branch is at its base and HEAD is on it. Print the answer's `files`, then ask once,
through the ask-user seam, with no option recommended:

- header: "Collision"
- question: "The landing's picks and the release branch both changed the same lines in these files. Who fixes it?"
- options:
  - "An agent - it cherry-picks the landing's picks, settles those files and commits"
  - "I will - you get the git lines to redo the picks by hand"

The run settles no file itself and never resolves a conflict in the main session. It
offers no third option, such as sending the colliding story back.

**An agent.** Note `git rev-parse HEAD`, the landing's base. Make the run's scratch
directory with step 2a's `mktemp` line, unless step 2a made one, and keep the printed
path as a literal. Write a plan of one task to `<the scratch directory>/landing-plan.md`
with the Write tool:

```markdown
# Landing collision: sprint <N>

files:
  - <each path in the answer's files>
  - any file a later pick stops on

### Task 1: Settle the landing's picks

- **Files:** <each path in the answer's files>, and any file a later pick stops on
- **Action:** On the branch `<landing_branch>`, where HEAD is, cherry-pick these commits in this order with `git cherry-pick -x`, pick by pick, one per line: <each pick of step 7's start answer, taking its `accepted` entries in the answer's order>. Every pick has to end up on the branch: a pick that leaves nothing to commit is still committed, as an empty commit with `git commit --allow-empty --no-edit`, and never skipped. The pick collides in the files above, and a later pick may stop on other files: settling those is this task too. Settle them so each side's change stands, `git add` them, continue the cherry-pick until every pick is in, and commit. Change nothing else.
- **Verify:** `git rev-parse -q --verify CHERRY_PICK_HEAD` prints nothing and `git status --porcelain --untracked-files=no` prints nothing.
```

Resolve the executor with the sprint alone, relay each `warnings[]` entry once for the
run, and dispatch the `agent_type` it returns as `references/seam-spawn-agent.md`
states.

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/route.mjs" resolve --role cad-executor --sprint <the sprint's file>
```

The prompt follows build.md's executor prompt, with the sprint and no story, and it
opens by saying what it is, a landing-collision dispatch. In this order:
"Landing-collision dispatch: sprint <N>, no story."; project `CLAUDE.md` if present; the `surfaces` the
resolve answered, verbatim; with `testing.scope` set, the line "A testing policy is
active."; the plan by its absolute path, `<the scratch directory>/landing-plan.md`; the
sprint's file; the report path `<the scratch directory>/landing-report.md`; the commit
scope `<N>-landing`; and the mode line "Sequential executor on the normal working tree."

Once it is back, run `git rev-parse -q --verify CHERRY_PICK_HEAD`. A commit means a cherry-pick is
still open: run `git cherry-pick --abort`, which leaves any pick the agent finished on
the branch, put the landing branch back at its base as below, say the collision is
unresolved, print the user's lines below and end. Otherwise the landing goes through the
diff review before it goes on. The agent's settling sits inside the picks and has no range
of its own, so the fire covers every pick on the landing branch, the accepted stories'
work included: fire the `diff` trigger as `references/review-triggers.md`
states it, a sprint's fire as step 2a's is, with the landing's base noted above as
`base_ref` and `git rev-parse HEAD` as `head_ref`, and the gate as the fire's own
resolve gives it. At `off` it fires nothing. At `deferred` the fire's queue member goes to
the sprint's records folder, and the finish moves every member there out of the queue
although these picks land: print its findings now, and say that no queue holds them once
the landing finishes. When the gate holds the landing, because a
blocking fire fails or the user picks findings to fix under `adjudicated`, print those
findings, say the landing isn't going on, put the landing branch back at its base as
below, and end. A later `landing-pick --settled` then refuses `not-settled` rather than
take the held tip.

**Back at the base.** Print the tip the agent left, `git rev-parse HEAD`, as the commit
its work can be recovered from, then move the landing branch to the base noted above,
with HEAD on it:

```
git switch --no-overwrite-ignore -C '<landing_branch>' '<the landing's base>'
```

When git refuses, print what git said and end.

Then the landing goes on. Make the settled pick, which takes the landing branch's tip:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" sprint landing-pick --id <N> --settled
```

On `ok:false`, print `detail` and `hint`, one line each, and end. On `ok:true`, go on
as step 7 does from its suite call: the suite, the switch to the release branch, the
finish and the records commit, with the same refusals and the same report.

Where this arm ends the run, on an open pick, a gate that holds the landing, a refused
switch or a refused settled pick, it says one more sentence: `/cad-next` takes the
landing up from there once what was said is settled.

**The user.** Print the lines that redo the pick by hand, and end the run:

```
git switch --no-overwrite-ignore '<landing_branch>'
git cherry-pick -x <each pick, in the order the start's answer gives them>
```

Say that every pick has to be there, and that a pick replayed without `-x`, skipped or left out is refused when `/cad-next` takes the landing up. Say that where a pick stops, the user settles its files, `git add`s them and runs
`git cherry-pick --continue`, and does the same at each pick that stops after it, until
the sequence finishes. A plain `git commit` ends only the pick it stopped on and leaves
the rest unpicked. Then `/cad-next` takes the landing up from the settled pick (D-26). The run prints no script call for the
user to make: the settled pick, the suite call, the finish and the records commit are
made by the next step.
</step>

<step name="suite-failed">
Step 7b. A landing's suite didn't pass. The suite call answered `suite-failed` or
`suite-killed`, in a first run or in one taken up again, and HEAD is on the landing
branch. Print the answer's `detail`, then the end of what the test command printed, with
the answer's `output_file` single-quoted:

```
tail -n 40 '<the answer's output_file>'
```

Then ask once, through the ask-user seam, with no option recommended:

- header: "Suite"
- question: "The landing's suite didn't pass. Run it again, or drop the landing and choose again? Nothing is written until you answer."
- options:
  - "Run the suite again - the landing branch stays as it is"
  - "Drop the landing - its branch and working files go, and you choose again between sending stories back and fixing inside the sprint"

**Run it again.** Make the suite call once more, with HEAD still on the landing branch.
When it passes, go on from step 7's call 5. When it fails again, print the same output
and ask the same question.

**Drop the landing.** The landing branch can't go while HEAD is on it, so switch to the
sprint's branch first (step 1's `record.branch`, or the standing answer's `branch` in a
run taken up again), single-quoted. When git refuses, print what git said and end. Then
drop:

```
git switch --no-overwrite-ignore '<the sprint's branch>'
```

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" sprint landing-drop --id <N>
```

On `ok:false`, print `detail` and `hint`, one line each, and end. On `ok:true`, go to
step 7d with the answer's `going_back`.

The run commits nothing on the landing branch and fixes nothing there: a correction
made there would land outside every story (D-35). Where this step ends the run, it says
one more sentence: `/cad-next` takes the landing up from there once what was said is
settled.
</step>

<step name="finish-collided">
Step 7c. The finish stopped on a change under the landing. It answered `ok:false`
with the reason `collision`, the release branch changed the same lines the landing's
merge changes since the landing started, or `release-moved` or `sprint-branch-moved`,
the release branch or the sprint's branch moved since the start with or without a file
in common. Nothing was merged and HEAD is on the release branch. The stop for an agile
file both branches changed has a reason of its own, `records-collision`, and ends as
step 7's refusals say.

Print the answer's `files` and say that the release branch, or the sprint's branch, changed under the landing.
`release-moved` and `sprint-branch-moved` list no `files`, so the run prints the answer's
`detail` there. A `collision` or `release-moved` asks nothing, since the stories are the ones the user already sent back.
A `sprint-branch-moved` asks once first, through the ask-user seam, with no option recommended: header "Moved", question
"The sprint's branch has commits you never saw in review, and an accepted story may land with them. Start the landing again, or stop and choose again between sending stories back and fixing inside the sprint?",
options "Start again" and "Stop". On "Stop", make the drop in call 1 below, switch to
the sprint's branch (step 1's `record.branch`, or the standing answer's `branch` in a run
taken up again), single-quoted, and go to step 7d with the drop's `going_back`: fixing
inside there takes the sprint, new commits included, back through a build and this
review. When git refuses the switch, print what git said and end. Otherwise, with HEAD
on the release branch:

1. Drop the landing:

   ```
   node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" sprint landing-drop --id <N>
   ```

2. Start it again on the release branch's tip, with the stories the drop answered in
   `going_back`:

   ```
   node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" sprint landing-start --id <N> --back <the going_back the drop answered, comma separated>
   ```

3. Go on as step 7 does from its call 4: the switch to the new landing branch, the pick,
   the suite call, the finish and the records commit, with the same refusals and the
   same report.

A pick that collides in the new landing goes to step 7a, where an agent or the user fixes
it. The release branch is never merged into a landing branch: the picks are replayed on
a new one. A finish that collides again takes this arm again. On `ok:false` from the
drop or the start, print `detail` and `hint`, one line each, and end with one more
sentence: `/cad-next` takes the landing up from there once what the answer names is
settled. A run that stops between the drop and the start is taken up as step 0's
`landing-start` arm takes up a sprint with no landing.
</step>

<step name="choose-again">
Step 7d. Both choices again. The run gets here after a drop in step 7b or
on step 7c's "Stop", with the drop's `going_back`, and from step 0's `landing-start` arm,
which has none. The
sprint is already sent back, so the run makes no `sprint outcome` call. HEAD is on the
sprint's branch.

Ask once, through the ask-user seam, step 6's "Not right" ask: its header, its question
and its two options, with no option recommended and no open question before it. Before
the two options the question says the landing was dropped and names the stories it was
sending back, when the run has them. The ask is made every time, as step 6 states, and
the run never picks for the user.

**Send it back from there.** Step 7 from its question for the stories: the user names a
set, which may differ from the dropped landing's. The outcome is already recorded, so the
run skips call 1. Call 2's commit is made only when this prints anything, and never when
`planning.commit_docs` is false: `git status --porcelain -- .planning/agile/sprints/<N>/ .planning/agile/stories/`. Then `landing-start` with the set the user now names,
and on from step 7's call 3.

**Fix it inside from there.** Step 8 as written. Its move back to building is what
clears the `sent-back` outcome (D-13), and the run clears nothing itself.
</step>

<step name="fix-inside">
Step 8. Fix it inside the sprint. The sprint goes back to building and takes a new
fix story. No done story is reopened, edited or moved, and the sprint's "done when"
lines are not touched (D-08).

**The fix story is drafted before anything is written.** From what the user said isn't
right, and from the findings the sprint's diff review holds when that is why the run is
here (step 3 lists them under the sprint as `deferred`), propose one fix story: what it
delivers, its acceptance lines with one check a line, the files it will change, the
stories it builds on, and a size of S or M. Work that would be an L is proposed as more
than one fix story. A fix story is standalone: it names no epic and comes from no
backlog item.

**Nothing to fix.** When the user names nothing to fix, no finding holds the sprint and
`not_done` names stories, those are held stories and stories that build on them (no other
undone story lets a sprint into review), and a fix story would have nothing to deliver.
The run drafts none and asks nothing more. It moves the sprint back to building, which
clears its outcome:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" sprint move --id <N> --to building
```

Then it makes the records commit below, and reports that the sprint is building again,
that each held story builds once `story unhold --id <story>` lifts its hold, and that the
build is the next step.

**The user approves it.** Show each proposed story, then ask once, through the ask-user
seam, whether to write them at those sizes or change them:

- header: "Fix"
- question: "Write these fix stories at these sizes, or change them? Nothing is written until you approve."
- options:
  - "Write - the stories as shown, at those sizes"
  - "Change - I'll say what changes"

On "Change", redraft from what the user says and ask again. Nothing is written until the
user approves, so a size in a record is always one the user approved.

**Then the writes,** one call for the whole approved set. Make the run's scratch directory
with step 2a's `mktemp` line, unless step 2a made one, and write the stories to one file in
it with the Write tool as one JSON object, `{"stories": [...]}`, the stories in the order
the user approved them, each with `delivers`, `acceptance`, `files`, `builds_on` and `size`,
and no `epic`. A fix story that builds on an earlier one of the set names that story's
place in the list, a whole number from 1; one that builds on a story outside the set names
its ID, and that story is done or in the sprint. Then, once:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" sprint fix-story --id <N> --payload <the story's file>
```

The call makes every story ready and standalone, puts them last in the sprint in that order
and moves a sprint in review back to building, which clears its outcome, all in one write
(D-39). A run that stops during it leaves no fix story or all of them.

**The records.** Read `planning.commit_docs` as step 5's call 2 does. Unless it is
false, stage and commit, by path, the backlog's file, the sprint's folder and the
stories folder on the sprint's branch, with the message `docs: review sprint <N>`,
under the protected-branch guard (`references/git-guard.md` rail 1). Run the commit
only when the `git diff --cached --quiet` line exits 1:

```
git add -- .planning/agile/backlog.json .planning/agile/sprints/<N>/ .planning/agile/stories/
git diff --cached --quiet -- .planning/agile/backlog.json .planning/agile/sprints/<N>/ .planning/agile/stories/
git commit -m "docs: review sprint <N>" -- .planning/agile/backlog.json .planning/agile/sprints/<N>/ .planning/agile/stories/
```

**Refusals.** On `ok:false`, print `detail` and `hint`, one line each, and end. The
refused call wrote nothing: the sprint is in review still, with no fix story in it, and
the records commit has nothing to commit and is skipped. The next `/cad-next` finds the
sprint in review. When git refuses the commit, print what git said and end.

**The report.** Each story of the answer's `record` with its ID and size, that the sprint is building again
and stays open until it's accepted, and that the build is the next step. The run ends
here and starts no build (D-06).
</step>

</process>
