<purpose>
Part of agile.md: adds one epic with its rough items, from a Seldon design or from the
user's answers, and commits it. Open work never stops it.
</purpose>

<process>

<step name="add">
**Where its items go.** With other items in the backlog (`agile.mjs backlog show`), ask, with
none recommended. With none, use `bottom` and don't ask.

- header: "Backlog"
- question: "Should this epic's items go at the top or the bottom of the backlog?"
- options:
  - "Top - they come before everything there now"
  - "Bottom - they come after it"

**From a design** (`--brief <folder>`): write a leading `~` out as the home folder, put the
path in single quotes, and write a `'` inside it as `'\''`:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" epic intake --brief '<folder>' --at <top|bottom>
```

The script reads the design. Don't retype any of it.

**From the user,** ask for the epic, then for its items one at a time until they say that's
all:

- header: "Epic"
- question: "What is this epic called, and what should it achieve once it's done?"
- header: "Item"
- question: "What is the next rough item, and what must be true when it's done? Say that's all when there are no more."

Write the answers with the Write tool to `payload.json` in a scratch folder, made with
`D="$(mktemp -d "${TMPDIR:-/tmp}/cad-XXXXXX")"`:

```json
{"name": "Exports", "outcome": "Users can take their data with them",
 "items": [{"name": "Export to CSV", "done_when": ["A user can download all their orders as a CSV file"]}]}
```

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" epic intake --payload <D>/payload.json --at <top|bottom>
```

On `ok:false`, nothing was added. Print `detail`, every entry of `issues` and `hint`, and go
to the report. `resumed: true` means an earlier run had added this epic and stopped before
committing it: nothing was added twice.
</step>

<step name="commit">
Commit exactly the `paths` the call answered, when `commit` is true. The protected-branch
guard applies (`references/git-guard.md`, rail 1), unless it was answered in this run. For a
path that is gone from disk, run `git rm --cached --quiet --ignore-unmatch -- <path>` in place
of `git add`, which refuses it:

```
git add -- <each path>
git commit -m "docs: add epic <epic ID>" -- <each path>
```

When one of those files held the user's own edits before this run, say so before committing.
When `commit` is false, say that the records stay local.
</step>

</process>
