<purpose>
The agile path's build, the body of `/cad-next`'s `build` arm. It is handed the
sprint number the `step` call answered, written N below. The run switches to the
sprint's branch, asks the script for the wave and moves a planned sprint to
building. Every call runs in the main tree on the sprint's branch, and a script
makes every write.
</purpose>

<process>

<step name="branch">
Step 1. One call:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" sprint branch --id <N>
```

On `ok:false`, print `detail` and `hint`, one line each, and end, having written
nothing. Switch only when the answer's `on_branch` is false: run
`git switch '<branch>'` with the answer's `branch` single-quoted, and if git
refuses, print what git said and end.

A run started from the release branch after the sprint's first build gets the
sprint's own branch from this call like any other, with `on_branch` false, so the
switch follows and the run goes on from that branch's records. Nothing else tells
the cases apart, and this file never deletes or renames a branch.
</step>

<step name="wave">
Step 2. After the switch, so the answer reads the sprint branch's records:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" sprint wave --id <N>
```

On `ok:false`, print `detail` and `hint`, one line each, and end. The model reads
no record to pick or group stories: the answer is all it has.
</step>

<step name="nothing">
Step 3. When the answer's `stories` holds no story, say why from the answer, each
story in `left_out` with its `reason`, and end with nothing written.

- A story marked `held` is named as held, with why, and the run says the sprint's
  review is where it goes back to be split. It is never planned again here: the
  wave leaves it out. When every story left is held or builds on a held one
  (`held_on`), also say that `/cad-next` keeps answering the build step for this
  sprint until the sprint's review is built.
- With no story left out, every story is done: say the sprint's review is next and
  to run `/cad-next` again.
</step>

<step name="first">
Step 4. When the answer's `sprint_status` is `planned`, this is the sprint's first
build:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" sprint move --id <N> --to building
```

On `ok:false`, print `detail` and `hint`, one line each, and end. A `building`
sprint makes no move.
</step>

</process>
