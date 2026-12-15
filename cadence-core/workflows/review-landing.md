# The sprint's review: sending it back

Part of `review.md`. The stories the user is satisfied with are copied, commit by commit,
onto a branch made from the release's branch, tested there and merged. The rest go back to
the backlog as ready, and the sprint's branch goes. Scripts do all of it, and this session
switches branches in between.

Work in a nested repository such as `tests/` isn't copied or undone: its commits stay on the
branch they are on there. Each call that answers `not_moved` lists them by repository and
story, so tell the user when you first see it, because they may want to take some back by
hand.

When a step stops, say that `/cad-next` goes on from here once what was named is settled. A
run that was picked up again starts at the step for the `next` that `sprint standing`
answered, and reads `landing_branch`, `landing_base`, `going_back` and `accepted` from its
`landing`:

| `next` | Start at |
|---|---|
| `landing-start` | **Choosing again** |
| `landing-pick` | **The copies**, on the landing's branch |
| `landing-pick-settled` | **Settled by hand**, on the landing's branch |
| `landing-suite` | **The tests**, on the landing's branch |
| `suite-failed`, `suite-killed` | **The tests didn't pass**, on the landing's branch, with its `output_file` |
| `landing-finish` | **The merge** |
| `records-commit` | **The records**, then report what was committed |

## Which stories

Ask, as an open question, which of the done stories aren't right, listing them by ID. Every
story in `not_done`, and every held one, goes back anyway, so say that. At least one story
has to go back. When an ID isn't in the sprint, say so and ask again.

Record the outcome, and commit it on the sprint's branch, because the landing reads the
commit. Skip the first call when the outcome is `sent-back` already:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" sprint outcome --id <N> --to sent-back
git add -- .planning/agile/sprints/<N>/ .planning/agile/stories/
git commit -m "docs: review sprint <N>" -- .planning/agile/sprints/<N>/ .planning/agile/stories/
```

The commit goes through the protected-branch guard, and isn't made when
`planning.commit_docs` is false or nothing changed there.

## Start

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" sprint landing-start --id <N> --back <story IDs, comma separated>
```

**`open-finding`:** an open `blocker` or `high` of the sprint's review is in a file that an
accepted story holds. Show the `finding`, its `files` and the `stories`, and ask:

- header: "Open finding"
- question: "{finding} is still open, and {stories} would land with it. What do you want to do?"
- options:
  - "Send {stories} back too - they don't land"
  - "Let it stand - they land, and the finding is recorded with the reason you give"
  - "Stop - nothing lands now"

To send them back, make the call again with those stories added. To let it stand, settle that
review's other findings too, record it as `references/review-record.md` says, commit the
record on the sprint's branch, and make the call again.

On `ok:true`, print the stories in three lists: the ones the user sent back, the ones that go
back with them because they build on one or are held (the rest of `going_back`), and the ones
that land (`accepted`). With `nothing_to_land: true`, go to **The merge**.

## The copies

```
git switch --no-overwrite-ignore '<landing_branch>'
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" sprint landing-pick --id <N>
```

On `extra-commit`, the branch holds a commit that is no copy: print `detail` and `hint` and
end. On `collision`, the copies and the release's branch changed the same lines, and the
branch is back where it started. Print `files` and ask, with none recommended:

- header: "Collision"
- question: "The landing's picks and the release branch both changed the same lines in these files. Who fixes it?"
- options:
  - "An agent - it cherry-picks the landing's picks, settles those files and commits"
  - "I will - you get the git lines to redo the picks by hand"

**An agent.** Note `git rev-parse HEAD`, the landing's base. In a scratch folder, write
`landing-plan.md` with the Write tool:

```markdown
# Landing of sprint <N>

## Tasks

### Task 1: Replay the landing's commits

- **Files:** <each path in files>, and any file a later commit stops on
- **Action:** On the branch `<landing_branch>`, run `git cherry-pick -x` for these commits, one at a time, in this order: <each pick of the start's `accepted`, in order>. Make one commit for each, keeping its message and the `-x` line, and an empty one with `git commit --allow-empty --no-edit` when nothing is left to commit. Where one stops, settle its files so both sides' changes stand, stage them and continue. Make no other change and no other commit.
- **Verify:** `git rev-parse -q --verify CHERRY_PICK_HEAD` prints nothing, `git status --porcelain --untracked-files=no` prints nothing, and `git rev-list --count <the landing's base>..HEAD` prints <the number of commits>.
```

Resolve `cad-executor` as `references/seam-spawn-agent.md` says, with `--sprint <the sprint's
file>`, relaying its `warnings[]`. Its prompt: "Landing dispatch: sprint <N>, no story.", the
project's `CLAUDE.md` when there is one, the resolve's `surfaces`, the plan's full path, the
report's path `<the scratch folder>/landing-report.md`, "Commit scope: <N>-landing" and
"You are building in the main tree."

When it is back, a commit printed by `git rev-parse -q --verify CHERRY_PICK_HEAD` means it
didn't finish: run `git cherry-pick --abort`, do **Putting it back** below, give the user the
lines further down, and end. Otherwise its settling has to be reviewed. Fire `diff` as a
sprint's review, over the landing's base to HEAD. `review.md`'s rule holds: nothing is fixed
here. When a `blocker` or `high` stays open, say which, do **Putting it back**, and end.
Otherwise go to **Settled by hand**, at its last call.

**Putting it back.** Print `git rev-parse HEAD` first, so the work can be found again:
`git switch --no-overwrite-ignore -C '<landing_branch>' '<the landing's base>'`.

**The user.** Print these and end the run:

```
git switch --no-overwrite-ignore '<landing_branch>'
git cherry-pick -x --allow-empty --keep-redundant-commits <each commit, in order>
```

Where it stops, they settle the files, stage them and run `git cherry-pick --continue`, until
it finishes. When nothing is left of a commit, `git commit --allow-empty --no-edit` keeps it
before continuing. Every commit has to be there, in order, with nothing added: `/cad-next`
checks that when it goes on.

## Settled by hand

On the landing's branch. When `git rev-parse -q --verify CHERRY_PICK_HEAD` prints a commit, a
copy is still open: say so and end. When HEAD is the landing's base, nothing was settled: go
to **The copies**. Otherwise review the range from the base to HEAD as above, unless this
range's settled record is in the sprint's records folder already. Then:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" sprint landing-pick --id <N> --settled
```

On `ok:false`, a commit is missing, out of order or extra: print `detail` and `hint` and end.

## The tests

On the landing's branch:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" sprint landing-suite --id <N>
```

## The tests didn't pass

`suite-failed` or `suite-killed`. The result is saved, so a later run asks this again instead
of trying its luck. Print `detail` and `tail -n 40 '<output_file>'`, then ask, with none
recommended:

- header: "Suite"
- question: "The landing's suite didn't pass. Run it again, or drop the landing and choose again? Nothing is written until you answer."
- options:
  - "Run the suite again - the landing branch stays as it is"
  - "Drop the landing - its branch and working files go, and you choose again between sending stories back and fixing inside the sprint"

To run it again, make the call above with `--retry`. Never commit a fix on this branch: it
would land outside every story. To drop it, do **Dropping it**, then **Choosing again**.

## The merge

Get onto the release's branch, as `references/release-branch.md` says. Then:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" sprint landing-finish --id <N>
```

- **`collision` or `release-moved`:** the release's branch changed since the landing started.
  Print `files` or `detail`. The choice of stories stands, so do **Dropping it**, start again
  with the `going_back` it answers, and go on from there.
- **`sprint-branch-moved`:** the sprint's branch has `commits` nobody reviewed. List them and
  ask, with none recommended:
  - header: "Moved"
  - question: "The sprint's branch has commits you never saw in review. Starting again lands the stories without showing them to you. Start again, or stop and choose again?"
  - options:
    - "Start again - the same stories go back, and the commits are listed and kept on another branch"
    - "Stop - choose again between sending stories back and fixing inside the sprint"

  For either, do **Dropping it**, and say where `saved_branch` keeps the commits. Then start
  again, or go to **Choosing again**.
- **`records-collision`:** both branches changed the same record. Print `files`, `detail` and
  `hint` and end.

## The records

Unless `planning.commit_docs` is false, commit on the release's branch, under the
protected-branch guard:

```
git add -- .planning/agile/
git commit -m "docs: send sprint <N> back" -- .planning/agile/
```

**Report** the stories that landed and the merge commit; the stories that went back, which
wait at the top of the backlog as ready, with each held one and that refinement settles its
hold; `not_moved`, by repository and story; each `renumbered` item as
`BL-<old> is now BL-<new>`; that the sprint's branch is gone; and that the retrospective is
next. The run ends.

## Dropping it

The landing's branch can't go while it is checked out:

```
git switch --no-overwrite-ignore '<the sprint's branch>'
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" sprint landing-drop --id <N>
```

## Choosing again

The sprint is sent back already, and nothing has landed. On the sprint's branch, do the
**sprint-diff** step of `review.md`, so that nothing open is missed, and show the sprint when
this run hasn't. Then ask `review.md`'s "Not right" question again, saying that the landing
was dropped, or never started, and which stories it was sending back.

- **Send it back:** go to **Which stories**. The set can be another one.
- **Fix it inside:** Read `${CLAUDE_PLUGIN_ROOT}/cadence-core/workflows/review-fix.md`. It
  clears the sent-back outcome.
