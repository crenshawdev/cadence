<purpose>
Ships every story accepted since the last release, under the version the release's branch was
named for. Scripts make every write. Nothing is pushed except the removal of the release's
own branch from the remote.
</purpose>

<process>

Every script call's `warnings[]` entries are shown once, on `ok:false` too.
When a step stops, say what it printed. Say that `/cad-release` goes on from there once that
is settled, and only then: where the `hint` names something to do first, that comes first.

<step name="branch">
```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" release-branch
```

- **`ok:true`:** keep its `branch` and `version`. When `on_branch` is false, run
  `git switch --no-overwrite-ignore '<branch>'`. When git refuses, print what it said and
  end.
- **`release-branch-released`:** the version is tagged and only its branch is left. Go to
  **Close** with the answer's `version`.
- **`release-version-unanswered`:** no release is open, so there is nothing to ship. Say so
  and end. `/cad-next` opens the next one.
- **Any other `ok:false`:** print `detail` and `hint` and end.
</step>

<step name="gather">
```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" release gather
```

On `ok:false`, print `detail` and `hint` and end.

When `unfinished` isn't null, an earlier run stopped partway through that version. Say which
one, and go on from what its `next` names:

- `merge`: **Commit**, with its `version` and its `main`.
- `tag`: **Tag**.
- `close`: **Close**.

Otherwise, when `epics` is empty, say nothing was accepted since the last release and end.
</step>

<step name="show">
Show, from that answer:

- the version
- each epic by ID and name, with its stories under it: the ID, what it delivers and its
  requirements. Stories with no epic come last
- the requirements that ship, and the ones still open, which stop nothing. One ships once
  every story that names it has landed
- what `not_moved` lists, by repository and story: those commits are in a nested repository,
  stay on the branch they are on there, and aren't part of this merge or its tag
- any release in `skipped`
</step>

<step name="files">
```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" release files --version '<version>'
```

On `ok:false`, print `detail` and `hint` and end. When `files` is empty, go on to **write**.
Otherwise commit those files on the release's branch, under the protected-branch guard
(`references/git-guard.md`, rail 1). This doesn't depend on `planning.commit_docs`, since
they aren't planning files:

```
git add -- <the paths in files>
git diff --cached --quiet -- <the paths in files>
git commit -m "chore: set release <version> files" -- <the paths in files>
```

Skip the commit when the `git diff` exits 0: nothing is staged for those paths, so it was made
already. When git refuses, print what it said and end. This comes before **write**, since the
record names the branch's commit at that moment.
</step>

<step name="write">
```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" release write --version '<version>'
```

On `ok:false`, print `detail` and `hint` and end. Keep its `main`.
</step>

<step name="commit">
**Commit.** Unless `planning.commit_docs` is false, commit the release's record on its
branch, under the protected-branch guard (`references/git-guard.md`, rail 1):

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/config.mjs" get planning.commit_docs
git add -- .planning/agile/releases/<version>/
git commit -m "docs: release <version>" -- .planning/agile/releases/<version>/
```

Skip the commit when `git diff --cached --quiet -- .planning/agile/releases/<version>/` exits
0: it was made already. When git refuses, print what it said and end.
</step>

<step name="merge">
**Merge.** When `main` is null, say that `git.protected_branches` names no main branch, and
end. Otherwise:

```
git switch --no-overwrite-ignore '<main>'
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" release merge --version '<version>'
```

When git refuses the switch, print what it said and end.

On `release-changed`, the branch changed after the record was written. Print its `files`,
switch back with `git switch --no-overwrite-ignore '<branch>'`, and go through **files**,
**write**, **Commit** and **Merge** again, once, so entries added since are caught. When it
answers that a second time, or on any other `ok:false`, print `detail` and `hint` and end: nothing was merged.
</step>

<step name="tag">
**Tag.**

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" release tag --version '<version>'
```

On `ok:false`, print `detail` and `hint` and end.
</step>

<step name="close">
**Close.** This removes the release's branch, here and on the remote, so the next release
gets one of its own:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" release close --version '<version>'
```

On `wrong-branch`, you are still on that branch: run the `git switch` its `hint` names and
make the call again. On any other `ok:false`, print `detail` and `hint` and end. The release
is merged and tagged by then, so say that too.
</step>

<step name="report">
Report the version, how many stories shipped, the merge commit, the tag, where the branch was
removed, the requirements still open, and that HEAD is on the main branch. Say that the main
branch and the tag are only on this machine until `/cad-land` publishes them, and that
`/cad-next` asks for the next version. When this run only closed, report only that. The run
ends.
</step>

</process>
