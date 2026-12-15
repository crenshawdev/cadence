<purpose>
The agile path's one command: it adds an epic from a Seldon design (--brief) or
its own questions, asking the setup questions the first time. A project planned
in phases is archived first, once you say yes.
</purpose>

<process>

<step name="check">
One Bash step, which writes nothing:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" check
git check-ignore .planning/records/state.json .planning/records/.gitignore >/dev/null 2>&1 && echo IGNORED
git rev-parse -q --verify HEAD >/dev/null 2>&1 || echo NO_COMMITS
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/config.mjs" get planning.commit_docs
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" setup
```

On `ok:false` from `agile.mjs`, print `detail` and `hint`, one line each, and
stop, except for reason `agile-needs-converting`, which goes on to the ask: that
check gave no `digest`. Keep the check's `digest` and the setup's `open` list.
</step>

<step name="ask">
When the check answered `action: "switch"`, print what moves, a line left out
when its list is empty:

```
Archived into .planning/_archive-old-path/: {switch.archive, comma-separated}
Left where it is: {switch.leave, comma-separated}
Copied into .planning/agile/:
  {each line of switch.copy}
```

The copy group is `switch.copy`'s lines under its heading, and is left out when
that list is empty.

Ask once, no option recommended:

- header: "Switch"
- question: "Move this project to the agile path? Unfinished phases become backlog items."
- options:
  - "Switch - move them as listed"
  - "Stop - nothing is written"

On Stop, end the run.

When the check refused with `agile-needs-converting`, say in one line what
converting does: the open release becomes one epic, each unfinished story,
and each unfinished epic not yet cut into stories, becomes a backlog item, and
finished work is archived inside `.planning/agile/`. Ask once, no option
recommended:

- header: "Convert"
- question: "Convert this project to the agile path of this Cadence? Its other commands refuse it until you do."
- options:
  - "Convert - as described"
  - "Stop - nothing is written"

On Stop, end the run.

Then, when `open` lists anything, read
`${CLAUDE_PLUGIN_ROOT}/cadence-core/workflows/agile-setup.md` and run its ask
step before anything is written.
</step>

<step name="start">
After a yes to Convert, run the conversion first:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" convert
```

On `ok:false`, print `detail` and `hint` as above and end the run. Then start,
without `--expect` after a convert (the check gave no digest), which also
finishes a conversion stopped after its marker:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" start --expect <the check's digest>
```

On `ok:false`, print `detail` and `hint` as above and end the run. Otherwise:

```
git rev-parse --git-dir >/dev/null 2>&1 || git init
```

When `open` listed anything, run `agile-setup.md`'s write step: it
writes the identity the commit below uses.
</step>

<step name="commit">
Run after every `ok:true` start, even one that changed nothing.

```
git status --porcelain -- .planning/records/state.json .planning/records/.gitignore | grep -q . && echo UNCOMMITTED
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" stage-switch
```

Make no commit on `IGNORED` or with `planning.commit_docs` false. On
`stage-switch`'s `ok:false`, a guard stop or a git refusal, go to `report` with the reason and end the run: no epic is added. Commit when
`stage-switch` named `paths`, or the step printed `UNCOMMITTED`, or the check
printed `NO_COMMITS`; else the report says `Commit: none - nothing to commit`.

The commit takes the marker, the records ignore file and `stage-switch`'s paths,
nothing else the user staged, and pushes nothing. Add each path, single-quoted,
to the `git commit` line only. The message is "docs: convert to the agile path"
after a convert, else "docs: move to the agile path" when `stage-switch` named
paths, else "docs: start the agile path":

```
set -- .planning/records/state.json .planning/records/.gitignore
git add -- "$@"
git --literal-pathspecs commit -m "docs: move to the agile path" -- "$@" '<each path stage-switch named>'
```
</step>

<step name="report">
```
Switched: {N of start's switched.archive} paths archived, {N of start's switched.copy} things copied (switch or finish)
Marked: on the agile path (mark)
Already on the agile path (already, and no convert ran)
Converted: epic {convert's epic}, {convert's items} backlog items, {N of convert's archived} paths archived (convert)
Commit: {hash, or "none - " and why}
```
</step>

<step name="epic">
Read `${CLAUDE_PLUGIN_ROOT}/cadence-core/workflows/agile-epic.md` and follow it.
</step>

</process>
