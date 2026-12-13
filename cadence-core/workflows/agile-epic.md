<purpose>
Read on demand by agile.md, after setup: it adds one epic, from a Seldon design
with --brief or from the user's own answers, commits it and says what comes
next. Open epics, sprints and stories never stop it.
</purpose>

<process>

<step name="add">
**Where the items go.** Ask once, through the ask-user seam
(`references/seam-ask-user.md`), before the intake call. No option is
recommended. The answer is `<at>` in the call below, `top` or `bottom`.

- header: "Backlog"
- question: "Should this epic's items go at the top or the bottom of the backlog?"
- options: "Top", "Bottom"

**With `--brief <folder>`.** The folder is the word after `--brief` in the
command's arguments, with a leading `~` written out as the home folder, as one
single-quoted word. A path holding a single quote is refused here, never
escaped: say so and add nothing. Never retype a line of the design.

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" epic intake --brief '<folder>' --at <at>
```

**Without it.** Ask for the epic's name and what it achieves, then its rough
items one at a time, each with the lines that say it's done, until the user
says that's all. No Seldon design is written.

- header: "Epic"
- question: "What is this epic called, and what should it achieve once it's done?"
- header: "Item"
- question: "What is the next rough item, and what must be true when it's done? Say that's all when there are no more."

Make a scratch folder, write the payload into it with the Write tool as
`payload.json`, and run the call with that path. The payload is
`{"name", "outcome", "items": [{"name", "done_when": ["..."]}]}`:

```
D="$(mktemp -d "${TMPDIR:-/tmp}/cad-XXXXXX")" && case "$D" in (*[!A-Za-z0-9._/-]*) echo "scratch-unsafe: $D" >&2; exit 1;; esac && echo "$D"
```

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" epic intake --payload <D>/payload.json --at <at>
```

On `ok:false`, print `detail`, every entry of `issues` and `hint`, then go on
to the commit for what the run already wrote.
</step>

<step name="commit">
Make no commit when `planning.commit_docs` is false. The protected-branch guard
applies (`references/git-guard.md` rail 1), and nothing is pushed. Otherwise
list what is uncommitted: this run's writes and any an earlier run cut short
left. Git leaves out what it ignores.

```
git status --short --untracked-files=all -- .planning/agile/epics .planning/agile/backlog.json .planning/agile/backlog.md .planning/config.json .github/cadence/coverage-policy.json
```

Each line is a mark and a path. Commit every listed path, but
`.planning/agile/backlog.md` only when its mark is a D and
`.planning/agile/backlog.json` is listed too: the old capture file's removal
never lands without the backlog that took its items.

When no path is left, make no commit; the report says
`Commit: none - nothing to commit`. Name the epic in the message only after an
`ok:true`; after an `ok:false` it reads "docs: save the agile records".

```
git add -- <each path>
git commit -m "docs: add epic <epic ID>" -- <each path>
```
</step>

<step name="report">
```
Epic: {the epic's ID and name}
Items: {each item's ID and name, in order, one per line}
Commit: {hash, or "none - " and why}
Next: /cad-next
```

On an `ok:false`, name what was refused and print no Epic or Items line. The
run starts no other step.
</step>

</process>
