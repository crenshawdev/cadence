<purpose>
The agile path's one command: it starts a release from a Seldon design with
`--brief`. A script writes every file of a release, so nothing under
`.planning/agile/` is written or edited by hand here.
</purpose>

<process>

<step name="start">
Parse `$ARGUMENTS`: an optional `--brief <folder>`, the folder of a finished
Seldon design.

- With `--brief` -> Read
  `${CLAUDE_PLUGIN_ROOT}/cadence-core/workflows/agile-start.md` and follow it,
  then go to `commit`.
- Without it, and `.planning/agile/release.md` there -> a start was cut short
  before its commit: go to `commit`, which finds what is still uncommitted.
- Without it, and no release -> print one line, "A start takes a Seldon design
  folder: run /cad-agile --brief <design folder>.", and stop.
</step>

<step name="commit">
One Bash step, after a start or on a run without `--brief` that found a release,
so a start cut short before its commit is finished by the next run, which
answers `Commit: none - nothing to commit` when nothing is left:

```
git rev-parse --git-dir >/dev/null 2>&1 || git init
git cat-file -e HEAD:./.planning/agile/release.md 2>/dev/null && echo COMMITTED
git check-ignore .planning/agile/release.md .planning/records/state.json .planning/records/.gitignore >/dev/null && echo IGNORED
git rev-parse -q --verify HEAD >/dev/null || echo NO_COMMITS
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/config.mjs" get \
  planning.commit_docs git.protected_branches git.on_protected git.base_branch
```

Make no commit on `IGNORED` or with `planning.commit_docs` false. `COMMITTED` is
about the release before this one, so it doesn't count, and the start has
settled its branch.

Then commit the release, its setup, a switch's moves and nothing else the user
has staged, and push nothing. First stage the switch, which writes only git's
index and answers `paths: []` on any other start:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" stage-switch
```

On its `ok:false`, go on to `report` with its `detail`. Otherwise add each of
its `paths`, in single quotes, at the end of the `git commit` line, never the
`git add` line, and with any, the message is "docs: move to the new path and
start the release":

```
set -- .planning/agile/project.md .planning/agile/REQUIREMENTS.md .planning/agile/release.md .planning/agile/epics .planning/records/state.json .planning/records/.gitignore
for f in .planning/config.json .github/cadence/coverage-policy.json; do [ -f "$f" ] && ! git check-ignore -q "$f" && set -- "$@" "$f"; done
git add -- "$@"
git --literal-pathspecs commit -m "docs: start the release" -- "$@" '<each path stage-switch named>'
```

Nothing here ends the run: when the guard stops the commit or git refuses it,
go on to `report` with the reason.
</step>

<step name="report">
After a start, or on a run that only committed, the `Commit` line alone:

```
Release: {release}, {N} epics in .planning/agile/
Switched: {N of start's switched.archive} paths archived into .planning/_archive-old-path/, the line left out unless this run's start switched
Setup: {each answer this run wrote, the line left out when it asked nothing}
Repository: {created, or "not created - " and why, the line left out unless it was asked for}
Commit: {hash, or "none - " and why}
On no epic: {the `uncovered` requirement IDs, the line left out when empty}
```
</step>

</process>
