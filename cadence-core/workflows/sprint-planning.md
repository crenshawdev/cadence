<purpose>
Sprint planning, the agile path's step when a story is ready and no sprint is
open: the ready stories are listed with their sizes, a set is suggested and
the user picks the sprint. The run ends at a planned sprint. A script makes
every write.
</purpose>

<process>

<step name="list">
Step 1. One call, which writes nothing:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" sprint ready
```

On `ok:false`, print `detail` and `hint`, one line each, and end, having asked
and written nothing. With an empty `stories` list, say no story is ready and
end. The model reads no story record itself: this listing is all it has.
</step>

<step name="show">
Step 2. Show every ready story in backlog order, one line each: its ID, what it
delivers, its size, its epic or that it is standalone, the stories it builds
on, and its dependency problem when it has one.
</step>

<step name="suggest">
Step 3. Choose the set to suggest from the listing alone, and word the reason
yourself. Work to two rules: the stories that name an epic all name the same
one, and no story builds on one that is neither done nor in the set. Leave out
any story with a dependency problem. No limit applies to how many stories the
set holds. Check the set:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" sprint ready --set <story IDs, comma separated>
```

On `ok:false`, change the set to meet what `detail` names and check again.
Nothing is shown as suggested until a set passes the check. When no set
passes, say why and end with nothing written. Then mark the suggested stories
in the listing and give the reason.
</step>

<step name="size">
Step 4. A set's size is its count of S and M stories: how many S stories and
how many M stories it holds, with no total and no score. State it for the
suggested set.
</step>

<step name="ask">
Step 5. Ask once, after the listing and the suggestion:

- header: "Sprint"
- question: "Plan the sprint with the suggested set ({N} stories: {s} S, {m} M)? Nothing is written until you answer."
- options:
  - "Suggested set (recommended) - plan the sprint with {the IDs}"
  - "Free pick - I'll say which stories, by their IDs"

A pick of zero stories ends the run with nothing written. Step 6's check
refuses any picked ID the listing doesn't hold, a held story included.
</step>

<step name="write">
Step 6. Check the pick first, whichever option the user took:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" sprint ready --set <the pick's story IDs, comma separated>
```

On `ok:false`, print `detail` and `hint`, one line each, and end with nothing
written. On `ok:true`, the epic is the one this answer names, empty when every
picked story is standalone, and never the suggestion's epic. Write the pick to
a scratch file with the Write tool, holding that epic and the pick's stories in
backlog order and nothing else:

```
{"epic": "<the answer's epic>", "stories": ["<story ID>", "<story ID>"]}
```

Then make the sprint:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" sprint add --payload <file>
```

On `ok:false`, print `detail` and `hint`, one line each, and end: that call
wrote nothing. The answer's `record.number` is the new sprint's number, N.
</step>

<step name="commit">
Step 7. Read `planning.commit_docs`:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/config.mjs" get planning.commit_docs
```

Unless `planning.commit_docs` is false, stage and commit
`.planning/agile/backlog.json` and `.planning/agile/sprints/`, by path, which
also takes a closed sprint record an earlier stopped run left uncommitted. The message is
`docs: plan sprint N`, and the protected-branch guard applies
(`references/git-guard.md` rail 1):

```
git add -- .planning/agile/backlog.json .planning/agile/sprints/
git commit -m "docs: plan sprint N" -- .planning/agile/backlog.json .planning/agile/sprints/
```
</step>

<step name="report">
Step 8. The sprint's number, its stories with their sizes, the count of S and M
stories, and that the build is the next step. Then the commit.

The run ends here and starts no other step.
</step>

</process>
