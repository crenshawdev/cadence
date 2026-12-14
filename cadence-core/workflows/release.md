<purpose>
The release, which the user runs when they decide to: it ships every story
accepted since the last release. The version is the release branch's own,
`release/<version>`, named when the branch was made. The stories and the
requirements report are shown, and the run writes the release's record on the
release branch, commits it, merges the release branch into main, tags the merge
commit, then deletes the release branch here and on its remote and clears its
name, since every release gets a branch of its own. A script makes every write,
and the model edits no agile file itself. The branch's delete on the remote is
the only push, and no epic is closed.
</purpose>

<process>

<step name="branch">
Step 1. The record is the release branch's, so the run starts there:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" release-branch
```

On `ok:false` with reason `release-branch-released`, the version is tagged and
only its close is left: hold the answer's `version`, go to step 10 with it, then
step 12, and end. On `ok:false` with reason `release-version-unanswered`, say no
release is open, so there is nothing to release, and end. On any other
`ok:false`, print `detail` and `hint`, one line each, and end, having asked and
written nothing. On `ok:true`, switch only when the answer's `on_branch` is
false: run `git switch --no-overwrite-ignore '<branch>'` with the answer's
`branch` single-quoted, since git's default writes over an ignored local file the
target branch tracks, and if git refuses, print what git said and end, having
asked and written nothing. Hold that `branch` as the release branch's name and
the answer's `version` as the release's version.
</step>

<step name="gather">
Step 2. One call, which writes nothing:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" release gather
```

On `ok:false`, print `detail` and `hint`, one line each, and end, having asked
and written nothing. When the answer's `unfinished` isn't null, an earlier run
wrote a release and stopped, and its `next` is the call that comes next (`merge`,
`tag` or `close`): ask for no version, go to the `resume` step and read no
further here. When `epics` lists no story, say nothing has been accepted since the last release
and end, having asked nothing.
</step>

<step name="show">
Step 3. Show what the answer holds and read no record yourself. Each epic in the
order the answer gives them, by its ID and name (the stories on no epic last), with
one line for each of its stories: its ID, what it delivers and the requirement
IDs it covers. Then the requirements report: the answer's `requirements.shipped`
and `requirements.open`, each listed, and one line saying open requirements stop
nothing.
</step>

<step name="version">
Step 4. Say the version, the one step 1 held, in one line: it is the release's
folder and its tag. Ask nothing: the version was named when the release branch
was made, and a release ships under its branch's version only.
</step>

<step name="write">
Step 5. The one write, with the version single-quoted:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" release write --version '<version>'
```

On `ok:false`, print `detail` and `hint`, one line each, and end: that call
wrote nothing, and nothing was merged or tagged. On `ok:true`, hold the answer's
`main` and the count of stories in its `record`'s `epics`.
</step>

<step name="commit">
Step 6. The record is committed on the release branch before it is merged. Read
`planning.commit_docs`:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/config.mjs" get planning.commit_docs
```

Unless it is false, stage and commit the release's folder, by path. The message
is `docs: release <version>`, and the protected-branch guard applies
(`references/git-guard.md` rail 1). Run the commit only when the
`git diff --cached --quiet` line exits 1, which means there is something staged;
when it exits 0 an earlier run already committed the record, so make no commit:

```
git add -- .planning/agile/releases/<version>/
git diff --cached --quiet -- .planning/agile/releases/<version>/
git commit -m "docs: release <version>" -- .planning/agile/releases/<version>/
```

Any other exit is git refusing, and so is a refused `git add` or `git commit`:
print what git said and end, saying the next `/cad-release` finishes the release.
</step>

<step name="main">
Step 7. The merge is made with HEAD on main. Switch to the branch the write's
answer names as `main`, single-quoted:

```
git switch --no-overwrite-ignore '<main>'
```

When that answer's `main` is null, or git refuses the switch, print what git said
(or that `git.protected_branches` names no main), say the next `/cad-release`
finishes the release, and end.
</step>

<step name="merge">
Step 8. Merge the release branch into main:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" release merge --version '<version>'
```

On `ok:false`, print `detail` and `hint`, one line each, and when the answer holds
`files`, list them; say nothing was merged and that the next `/cad-release`
finishes the release, and end.
</step>

<step name="tag">
Step 9. Tag the merge commit:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" release tag --version '<version>'
```

On `ok:false`, print `detail` and `hint`, one line each, say the next
`/cad-release` finishes the release, and end.
</step>

<step name="close">
Step 10. Delete the release branch on its remote and here, and clear its name,
so the next release gets a branch of its own:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" release close --version '<version>'
```

On `ok:false`, print `detail` and `hint`, one line each, say the next
`/cad-release` finishes the release, and end.
</step>

<step name="resume">
Step 11, which only step 2 sends the run to. The answer's `unfinished` names the
version a stopped run wrote, the call that comes `next` (`merge`, `tag` or
`close`), `main` and its `stories`. Say which version was stopped and which call
comes next, and ask for no version: it is the unfinished one's. Gather and write
nothing new.

1. Make step 6 again with that version, so a record written and never committed is
   committed. A commit with nothing to commit is no failure.
2. Switch to the branch `unfinished.main` names, single-quoted, as step 7 does,
   never a name of your own. When it isn't there, or git refuses, end as step 7
   does.
3. Go on from the call `next` names: for `merge`, step 8, step 9 and step 10; for
   `tag`, step 9 and step 10; for `close`, step 10. Each call takes the version
   as `unfinished.version`, single-quoted.
4. When `release merge` is refused `release-changed`, the release branch changed
   after the record was cut: switch back to the release branch held from step 1
   with `git switch --no-overwrite-ignore '<branch>'`, make step 5's call with the
   unfinished version, make step 6 again, and go on from step 7 with the new
   answer's `main`. Do this once: a second `release-changed` prints `detail` and
   `hint` and ends.

End with step 12's report, its story count from `unfinished.stories`, or from the
record the re-cut wrote.
</step>

<step name="report">
Step 12. The version, how many stories shipped, the merge commit (or that main
already held it), the tag, that the release branch was deleted here and on the
remote the close's answer names (or that it had none there), that the next
`/cad-next` asks for the next release's version, that HEAD is on main, that
main and the tag aren't pushed and `/cad-land` pushes them, and the requirements
the gather listed as still open. A run that only closed names the version and
the close alone.

The run ends here. It starts no other step.
</step>

</process>
