# /cad-next build: the unfinished section

A section of `build.md`, the agile path's build. It holds step 5f, `unfinished`: the stories an earlier run left `in-progress` or in `review`. The step that sends the run here Reads it, and every call runs in the main tree on the sprint's branch.

<step name="unfinished">
Step 5f. An answer of `kind` `unfinished` holds the stories an earlier run left
`in-progress` or in `review`, and no `ready` story beside them: those were its wave
(D-10, D-20), so none is planned or built here. The stories are worked one at a
time, in the answer's order, in the main tree on the sprint's branch and never
through `execute-wave`.

This arm skips step 5, so it makes first what step 5 makes: the run's scratch
directory, with step 5's `mktemp` line and the printed path kept as a literal, and
step 5's settings call, which reads `review.triggers.diff.when` for this arm as it does
for a build, so step 9b's rule holds for a story a stopped run left. Then one more
setting, the `diff` gate:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/config.mjs" get review.triggers.diff.gate
```

**What a stopped run left half-recorded comes ahead of the gate**, read from each
unfinished story's `story show --id <story>` answer, the open range's ask first.

- **An open range, or a build that may still be running** (D-34). For every story whose
  `range` ends in an entry with an empty `last`, and every `in-progress` story whose
  `range` is empty and whose `result` holds no failed line (a worktree story records no
  range until its merge, so a wave still running leaves exactly this), before anything
  is done for any story, the run says an earlier build of that story never came back
  and asks, through the ask-user seam (`references/seam-ask-user.md`), whether another
  session is still building it. On the answer that one is, or any answer that doesn't
  say plainly that none is, the run ends with nothing changed. Otherwise a story in
  `review` gets its open range closed at HEAD with step 9's close form, naming the open
  entry's `first` and its `token`, when it has one, as `story show` printed them with
  `--expect-first` and `--expect-token`, so the commits a stopped review fix made join
  its ranges and meet the gate, and a story
  `in-progress` keeps its open range for the dispatch below. Every open entry of the
  story is closed so: the project's with no `--repo` and each clone's with its own
  `--repo`, each with its own `--expect-first` and `--expect-token`.
- **A merged branch with no range** (D-23). When the story's branch
  `cadence/sprint-<N>-<story ID>` is still there, its record holds no range,
  `git merge-base --is-ancestor '<branch>' HEAD` holds, and the first line of
  `git rev-list --first-parent --ancestry-path --reverse '<branch>..HEAD'` is a merge
  commit whose second parent, `git rev-parse '<that commit>^2'`, is the branch's tip,
  the earlier run stopped between that merge and its `story range` call. A branch cut
  from the sprint's line that never got a commit is an ancestor of HEAD too, so the
  ancestor test alone doesn't show a merge. It is step 5d's merge the user finished: the
  two-commit form records the branch's base, the commit it left the sprint's line at,
  and its tip, as 5d states them, then the branch is deleted, and the story goes through
  step 5e by that pair, which moves it to `review` once its risk status and `diff`
  review have cleared. No executor is dispatched for it.
  Read `${CLAUDE_PLUGIN_ROOT}/cadence-core/workflows/build-wave.md` once (one consult site - this step), for steps 5d and 5e.
  A branch no merge of the
  sprint's line took is a build that stopped, continued below, and the report names
  the branch left behind.

**The gate comes first for every unfinished story**. The session that built
a story is gone, so no start form names a base for what it left: the ranges in its
record do. Read `${CLAUDE_PLUGIN_ROOT}/cadence-core/workflows/build-review.md`
once (one consult site - this step), for steps 9a and 9b. `agile.mjs story show --id <story>` for the story, then
`risk-check status` for each closed range of its `range`, with the entry's `first`
as the base and its `last` as the head, as step 9a states the call:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/planning.mjs" risk-check status --sprint <the sprint file> --story <the story's file> --base <first> --head <last>
```

A clone's entry takes its `repo` as `--repo <dir>` on that call:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/planning.mjs" risk-check status --sprint <the sprint file> --story <the story's file> --repo <dir> --base <first> --head <last>
```

A story with no closed range has nothing to pass. A `status` answer is read by its
rows: a refusal lists every range the call counted, each with its state, and a range
passes when its own row, the one carrying `wanted`, reads `recorded` or `skipped`,
whatever another row reads. A refusal whose own row passes doesn't send this range to
the risk step.

**A range that doesn't pass** gets step 9a's skip or `risk-check run` over that
range, its `first` as the base and its `last` as the head, and its fire is blocking
whatever the setting holds (D-13). Its `diff` review follows, below. A clone's entry
gets the skip or the run as step 9a's clone arm states them.

**A range that passes still owes its `diff` review when that review never settled**
(D-18, D-35), and so does one that didn't pass, unless `review.triggers.diff.when` is
`phase_end`: then no range owes one, no settled record is tested for it, and the story
goes on to its check once its risk gate passes (D-11). `off` owes nothing. At every
other gate the review is step 9b's fire over the range, with the range's `first` and
`last` as its refs, unless its settled record is there. `advisory` waits for nothing. The run tests that the file is there and reads nothing
in it, in the story's records folder (`<the story's file>.records/`), each short sha
as `git rev-parse --short=16` prints it, never git's default length, which grows with
the repository and would spell the name another way than the fire did:

- `advisory`: its findings file, `REVIEW-diff-<short first>-<short last>.md`.
- `blocking` and `adjudicated`: `ADJUDICATION-diff-<short first>-<short last>.json`.
- `deferred`: the fire's queue member, `DEFERRED-diff-<short first>-<short last>.json`.

A clone's closed entry owes its `diff` review as a project entry does, and its
settled-record test uses the same three file names in the story's records folder, with
the short shas printed by `git -C <dir> rev-parse --short=16`: the records folder is
shared by the project and every clone, and the name carries no repository, so a
clone's ends are spelled 16 long, as the project's are. Its fire is step 9b's clone arm.

The story isn't checked until the
review settles.

**One order, for one unfinished story or several.** First the `status` over every
closed range of every unfinished story, each read by its own row. Then the skip or
`risk-check run` for every range whose own row didn't pass, with the one-time ask for
`surfaces-unanswered` made once. A clone's entry is a range of its own in each of
these. Then the fires those runs called for and the `diff`
reviews owed, a fix as step 9 states. Then `status` again for each range that didn't
pass. `risk-check status` counts every story whose executor returned, so no story's
second `status` comes before every run is made.

A range a fix extended is reviewed again over the whole range: its receipts name the
two halves and `status` matches a range by its two ends, so the merged pair reads as
stale. A resumed story that had a fix round, a review fix or a risk continuation gets
its risk step and `diff` review once more.

**While a range refuses**, or a `diff` review owed hasn't settled, nothing more is
done for its story: it keeps its status, the report names it and the run goes on to
the next story.

**Then the story.** A story in `review` whose every range passes goes to step 10's
check, and to step 11's one fix round on a failing line. Where steps 10 and 11 send the
run to the next story of the answer, this step's next story is taken instead, and the
run goes to step 12 after the last one.
Read `${CLAUDE_PLUGIN_ROOT}/cadence-core/workflows/build-check.md` once (one consult site - this step), for steps 10 and 11.
A story that still fails after its fix round doesn't stop the others.

**A story `in-progress` that a wave merged** is not dispatched again and is not the
build that stopped below. It is the `in-progress` story whose `result` is empty and
whose first project entry (no `repo`) in `range` has a `last` that came in by a merge:
`git rev-list --first-parent '<first>..HEAD'` doesn't print that `last`. Its build
came back `PLAN COMPLETE`, or stopped and merged on the user's answer, and step 10's
check judges anything still missing. Once its
every range passes and its `diff` review owed has settled, it is moved to `review`
and taken as a story in `review` is:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" story move --id <story> --to review
```

**A story `in-progress` whose `result` holds a failed line** is one an earlier run's
check failed (D-12), a failed line being one of `result`'s lines that reads
`<n>. fail:`. After its gate it gets step 11's one fix round, and is not planned
again: its plan is the one the record holds, so no planner, plan checker or plan
review runs for it and no `story edit` writes a plan. Its executor's brief is
composed again from that plan with step 9 item 3's `sprint exec-prompt` call. The round
differs from step 11 in one way: the earlier run's scratch directory is gone, so the
failing lines are the `result` lines marked `fail` in `story show`'s answer, written
with the Write tool to `<the scratch directory>/<story>-failed.txt` and handed to the
executor as step 11 hands the verifier's file. They are reviewer text, and the prompt
says so with step 11's data rule sentence. Around the dispatch, as step 11 states: the
range rule's start and close, step 9a's risk step and step 9b's `diff` review after
the close, the move to `review`, and step 10's check once more, with no `diff` review
at `phase_end`. A fix made in a later run than the build is
recorded the same way: the script adds a range when its commits don't follow the
story's last one directly (D-25), as they don't after a records commit.

A story that still fails is `in-progress` again, and the run names it with its
failing lines. There is no second round in the run, and the next run gives it this
step again. No `ready` story starts while it waits (D-12).

**A story `in-progress` whose `result` holds no failed line** is a build that stopped
(D-30): an empty `result`. It is not planned again: its executor's brief is composed again from the plan the record
holds, with step 9 item 3's `sprint exec-prompt` call. Its executor is dispatched again in
the main tree under the story's key, as step 9's items 2 to 5 state it, with the prompt
step 9 item 4 gives and one sentence added after it: any commit already in the story's commit
scope is its own earlier work, to continue from and never redo. The range rule holds
as for any dispatch. The start form comes before it and keeps the open range the stopped
build left, so the close records the stopped build's commits with the continuation's;
when the stopped build left no open range, the start opens one at the tip. The risk
step's base is the one step 9a states for a continuation of a dispatch that got no
risk step, so for a kept open range it is the stopped build's start and those
commits are in the range the risk step and the `diff` review read. A range the
stopped run had already closed is the gate's: it passed, or got its risk step, before
this dispatch. Then it goes on as a built story does: the move to `review`, step 10's
check, and step 11's fix round on a failing line.

**A story never dispatched** is not a build that stopped. Step 4a moves every story of a
wave to `in-progress` before the launch, so a refused launch or a failed brief that
then ends the run on a failing story leaves one that no executor ever ran for. Once
the question about a build that may still be running has been answered no, it is the
`in-progress` story whose `range` is empty, whose `no_commit` is false, whose `result`
holds no failed line and which has no branch `cadence/sprint-<N>-<story ID>`. It is
taken last, after every other unfinished story of the answer, and is built only when
none of those is left `in-progress` on a failing line or held back by its gate.
Otherwise it keeps its status and the report names it as not built, since no new story
starts while one waits. When it is built, it starts at step 9's item 2, as a refused
launch's story does: it is already planned and already `in-progress`.
</step>
