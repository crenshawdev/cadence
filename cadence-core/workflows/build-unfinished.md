# /cad-next build: the stories an earlier run left

Part of `build.md`. `sprint wave` answered `kind: unfinished`: its `stories` are
`in-progress` or in `review`, and no new story starts beside them. They are finished one
at a time, in the main tree on the sprint's branch. Start with each one's record:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" story show --id <story>
```

<step name="still-building">
A build may still be running in another session. These are the signs:

- a `range` entry with an empty `last`;
- `in-progress`, with an empty `range`, `no_commit` false, and no line of `result`
  reading `<n>. fail:`. A side-by-side wave records a range only when it merges.

When any story shows one, and before anything is changed, say which and ask
(`references/seam-ask-user.md`) whether another session is building it. Unless the
answer is a plain no, end with nothing changed and no commit.

After a no, close the open ranges of each story in `review`, so the commits a stopped
fix made are reviewed. Use the entry's own `first` and `token`, with `--repo <dir>` when
it has a `repo`:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" story range --id <story> --last HEAD --expect-first <first> --expect-token <token>
```

Leave the open range of an `in-progress` story as it is. The executor sent below goes
on inside it.
</step>

<step name="unmerged">
**Finished work that never merged.** For each story in the wave answer's `unmerged`,
one at a time:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" sprint wave-settle --id <N> --stories <story> --out-dir <the scratch folder>
```

It merges the branch, records the range, runs the suite and the risk check, and moves
the story to `review`. Show each warning once. A story in `back` goes through the table
in `${CLAUDE_PLUGIN_ROOT}/cadence-core/workflows/build-wave.md`, which you Read when one
is there. For a story in `cleared`, send its `reviewer`, when it has one, the way
`build.md` sends an executor: `agent_type`, `model` and `prompt_file`. Then, when
`outside` is true:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" sprint wave-outside --id <N> --story <story> --out-dir <the scratch folder>
```

Nothing waits for either. The story is in `review` now and goes on below, where the
check finds anything its build left out.

**A merge with no range.** A run can stop between a merge and recording it, and so can
a merge the user finished after a conflict. The story has an empty `range` and its
branch `cadence/sprint-<N>-<story ID>` is still there. Being an ancestor of HEAD doesn't
show a merge, since a branch with no commit is one too, so find the merge itself:

```
git rev-list --first-parent --ancestry-path --reverse 'cadence/sprint-<N>-<story ID>..HEAD'
```

Take the first line, M. When `git rev-parse 'M^2'` is the branch's tip, M is the merge.
The range starts at `git merge-base 'M^1' 'M^2'` and ends at the tip:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" story range --id <story> --first <that base> --last <the tip>
git branch -d 'cadence/sprint-<N>-<story ID>'
```

Delete the branch only after `ok:true`.
</step>

<step name="reviews-owed">
Every closed range has to pass its reviews before its story goes further. Read
`${CLAUDE_PLUGIN_ROOT}/cadence-core/workflows/build-review.md`, and do this for all the
stories together, since the status call counts them all:

1. Read the risk status of every closed range, each by its own row.
2. For each range whose row doesn't pass, make the skip or the run. Ask about unanswered
   risk surfaces once.
3. Fire the risk reviews those runs call for, and every diff review still owed, as that
   file says how to tell. Make the fixes they need.
4. Read the status again for each range that didn't pass.

When a status call is refused and answers no rows, print its `detail` and `hint`.
Nothing more is done for that story.

A range that a fix made longer is reviewed again whole, because a review is matched to
a range by its two ends.

A story with a range that doesn't pass, or a diff review that didn't settle, keeps its
status. Name it and go on with the others.
</step>

<step name="finish">
Take each story whose ranges all pass by the first line that fits it:

- **In `review`:** Read `${CLAUDE_PLUGIN_ROOT}/cadence-core/workflows/build-check.md` and
  check it, with its one fix round.
- **`in-progress`, with a `result` line reading `<n>. fail:`:** its check failed. Give it
  `build-check.md`'s fix round. Its scratch folder is gone, so write those lines to
  `<the scratch folder>/<story>-failed.txt` with the Write tool and name that file as the
  verifier's. Go by the record here, even when a notice said something else.
- **`in-progress`, merged, with nothing more to build:** the `last` of its first range with
  no `repo` came in by a merge, so `git rev-list --first-parent '<first>..HEAD'` doesn't
  print it. Move it to `review` and check it:

  ```
  node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" story move --id <story> --to review
  ```
- **`in-progress`, `no_commit` true:** its build finished and changed nothing. Move it to
  `review` and check it.
- **`in-progress`, with an open range or an earlier closed one:** its build stopped. Send
  the executor again as `build.md`'s came-back step says for one that was cut off. It
  isn't planned again.
- **`in-progress`, with no range, and no branch or one with no commit:** nothing was ever
  built. Take it last, and only when no other story here is still `in-progress`. A branch
  `cadence/sprint-<N>-<story ID>` with no commit is in the way of a later wave: remove the
  worktree that has it checked out, if one does, then delete the branch. Build the story as
  `build.md`'s one-at-a-time step says, from its part 2.

A story that fails again after its fix round is held by the script and doesn't stop the
others. Then go to `build.md`'s records step.
</step>
