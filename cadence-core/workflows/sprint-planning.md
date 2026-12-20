<purpose>
Picks the stories of the next sprint with the user. A script makes every write.
</purpose>

<process>

<step name="list">
```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" sprint ready
```

On `ok:false`, print `detail` and `hint` and end. With no story, say none is listed and end.
The list stops at the first item that isn't split, so ready stories below it aren't shown.

Show each one in backlog order: its ID, what it delivers, its size, its epic or that it has
none, what it builds on, and its `problem` when it has one. A story with a problem waits on
something that isn't done, sometimes several steps away, and can't be picked without it.
</step>

<step name="suggest">
Suggest a set from this list alone. All of its stories with an epic are from the same one,
and none builds on a story that is neither done nor in the set. Test it:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" sprint ready --set <story IDs, comma separated>
```

On `ok:false`, change it as `detail` says and test again. When no set passes, say what every
story is waiting for. When that is a held story, say that `/cad-next` won't get past it, and
that `agile.mjs story unhold --id <story>` lifts the hold once its reason is settled. End
with nothing written.
</step>

<step name="ask">
- header: "Sprint"
- question: "Plan the sprint with {the IDs} ({s} S, {m} M)? {Why these}. Nothing is written until you answer."
- options:
  - "Suggested set (recommended) - plan the sprint with these"
  - "Free pick - I'll say which stories, by their IDs"

Test a free pick with the same call. It can name a ready story that isn't in the list, by its
ID. The suggested set still comes from the list alone. On `ok:false`, say why and ask again.
When the user picks none, end with nothing written.
</step>

<step name="write">
Write this with the Write tool, with the `epic` the test answered, empty when there is none,
and the stories in backlog order:

```json
{"epic": "E-02", "stories": ["ST-4", "ST-5"]}
```

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" sprint add --payload <file>
```

On `ok:false`, print `detail` and `hint` and end. `record.number` is the sprint, N. Then,
unless `planning.commit_docs` is false, commit under the protected-branch guard
(`references/git-guard.md`, rail 1):

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/config.mjs" get planning.commit_docs
git add -- .planning/agile/backlog.json .planning/agile/sprints/
git commit -m "docs: plan sprint <N>" -- .planning/agile/backlog.json .planning/agile/sprints/
```

When git refuses, print what it said, and say the sprint is saved but not committed and that
those two commands commit it.

Report the sprint's number, its stories with their sizes, the commit, and that `/cad-next`
builds it. The run ends.
</step>

</process>
