<purpose>
Turns what is at the top of the backlog into stories that are ready to plan. A script makes
every write.
</purpose>

<process>

<step name="read">
```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" backlog show
```

On `ok:false`, print `detail` and `hint` and end. From the top, these need refining:

- an item that isn't cut into stories;
- a story whose status is `backlog`;
- a `ready` story with a reason in `held`: a build held it, or a sprint sent it back.

Skip the other ready stories. With none to refine, say so and end. When ready stories wait below
the first item that isn't split, tell the user that sprint planning doesn't list them until it is
split, and that `/cad-backlog <story> to top` moves one up so it can be planned first.
</step>

<step name="propose">
Choose how many to take from the top: enough for the next sprint, going by how much each
one holds.

For an item, work from its name, outcome, requirements, spine decisions and `done_when`
lines. For a story, get the same from `item` in
`agile.mjs story show --id <story>`. Read the code only as far as you need to name the files
each story will change.

Propose stories. Each one delivers something by itself, and holds:

- what it delivers;
- its acceptance lines, one check a line, each one that Cadence can run or a person can see
  fail;
- the files it will change;
- the stories it builds on;
- the requirements it delivers itself, out of its item's. A requirement ships only when
  every story that names it has landed, so name it on the stories that deliver it and on no
  others;
- its size, S, M or L, by the work in it, never in hours.

The item's `done_when` lines are met by its stories together, and stay on the item. Cut
where something is unknown, never to reach a number, and stop when the next cut would leave
a part nobody would accept by itself. An L is split.

**A held story:** `held` says why.

- Too big, or it failed its check twice: split it where the reason says. When it needs work
  no story delivers, split that work out, and have the rest build on it.
- It needs something else that is settled now, such as an answer or a file: propose to lift
  the hold, with any change the story needs.

When a story that is split has others building on it, `built_on_by` in its `story show`
lists them. Say which of the new parts each one needs, and show that with the proposal.
</step>

<step name="ask">
One ask for the stories and their sizes (`references/seam-ask-user.md`). Show each story
with its item, what it delivers, its size and, for a split, which story builds on which
part. Name every acceptance line whose check costs money, such as one that runs a model, and
how many runs one check takes.

- header: "Stories"
- question: "{the stories}\n\nMake these {count} stories from the top {N} entries? Nothing is written until you approve."
- options:
  - "Approve (recommended) - write the stories as shown"
  - "Change - I'll say what changes, or how many entries to take"

Change what the user says and ask again. Split whatever they call an L.
</step>

<step name="write">
Write each payload with the Write tool to a scratch file. `<story>` in a payload is:

```json
{"delivers": "A user can download their orders as CSV",
 "acceptance": ["`npm test -- export` passes a test that downloads two orders and reads both back"],
 "files": ["src/export.js", "test/export.test.js"],
 "builds_on": ["ST-3", 1], "size": "S", "requirements": ["EXP-01"]}
```

In `builds_on`, a number is an earlier story in the same list, counted from 1.

- **An item:** `agile.mjs backlog cut --id <item> --payload <file>`, with
  `{"stories": [<story>, ...]}`.
- **A story that only changes:** `agile.mjs story edit --id <story> --payload <file>`, with
  just the changed fields. When nothing changes, skip it.
- **A story that is split:** run `agile.mjs story show --id <story>` first. When its record
  or its `built_on_by` isn't what you proposed from, go back to the proposal for it.
  Then `agile.mjs story split --id <story> --payload <file>`, with
  `{"rev": "<its rev>", "stories": [<story>, ...], "repoint": [{"story": "ST-9", "parts": [2]}]}`.
  The first part keeps the old ID. `repoint` names which parts each story that builds on it
  needs, and everything is written together.

- **A hold that is lifted:** `agile.mjs story unhold --id <story>`. It is ready already.

Each call starts with `node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs"`.

Then move each story that isn't ready yet, in order, and not the ones that were only
re-pointed:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" story move --id <story> --to ready
```

On any `ok:false`, print `detail` and `hint`, commit what was written, and end.
</step>

<step name="commit">
Unless `planning.commit_docs` is false, commit the records under the protected-branch guard
(`references/git-guard.md`, rail 1). Take only the paths that exist: `sprints/` isn't there
before the first sprint, and git refuses the whole commit over one missing path. When
`git status --porcelain -- .planning/agile/backlog.md` prints a line with a `D`, an old list
was moved into the backlog: run
`git rm --cached --quiet --ignore-unmatch -- .planning/agile/backlog.md`, and add
that path to the commit but not to `git add`, which refuses a file that is gone.

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/config.mjs" get planning.commit_docs
git add -- .planning/agile/backlog.json .planning/agile/stories/ .planning/agile/sprints/
git commit -m "docs: refine the backlog" -- .planning/agile/backlog.json .planning/agile/stories/ .planning/agile/sprints/
```

When git refuses, print what it said, and say the stories are saved but not committed and
that those two commands commit them.
</step>

<step name="report">
Run `agile.mjs step` once more. Report each story made ready, with its size, what it
delivers and its item, then the commit, and the step that call names as the next. The run
ends.
</step>

</process>
