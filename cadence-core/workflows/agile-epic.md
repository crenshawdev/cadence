<purpose>
Read on demand by agile.md, after setup: it adds one epic, from a Seldon design
with --brief or from the user's own answers, commits it and says what comes
next. Open epics, sprints and stories never stop it.
</purpose>

<process>

<step name="add">
**With `--brief <folder>`.** The folder is the word after `--brief` in the
command's arguments, with a leading `~` written out as the home folder, as one
single-quoted word. A path holding a single quote is refused here, never
escaped: say so and add nothing. Never retype a line of the design.

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" epic intake --brief '<folder>'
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
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" epic intake --payload <D>/payload.json
```

On `ok:false`, print `detail`, every entry of `issues` and `hint`, then go on
to the commit for what the run already wrote.
</step>

<step name="commit">
Make no commit when `planning.commit_docs` is false, or `git check-ignore` names
the epic file. The protected-branch guard applies
(`references/git-guard.md` rail 1), and nothing is pushed. Otherwise stage and
commit by path, leaving out any path git ignores:

- after an `ok:true`: `.planning/agile/epics/<epic ID>/epic.json` and
  `.planning/agile/backlog.json`
- `.planning/config.json` and `.github/cadence/coverage-policy.json`, when
  setup wrote them this run
- `.planning/agile/backlog.md`, when `git ls-files --deleted --
  .planning/agile/backlog.md` prints it, so the old capture file's removal lands
  with the backlog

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
