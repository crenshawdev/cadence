<purpose>
Passes the questions of `/cad-agile`, `/cad-backlog` and `/cad-next` to the user and their answers
back.
The program decides what to ask, checks every answer and saves it.
</purpose>

<process>

<step name="call">
`<command>` in the call is the command the user ran, without the slash: `cad-agile`, `cad-backlog`
or `cad-next`. `<call>` is the first of these that fits:

- `panel`, for an edit and for `/cad-next`, when the session has `mcp__cadence__ask`. Load that tool
  by name when the host lists it as deferred.
- `print`, when there's no `AskUserQuestion`.
- `box`.

```
"${CLAUDE_PLUGIN_ROOT}/database/target/release/cadence-database" <command> <call> <<'CADENCE'
{"typed": "Exports", "answers": {"Tests": "Yes"}}
CADENCE
```

When the program isn't there, say to run `cargo build --release` in the database folder, and stop.

- `typed` is what the user typed after the command: `$ARGUMENTS`. Leave it out when they
  typed nothing.
- `answers` holds every answer given so far in this run, each under its question's name, which
  in the question box is the header. Leave `answers` out until there is one, and leave out
  every question the user didn't answer. Use `""` for one they chose to leave empty.
- For `/cad-next`, add `"isFirst": true` to the first call of a run, and to no call after it.
- Keep the user's words exactly as typed, and escape only what JSON needs.
- Send the JSON through this heredoc, never through a file.
- Keep the JSON on one line. A line break could end the heredoc early.
</step>

<step name="pass-on">
When `missing` or `saved` holds anything, your first move is to show it to the user, before you
read code, call anything or ask anything: every line word for word, each on its own line, never
folded into a sentence of yours. Add nothing to the program's text, here or below. Then:

- When `typed` came back, send that as `typed` from then on.
- When `done` came back, the run is over and the lines in `saved` are its report. Show every
  one of them word for word, with no summary of yours in their place or beside them, and `text`
  too when there is one. Then stop. It's saved, and another call could save it a second time.
- When `write` came back for an edit, write the new text yourself: `write.words` is what the user wants,
  and `write.now` holds the texts as they are. Change only what they asked for. Call again with
  `"text": {"title": "..."}` beside `typed` and `answers`, holding only the fields you
  changed, each one whole. `acceptance_criteria` is a list with one text for each.
- When `write` came back for `/cad-next`, draft as refine.md says and call again with `drafts`
  beside `typed`. Leave out the earlier answers to drafts. When the user says in the chat what
  to change about a draft, those words are its answer.
- When `agents` or `waiting` came back, go on as build.md says, which also says when to call again.
- When `ask` came back, give it to `mcp__cadence__ask` unchanged. When that says to use
  `AskUserQuestion`, make the same call with `box`.
- Give each of `calls` to `AskUserQuestion` unchanged.
- When `text` holds anything, show it word for word, last, and end the turn. The user's next
  message holds the answers.

Then make the call again, with the new answers added to the earlier ones. When a question
comes back, leave out its earlier answer. When `hash` came back, send it unchanged with the
same `text` or `drafts`. Never make up an answer.

On `ok:false`, correct the JSON and call again when `reason` is `bad-answers`. Otherwise show
`detail` and `hint` and stop.
</step>

</process>
