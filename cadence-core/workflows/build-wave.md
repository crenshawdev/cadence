# /cad-next build: what a side-by-side wave hands back

Part of `build.md`. The build-wave workflow merges each finished story, records its
range, runs the suite once, makes each story's risk check, sends its advisory reviewers
and has it checked. A story it couldn't take all the way comes back here with a reason.
Everything below runs in the main tree on the sprint's branch. `<scratch>` and `<pre>`
are the `scratch` and `pre` that `sprint wave-prep` answered.

<step name="handed-back">
Take the rows in this order, and within a row the stories in the wave's order.

| `reason` | What to do |
|---|---|
| `merge-conflict` | Stop, as below. |
| `merge-refused` | Stop, as below. |
| `merge-stopped`, `not-merged` | Nothing now. The next run takes them on, once the merge is settled. |
| `suite-red` | The suite step below, then the reviews step with every story that has this reason. |
| `surfaces-unanswered`, `risk-match`, `awaiting-fires`, `diff-gate` | The reviews step below, all of them together. |
| `no-commit` | The build finished and changed nothing. Open and close its range with `build.md`'s executor step, parts 1 and 4, sending nobody, then the reviews step. |
| `not-settled` | The stopped step below. |
| `relay-mismatch` | It is in `review`. When `detail` names the reviewer, Read `${CLAUDE_PLUGIN_ROOT}/cadence-core/workflows/build-review.md` and fire its diff review. Then Read `${CLAUDE_PLUGIN_ROOT}/cadence-core/workflows/build-check.md` and check it. |
| `check-failed` | The fix round of `build-check.md`, with `<scratch>/<story>-result.json` as the verifier's file. |
| `check-unusable` | It stays in `review`, and the next run checks it first. Name it with `detail`. |
| `range-refused`, `risk-run-refused`, `status-refused`, `move-refused` | It stays where it is. Name it with `detail`. The next run takes it on. |
| `settle-unreadable`, `not-reached` | Run `sprint wave --id <N>` and take each of these stories through `build-unfinished.md`, by the state it answers. No other session is building them. |

**A merge that conflicts** is left open. Name the story and the paths in `detail`, say
that the user settles them, stages and commits them, and runs `/cad-next` again, and
take no other row. The records step makes no commit while the merge is open.

**A merge git refused**, by a hook or a setting such as `merge.ff=only`, leaves nothing
open. Print git's words from `detail` and take no other row. The story's branch stays,
and the next run merges it.
</step>

<step name="suite">
The merged stories don't work together yet, and none of them is done. The log is the
path in `detail`. Read its end, and search it for the failing tests.

Send one executor to repair it, as `build.md`'s executor step says, for the merged
story whose files the failures point at, or the last one merged when they point at
none. Add to its prompt:

> This story is built. After it was merged with the stories beside it, the suite is red.
> The log is <path>. Repair what the merged stories broke, in one commit, and do no
> other task. Add to your report without rotating it.

Run the suite again, with the command in `suite.command` and its output in a file in the
scratch folder. When it is still red, ask `build.md`'s "Red before" question about the
tests that still fail. On "Accept", record them as open items in the report and go on.
On "Fix them", send one more executor. If it is red after that, stop: the stories stay
`in-progress`, and the report names them and the failing tests.
</step>

<step name="reviews">
Read `${CLAUDE_PLUGIN_ROOT}/cadence-core/workflows/build-review.md` for the risk check
and the diff review. A story's ranges are the closed ones in `story show --id <story>`:
the one its merge recorded, and any a repair, a fix or a continuation added since. Each
has to pass.

The order matters, because the status call counts every story of the wave that has been
built:

1. Make the risk check's run for every range of every story here. Ask about unanswered
   risk surfaces once.
2. Fire the risk reviews those runs call for, and the diff reviews the gate asks for.
   Make the fixes they need.
3. Read the status of every range. A story moves on when the row for each of its own
   ranges passes, whatever the other rows say:

   ```
   node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" story move --id <story> --to review
   ```

   One whose range doesn't pass stays `in-progress`, named with the `detail`, and the
   others go on.
4. Read `${CLAUDE_PLUGIN_ROOT}/cadence-core/workflows/build-check.md` and check each
   moved story, one at a time.
</step>

<step name="stopped">
A story that stopped waits until the rows above are finished. The notice's `digest` and
the report at `<scratch>/<story>-report.md` say where it stopped and what it needs.

First bring in what it committed. Look in its branch:

```
git log --oneline '<pre>..cadence/sprint-<N>-<story ID>'
```

With commits there, merge the branch and record them. Print HEAD before and after, and
read the merge's own exit status:

```
git merge --no-ff --no-edit 'cadence/sprint-<N>-<story ID>'
git rev-parse 'cadence/sprint-<N>-<story ID>'
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" story range --id <story> --first <pre> --last <the branch's tip>
```

A conflict or a refusal stops the run, as above. When the range is recorded, remove the
branch and its worktree if the host kept one:

```
git worktree list --porcelain
git worktree remove '<path>'
git branch -d 'cadence/sprint-<N>-<story ID>'
```

Keep the branch when the range was refused: the next run needs it. With no commit and
no branch there is nothing to bring in.

Then go on with the story in the main tree, as `build.md`'s came-back step says for
what stopped it, and not side by side with anything. A `blocked` stop about the
worktree itself, such as the wrong starting commit, needs no question: send the
executor again in the main tree. When it comes back complete, take it through the
reviews step.
</step>
