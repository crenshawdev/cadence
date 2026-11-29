<purpose>
The agile path's one command: ask the project's files what comes next and do
it. A script writes every file of a release, so nothing under `.planning/agile/`
is written or edited by hand here.
</purpose>

<process>

<step name="next">
Parse `$ARGUMENTS`: an optional `--brief <folder>`, the folder of a finished
Seldon design. Then ask:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" next
```

- `ok:false` with reason `switch`, with `--brief` -> an old-path project whose
  release has landed, or one whose move stopped partway: Read
  `${CLAUDE_PLUGIN_ROOT}/cadence-core/workflows/agile-start.md` and follow it,
  then go to `commit`.
- Any other `ok:false`, and `switch` without `--brief` -> print `detail` and
  `hint`, one line each, and stop.
- `release` is a name -> that release is open: go to `commit`. With `--brief`,
  say in one line that the design wasn't read because {release} is still open.
- `release` is null, with `--brief` -> Read
  `${CLAUDE_PLUGIN_ROOT}/cadence-core/workflows/agile-start.md` and follow it,
  then go to `commit`.
- `release` is null, without it -> Read
  `${CLAUDE_PLUGIN_ROOT}/cadence-core/workflows/agile-design.md` and follow it,
  then go to `commit` unless it stopped.
</step>

<step name="commit">
One Bash step, after a start and on an open release alike, so a project's first
start, cut short before its commit, is finished by the next run:

```
git rev-parse --git-dir >/dev/null 2>&1 || git init
git cat-file -e HEAD:./.planning/agile/release.md 2>/dev/null && echo COMMITTED
git check-ignore .planning/agile/release.md .planning/records/state.json .planning/records/.gitignore >/dev/null && echo IGNORED
git rev-parse -q --verify HEAD >/dev/null || echo NO_COMMITS
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/config.mjs" get \
  planning.commit_docs git.protected_branches git.on_protected git.base_branch
```

Make no commit on `IGNORED` or with `planning.commit_docs` false, nor on
`COMMITTED` for a release that was already open. After a start `COMMITTED` is
about the release before this one, so it doesn't count, and the start has
settled its branch. On a release that was already open, unless it printed
`NO_COMMITS` (there is nothing to branch from), Read
`${CLAUDE_PLUGIN_ROOT}/cadence-core/references/git-guard.md` and apply section 1.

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
After a start:

```
Release: {release}, {N} epics in .planning/agile/
Switched: {N of start's switched.archive} paths archived into .planning/_archive-old-path/, the line left out unless this run's start switched
Setup: {each answer this run wrote, the line left out when it asked nothing}
Repository: {created, or "not created - " and why, the line left out unless it was asked for}
Commit: {hash, or "none - " and why}
On no epic: {the `uncovered` requirement IDs, the line left out when empty}
```

On a release that was already open, the `Release: {release}` line, with
`Commit:` after it only when this run made one or tried to.
</step>

</process>
