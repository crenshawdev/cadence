<purpose>
Asks the setup questions this project hasn't answered yet, then adds an epic. Both are saved
in Cadence's database, except the git name and email, which go in this repository's git
settings. It makes no commit, repository or file. Show each `warnings[]` entry once.
</purpose>

<process>

On `ok:false` from any call, print `detail` and `hint` and end, except where a step says
otherwise.

<step name="look">
```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/cad-agile.mjs" look
```

It writes nothing. Name each reviewer in `failures` and say why it's missing. Show
`git_problem` when it's there: git has a name and an email, and still can't say who commits.
</step>

<step name="setup">
When `ask` isn't null, ask it as `references/seam-ask-user.md` says. It is already in the
shape `mcp__cadence__ask` takes, so pass it on unchanged. In a question that takes one pick,
the first choice is the recommended one: outside the panel, label it as that file says. A
printed question keeps every choice's words in full.

Then save, also when nothing was asked, because some settings need no question. Give each
answer under its question's name, word for word and without "(recommended)", and several picks
joined with "; ". Leave out what wasn't answered: the next run asks it. With no answers the
line is `{}`. Keep the JSON on one line:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/cad-agile.mjs" save-setup <<'CADENCE'
{"Code host": "GitHub", "Tests": "Yes"}
CADENCE
```

On `bad-answer`, say what `detail` says, ask that question again and save again. When the
answer has an `ask`, ask that too and save it the same way. Say what was saved, from `saved`.
A `review.reviewers` with only `claude-subagent` means Claude reviews alone.
</step>

<step name="epic">
`$ARGUMENTS`, when there is any, is the title, so don't ask for it. Ask the rest in one round:

- header: "Title"
- question: "What is this epic called?"
- header: "Description"
- question: "What should this epic achieve?"
- header: "Catch-all"
- question: "Is this a catch-all epic, one that never finishes on its own?"
- options:
  - "No" (recommended)
  - "Yes"
- reasons: "Most epics finish."
- downside: "Nothing brings this one up for review."
- header: "Initiative"
- question: "Is this epic part of an initiative?"
- options:
  - "None" (recommended)
  - "One you already have", only when `initiatives` lists any
  - "A new one"
- reasons: "Initiatives are for really large work."
- downside: "If this grows into one, you have to change the epic later."

The title is required. Then ask only what those answers need, again in one round, all of it
typed and required except the last:

- header: "Review date", for a catch-all
- question: "When should this epic be reviewed? Write the date like 2026-12-24."
- header: "Initiative", for one they have
- question: "Which initiative? Type its number." Show each one's number and title with it.
- header: "New title", for a new one
- question: "What is this initiative called?"
- header: "New purpose", for a new one
- question: "What is this initiative for?"

Save it as one line of JSON. Keep the user's text exactly as typed, and escape only what JSON
needs. `review_date` is null when it wasn't asked. `initiative` is null, the number, or
`{"title": "...", "description": "..."}` for a new one:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/cad-agile.mjs" add-epic <<'CADENCE'
{"title": "Exports", "description": "Users can take their data with them", "catch_all": false, "review_date": null, "initiative": null}
CADENCE
```

When it refuses the date or the initiative, say why, ask that again and save again.
</step>

<step name="report">
Give the epic's number, title and initiative.
</step>

</process>
