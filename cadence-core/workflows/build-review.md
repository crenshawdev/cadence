# /cad-next build: the review section

A section of `build.md`, the agile path's build. It holds steps 9a and 9b, `risk` and `diff-review`: the reviews that follow every executor dispatch made for a story. The step that sends the run here Reads it, and every call runs in the main tree on the sprint's branch.

<step name="risk">
Step 9a. The risk step follows every dispatch the risk rule names. A story whose
range touches an answered risk surface gets a blocking risk review whatever the
settings say, and it isn't checked or done while the status call below refuses.

**Its range.** The head is HEAD. For a fix an adjudicated diff review asked for and
step 11's fix round, the base is the `first` of the open range the start form
answered for that dispatch, since each follows a dispatch whose risk step ran.

For the build's dispatch, and for a continuation of a dispatch that got no risk step,
the start form's answer is not the base. A run that stopped after the close and before
this step leaves the build's commits in a closed range, and the replay's start opens
at HEAD, past them. A dispatch that ended in a checkpoint, a `PLAN PARTIAL`, a turn cap
or an unusable return did the same: its range is closed and no risk step ran, so its
continuation's start opens at HEAD, past those commits. So after the close, run
`story show --id <story>` and take its `range` in order. For each entry, run the status
call below with that entry's `first` and `last` as its base and head, and read the row
of its `plans` that carries `wanted`: the base is the `first` of the earliest entry
whose row's `state` is neither `recorded` nor `skipped`, and HEAD when there is none.
The call's `ok` doesn't decide it: the status refuses while any closed range of the
sprint's stories in progress or in review is unsettled, this dispatch's own included. The close
extends the range the earlier dispatch left when HEAD hasn't moved since and adds an
entry when it has, so for a continuation that entry starts where the earlier dispatch
started either way. A continued build that had stopped takes the
start its open range kept, so the stopped build's commits are in the range.

A dispatch that landed no commit, HEAD still printing that base, gets the skip, and
no run call:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/planning.mjs" trace append --sprint <the sprint file> --story <the story's file> --family outcome --event risk_check_skipped --sha <that base>
```

Otherwise print HEAD once with `git rev-parse HEAD` and keep the sha as the range's
head, then:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/planning.mjs" risk-check run --sprint <the sprint file> --story <the story's file> --base <that base> --head HEAD
```

A `surfaces-unanswered` answer takes the one-time ask `references/risk-surface.md`
states, then the same call again.

A non-empty `matches` or `inconclusive: true` fires `risk_surface` as
`references/review-triggers.md` states, a story's fire. Its artifact is the range's
diff from that base to that head, written to a file in the scratch directory as shape
(c) of that file's payload step states, and deleted once the fire has settled.

**The fire's gate is `blocking`, whatever the resolve's review map says for
`risk_surface`.** A setting of `off` doesn't skip the fire, and `advisory`,
`deferred` and `adjudicated` are run as `blocking`. This is the one place the build's six files
leave that setting: the route, the config schema and `/cad-execute` still follow it.
On FAIL, a continuation `cad-executor` fixes the blocker and high findings in the
main tree under the story's key, with the commit scope `{sprint}-{story ID}` and
under step 9's range rule, or the user explicitly overrides.

**The fix is a range of its own.** Its base is the `first` the start form answered
for the fix dispatch, which is the head the failed fire was built from, and its head
is HEAD after its close. It gets `risk-check run` over that pair, as above. Its
review is the one narrowed re-arm under `references/triage-gate-blocking.md`'s
one-round cap, fired whether or not that run matched and named by that pair, so its
receipt carries those two ends.

Then, once for each range with its own literal ends, the first fire's base with the
head that fire was built from, never HEAD read again, and the fix's pair when there
was a fix:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/planning.mjs" risk-check status --sprint <the sprint file> --story <the story's file> --base <that range's base> --head <that range's head>
```

While either refuses, the story is not checked and not done: it isn't moved to
`review`, and the run goes to step 12 naming it.

**A clone the story's `range` holds an entry for gets this step in its own repository**,
for each such `<dir>`, beside the project's. Its base is read by the rule above over
that clone's own entries, and its head is the clone's HEAD, printed once with
`git -C <dir> rev-parse HEAD`. A clone whose HEAD still prints the base gets the skip
with that base as `--sha`. Otherwise:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/planning.mjs" risk-check run --sprint <the sprint file> --story <the story's file> --repo <dir> --base <that clone's base> --head <that clone's head>
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/planning.mjs" risk-check status --sprint <the sprint file> --story <the story's file> --repo <dir> --base <that clone's base> --head <that clone's head>
```

A fix's range and a continuation's base are taken the same way over the clone's entries.
The fire is the project's fire in three things. Its artifact is the clone's range diff,
read with `git -C <dir> diff <that clone's base> <that clone's head>`. Its adjudication
record is written with `--repo <dir>`, at every settle, a clean one included, with its
citations and any `fix_file` spelled as paths inside the clone, as that diff spells
them. Its receipt names the clone's two ends. The story is not moved to `review` while
any repository's status refuses.
</step>

<step name="diff-review">
Step 9b. The diff review fires for every story, after the story's build and again
after each fix round, before the story's check, as its gate resolves, and it reads no
field of the story.

**The key decides whether it fires in a build.** With
`review.triggers.diff.when` at `phase_end`, as step 5's settings call read it, no
story's diff review fires in a build, and the sprint's review fires one over the
sprint's branch. Any other value, `null` included, means `per_plan`, and the review
fires for every story as above, the way `execute.md` reads the key in `locate`.
Every place in the build's six files that sends a story to this review sends it only when the
key isn't `phase_end`: the
build's dispatch, a continuation's, the fix round, the reviews after a wave's merges
and the unfinished arm. The risk step stays per story and blocking, as step 9a
states it. A build never fires the sprint's review itself.

Fire the `diff` trigger as `references/review-triggers.md` states, a story's fire,
with the sprint and the story where it names the phase and the plan, and the refs
`{base_ref, head_ref}`. After a build's or a continuation's dispatch:

- A dispatch that landed no commit, told the way step 9a tells it, fires no diff
  review. The run says so in one line and goes on.
- Otherwise the refs are the `first` and the `last` of the final entry of the story's
  `range`, read with `story show --id <story>` after the close. That is the entry this
  dispatch's close wrote or extended. A continuation of a dispatch that got no risk
  step also fires one for each earlier entry from the one step 9a takes its base at,
  each over its own `first` and `last`: a pair across two entries would hold what
  another story committed between them.
- An earlier entry is not this fire's, except as that continuation takes it. Step
  5f's gate already owes each closed range its own review before any dispatch.

The fire runs through `review-panel` where that file's step 4 sends it.

A fix round's fire, step 11's and step 5f's for a story an earlier run's check
failed, comes after that round's risk step and before the move to `review`, with the
fix's own refs: the base is the `first` of the open range the start form answered for
the fix's dispatch, as step 9a takes it, and the head is HEAD after the close.

The gate comes from the fire's own resolve. `off` fires nothing. `advisory` fires
and the run goes on to the check, its findings file named by the refs,
`REVIEW-diff-<short first>-<short last>.md`, each end as `git rev-parse --short=16`
prints it, the one length the fire's records are named and looked up by. The other
gates act as `references/triage-gate.md` routes them.

A fix a gate calls for, a blocking FAIL's or the findings the user picked under
`adjudicated`, is made by a continuation `cad-executor` in the main tree under the
story's key, with the commit scope `{sprint}-{story ID}` and under step 9's range
rule, before the story is checked. When the user picks findings to fix, the fire's
adjudication record and its receipt are written after that continuation's close,
never before it, at every severity. A run that stops between the pick and the fix
leaves no record, and a later run fires the review again.

**A clone the story's `range` holds an entry for gets its own `diff` fire**, for each
such `<dir>`, beside the project's and under the same `review.triggers.diff.when` rule
and gate. Its refs are the `first` and `last` of that clone's own entry, chosen by the
rules above over the clone's entries: the final entry after a dispatch, the earlier
ones a continuation takes, and the fix's own range in a fix round.

- **The clone's own entry decides whether it fires.** The clone's fire is made even
  when the project's side of the dispatch landed no commit, so a story that commits
  only in a clone is still reviewed. The no-commit bullet above holds only the
  project's fire. A clone whose own entry gained no commit in the dispatch fires none.
- **The payload reference is one text on every path.** A clone fire never passes the
  bare refs object `{base_ref, head_ref}`, since the reviewer runs in the project's
  cwd, where the clone's shas don't resolve. The reference is the text
  `git -C <dir> diff <first>..<last>`, with `<dir>` and both ends filled in. That
  one text is the artifact the reviewer resolves, the reference the inline payload
  names, and the string the workflow path passes as `artifact`, whichever path
  `references/review-triggers.md` step 4 sends the fire down. In the build's six files' every
  `git -C <dir>` command, step 9a's and step 5f's included, `<dir>` is filled in
  single-quoted, a `'` inside it written as `'\''`, because a clone's directory may
  hold a space and the reviewer runs the reference as given.
- **The discriminator** is `<short first>-<short last>`, each end as
  `git -C <dir> rev-parse --short=16` prints it. The records folder is shared by the
  project and every clone and the name carries no repository, so a clone's ends are
  spelled 16 long, as the project's are, the spelling step 5f tests the record's name by.
- **The settle is written with `--repo <dir>`**: the adjudication record at `blocking`
  and `adjudicated`, the `deferred record` member at `deferred`. The fire's `--base`
  and `--head` are the clone's two ends, and citations and any `fix_file` are spelled
  as paths inside the clone.
- The story is not moved to `review` while any repository's `diff` review is
  unsettled.
</step>
