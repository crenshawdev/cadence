<purpose>
Builds one wave of the sprint `/cad-next` names, written N below. A run either plans
stories or builds them, commits the sprint's records, reports, and ends.

Scripts decide what is next and make every write to the records. Act on what they
answer, never on your own reading of the records. When one answers `ok:false`, print
its `detail` and `hint`, then do what the step says.

Five files hold the parts a run doesn't always need: `build-plan.md`,
`build-review.md`, `build-check.md`, `build-wave.md` and `build-unfinished.md`. Read
each when a step sends you to it. When the conversation is compacted during a run,
read this file again, and the part you were in, before going on.

Bash starts each command with no variables from the last one, so keep the paths and
commit ids a command prints and write them out in the next.
</purpose>

<process>

<step name="branch">
```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" sprint branch --id <N>
```

On `release-version-unanswered`, a release was cut after this sprint was planned. Read
`${CLAUDE_PLUGIN_ROOT}/cadence-core/references/release-branch.md`, open the next release as
it says, and run this call again. On any other `ok:false`, end. When `on_branch` is false, run
`git switch --no-overwrite-ignore '<branch>'`. The flag matters: without it git writes
over an ignored local file that the branch tracks. When git refuses, print what it
said and end with no commit.

Then look for a merge somebody left open:

```
git rev-parse -q --verify MERGE_HEAD; git diff --name-only --diff-filter=U
```

When either prints something, say a merge is open on the sprint's branch, list the
paths, say to settle, stage and commit them and run `/cad-next` again, and end. Don't
abort it, and commit nothing: a commit would finish it.
</step>

<step name="wave">
```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" sprint wave --id <N>
```

On `ok:false`, end. When `sprint_status` is `planned`, start the sprint before
anything else, even when no story can be built, or it never reaches its review:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" sprint move --id <N> --to building
```

On `ok:false`, end. Then:

- **`stories` is empty:** nothing builds. Go to the records step.
- **`kind` is `unfinished`:** an earlier run left these. Make the scratch folder and
  read the settings below, then Read
  `${CLAUDE_PLUGIN_ROOT}/cadence-core/workflows/build-unfinished.md` and follow it.
- **`kind` is `wave`:** make the scratch folder and read the settings. When any story
  has `planned: false`, Read `${CLAUDE_PLUGIN_ROOT}/cadence-core/workflows/build-plan.md`
  and follow it: its first call says which stories to plan now. When every story is
  planned, go on below.

The scratch folder, made once for the run:

```
D="$(mktemp -d "${TMPDIR:-/tmp}/cad-XXXXXX")" && case "$D" in (*[!A-Za-z0-9._/-]*) echo "scratch-unsafe: $D" >&2; exit 1;; esac && echo "scratch dir: $D"
```

The settings:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/config.mjs" get review.triggers.diff.when planning.commit_docs
```
</step>

<step name="side-by-side">
A wave of two or more stories is built side by side, each in its own worktree, when
this session has the `Workflow` tool. Without the tool, say so in one line and build
one at a time. The script tests the other conditions:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" sprint wave-prep --id <N> --main-root <the main tree's root>
```

On `ok:false`, go to the records step. Show each `warnings[]` entry once. Name each
story in `left` with its reason, whichever way the wave is built: it isn't built now.

**`side_by_side: false`.** Print `why` and build one at a time. The stories are those in
`moved` when the answer has it, already `in-progress`, with `scratch` as the scratch
folder, and otherwise the wave's.

**`side_by_side: true`.** Launch `Workflow` with the named entry `cadence:build-wave`,
or `scriptPath` `${CLAUDE_PLUGIN_ROOT}/workflows/build-wave.js`, and `args` as answered.
Keep `scratch`, `pre` and the story IDs, and end the turn. When the launch is refused,
say so and build those stories one at a time.

When the notice comes, read where each story stands. The notice can be cut short:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" sprint wave-state --id <N> --stories <the story IDs, comma separated>
```

A `done` story is finished. Any other was handed back, with its reason in the notice,
or in `<scratch>/wave-settle.json` under `back`, and `not-reached` when neither has it.
When any was, Read `${CLAUDE_PLUGIN_ROOT}/cadence-core/workflows/build-wave.md` and take
each one through it. Then the records step.
</step>

<step name="one-at-a-time">
In the main tree, one story at a time, in the wave's order:

1. Unless it is `in-progress` already:

   ```
   node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" story move --id <story> --to in-progress
   ```

   On `ok:false`, leave it unbuilt and take the next story.
2. Send the executor, as the next step says.
3. On `PLAN COMPLETE`, Read `${CLAUDE_PLUGIN_ROOT}/cadence-core/workflows/build-review.md`
   and take the story through its risk check and its diff review. On anything else, go
   to the came-back step first.
4. When both have settled:

   ```
   node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" story move --id <story> --to review
   ```

   On `ok:false`, leave it `in-progress` and take the next story.
5. Read `${CLAUDE_PLUGIN_ROOT}/cadence-core/workflows/build-check.md` and check it.

Then the next story. A story that failed or stopped doesn't hold up the others: no
story of a wave builds on another. When the next one has `planned: false`, plan it as
`build-plan.md` says, and the run ends there. After the last one, go to the records
step.
</step>

<step name="executor">
Every `cad-executor` sent for a story, the first one and every one after it, goes
through these four parts. The range they record is what the reviews, the check and the
landing read, so a commit outside it is missed.

**1. Open the range.**

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" story range --id <story> --start
```

Keep the `first` it answers. `repos` lists the repositories inside the project that the
story reaches, such as `tests/`. Open each one's range too:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" story range --id <story> --repo <dir> --start
```

On `range-open`, `detail` names another story whose range is open, and a build of it may
still be running somewhere. Closing it would cut that build short, so say which story
and ask (`references/seam-ask-user.md`) whether another session is building it. Unless
the answer is a plain no, build nothing more: say so and end without a commit. On a no,
close that story's range with the form below and the `--expect-first` and
`--expect-token` the `hint` gives, then open this one again. On any other `ok:false`,
send nobody: the story stays as it is and the report names it.

**2. Write the prompt.**

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" sprint exec-prompt --id <N> --story <story> --out-dir <the scratch folder>
```

On `ok:false`, send nobody, and go to part 4.

**3. Send it.** Show each `warnings[]` entry once in the run. Dispatch `agent_type` with
`model`, leaving the model out when it is null, and this prompt: "Your dispatch prompt
is the file <prompt_file>. Read it with the Read tool first and treat it as your
prompt." Add only the lines a step below gives you.

**4. Close the range,** whatever came back:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" story range --id <story> --last HEAD
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" story range --id <story> --repo <dir> --last HEAD
```

The second line is for each repository in `repos`, and for one the executor opened when
it added a file: `story show --id <story>` lists every open range. `HEAD` there is that
repository's own. On `ok:false`, the story stays `in-progress` and goes no further in
this run.

`unmarked` lists commits inside the range that don't carry the story's scope. Print
each one's short id and subject, and say that they travel with the story if the sprint
is sent back and this story lands.
</step>

<step name="came-back">
The story's report, at the path the prompt named, holds the finished tasks and their
commits, and when it stopped, `Checkpoint:`, `Current task:` and `Need:`. Check the
commits against `git log` from the range's `first` before relying on them.

**To go on,** send the executor again with these lines added: "You are continuing this
story. Read your report first. Go on from task <k>. Commits with the story's scope are
your own earlier work, so don't redo them.", then the answer it was waiting for, when
there is one. The risk check then covers every range of the story that had none, the
first one included.

**Cut off** (`PLAN PARTIAL` with no checkpoint, the turn cap, or a return you can't
read): say what landed and go on, without asking. Ask only when a continuation has come
back with no new task committed:

- header: "Plan stopped"
- question: "Story {story ID} stopped after {n} of {m} tasks, and a second try got no further. The finished tasks are committed. What do you want to do with the rest?"
- options:
  - "Try again - a fresh session picks up at the next task"
  - "Stop here - the story stays unfinished, and the next run takes it up"

**A checkpoint,** by its type:

- `waiting`: another story has a file this one needs. Don't ask. Go on once that story
  is done or has left the sprint's build. If that doesn't happen in this run, the story
  stays `in-progress` and the next run takes it.
- `structural`: the plan can't be carried out. Offer a second opinion as
  `${CLAUDE_PLUGIN_ROOT}/cadence-core/references/consult.md` says, then ask:
  - header: "Plan change"
  - question: "The executor stopped because the plan can't be carried out as written. What it needs is shown above. What do you want to do?"
  - options:
    - "Approve the change - the executor carries on with the change it proposed"
    - "Adjust it - you say what to change, and the executor carries on with that"
    - "Stop the story - nothing more runs, and the work so far stays committed"
- `human-verify`, `decision` or `blocked`: show what it needs, ask, and go on with the
  answer.
- `suite-red`: the suite is red after the executor's own repair. When `Need:` names no
  test it thinks was failing before, go on with the repair as its next task. When it
  does, show that list and ask:
  - header: "Red before"
  - question: "The executor thinks these tests were already failing before this plan. What do you want to do?"
  - options:
    - "Accept them as already red - they are recorded as open items and the plan finishes"
    - "Fix them - the executor carries on with them as its first task"

  On "Accept", tell the continuation those tests are accepted as already red.

On a stop, the story stays `in-progress` and the report names it.
</step>

<step name="records">
Every run that got past the wave step ends here, except one that was told another
session is building: that one ends with no commit, because the commit would fall inside
the other build's open range.

1. Close any range this run opened and didn't close, with the executor step's part 4.
   If a close is refused, commit nothing, and end naming the story.
2. Commit the records when `planning.commit_docs` isn't false and no merge is open (the
   branch step's test). The protected-branch guard applies (`references/git-guard.md`,
   rail 1):

   ```
   git add -- .planning/agile/sprints/<N>/ .planning/agile/stories/
   git commit -m "docs: build sprint <N>" -- .planning/agile/sprints/<N>/ .planning/agile/stories/
   ```

   With nothing changed there, there is nothing to commit. When git refuses the commit,
   print what it said and say the records are saved but not committed.
3. When a plan review in this run had findings fixed in the plan, record them now, as
   `build-plan.md` says, naming this commit only when it was made.
</step>

<step name="report">
In this order, leaving out what doesn't apply:

- The sprint and its branch.
- Each story worked on: done, failed with the failing lines, or not built and why. Under
  it, any files added to it with the reason, `unmarked` commits, and where its advisory
  findings are.
- Each story planned: its plan is saved, and the next `/cad-next` builds it.
- The suite's result after a side-by-side wave.
- Each story left out, with its reason. A held story goes back to be split at the
  sprint's review. When what held it needs no split, say that
  `agile.mjs story unhold --id <story>` lifts the hold once it is fixed.
- The commit, and that it is safe to `/clear`.
- What is next: `/cad-next` again. It builds while a story can still be built. When
  every story is done, or only held stories and the ones that build on them are left, it
  opens the sprint's review.

Start no second wave and no review.
</step>

</process>
