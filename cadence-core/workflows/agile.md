<purpose>
The agile path's one command: it archives an old-path project's files after you
say yes, or marks a project that has none. A script makes every write.
</purpose>

<process>

<step name="check">
One Bash step, which writes nothing:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" check
git check-ignore .planning/records/state.json .planning/records/.gitignore >/dev/null 2>&1 && echo IGNORED
git rev-parse -q --verify HEAD >/dev/null 2>&1 || echo NO_COMMITS
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/config.mjs" get planning.commit_docs
```

On `ok:false` from `agile.mjs`, print `detail` and `hint`, one line each, and
stop. Keep the check's `digest`.
</step>

<step name="ask">
Only when the check answered `action: "switch"`. Print what moves, one line each,
a line left out when its list is empty:

```
Archived into .planning/_archive-old-path/: {switch.archive, comma-separated}
Left where it is: {switch.leave, comma-separated}
```

Then ask once, with no option recommended:

- header: "Switch"
- question: "Move this project to the agile path? The old path's files go to .planning/_archive-old-path/ as they are, and the old path's commands stop working here."
- options:
  - "Switch - move them as listed"
  - "Stop - nothing is written"

On Stop, end the run.
</step>

<step name="start">
```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" start --expect <the check's digest>
```

On `ok:false`, print `detail` and `hint`, one line each, and end the run.
</step>

<step name="commit">
One Bash step, run after every start that answered `ok:true`, not only one that
changed something: a switch whose commit was cut short has dropped its list, so
the next start changes nothing, and this step commits the moves then.

```
git rev-parse --git-dir >/dev/null 2>&1 || git init
git status --porcelain -- .planning/records/state.json .planning/records/.gitignore | grep -q . && echo UNCOMMITTED
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" stage-switch
```

Make no commit on `IGNORED` or with `planning.commit_docs` false. On
`stage-switch`'s `ok:false`, go on to `report` with its `detail`. Commit when
`stage-switch` named `paths`, or when the step printed `UNCOMMITTED` or the check
printed `NO_COMMITS`. With none of those the report says `Commit: none - nothing
to commit`.

The commit takes the marker, the records ignore file, the paths `stage-switch`
named and nothing else the user has staged, and pushes nothing. Add each of
those paths, in single quotes, at the end of the `git commit` line, never the
`git add` line. The message is "docs: move to the agile path" when
`stage-switch` named paths, and "docs: start the agile path" when it named none:

```
set -- .planning/records/state.json .planning/records/.gitignore
git add -- "$@"
git --literal-pathspecs commit -m "docs: move to the agile path" -- "$@" '<each path stage-switch named>'
```

When the guard stops the commit or git refuses it, go on to `report` with the
reason.
</step>

<step name="report">
```
Switched: {N of start's switched.archive} paths archived into .planning/_archive-old-path/, when the start's action was switch or finish
Marked: .planning/ is on the agile path, when the action was mark
Already on the agile path, when the action was already
Commit: {hash, or "none - " and why}
Adding an epic isn't built yet.
```
</step>

</process>
