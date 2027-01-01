<purpose>
Passes the questions of `/cad-agile`, `/cad-backlog`, `/cad-config`, `/cad-next` and `/cad-release`
to the user and their answers back.
The program decides what to ask, checks every answer and saves it.
</purpose>

<process>

<step name="call">
`<command>` in the call is the command the user ran, without the slash: `cad-agile`, `cad-backlog`,
`cad-config`, `cad-next` or `cad-release`. `<call>` is the first of these that fits:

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
Give each call of `/cad-release` ten minutes (`timeout: 600000`), since it waits for the host.

- `typed` is what the user typed after the command: `$ARGUMENTS`. Leave it out when they
  typed nothing.
- `answers` holds every answer given so far in this run, each under its question's name, which
  in the question box is the header. Leave `answers` out until there is one, and leave out
  every question the user didn't answer. Use `""` for one they chose to leave empty.
- For `/cad-next`, add `"isFirst": true` to the first call of a run, and to no call after it.
- `follow` is for `/cad-release`. Whenever you were given one, send it as it came.
- Keep the user's words exactly as typed, and escape only what JSON needs.
- Send the JSON through this heredoc, never through a file.
- Keep the JSON on one line. A line break could end the heredoc early.
</step>

<step name="pass-on">
When `missing` or `saved` holds anything, your first move is to show it to the user, before you
read code, call anything or ask anything: every line word for word, each on its own line, never
folded into a sentence of yours. Add nothing to the program's text, here or below. Then:

- When `failed` came back, show `text` word for word and go on with **failed-check**.
- When `clash` came back, show `text` word for word and go on with **clash**.
- When `follow` came back without `is_out`, the release isn't over. Show `text` word for word and
  make the same call again at once, with `follow` as it came and without `answers`. Don't end the
  turn.
- When `follow` came back with `is_out`, the release is out and a question is left, in `calls` or
  in `text`. Ask it like any other, and send `follow` along with the answer.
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
- When `show` or `find_out` came back, go on as spike.md says.
- When `agents` or `waiting` came back, go on as build.md says, which also says when to call again.
- When `ask` came back, give it to `mcp__cadence__ask` unchanged. When that says to use
  `AskUserQuestion`, make the same call with `box`, adding the answers the panel gave, and the
  `hash` when one came with the questions.
- Give each of `calls` to `AskUserQuestion` unchanged.
- When `text` holds anything, show it word for word, last, and end the turn. The user's next
  message holds the answers.

Then make the call again, with the new answers added to the earlier ones. When a question
comes back, leave out its earlier answer. When `hash` came back, send it unchanged with the
same `text`, `drafts` or `spike`. Never make up an answer.

On `ok:false`, correct the JSON and call again when `reason` is `bad-answers`. Otherwise show
`detail` and `hint` and stop.
</step>

<step name="failed-check">
A required check stopped the release, and `failed` says where to look. What has to come out of it:

- You've read what the check printed, with the command in `failed.log`, or looked at the link when
  there's none. Say in a sentence or two what went wrong, then ask: "Do you want me to fix it and
  finish the release?" Wait for the answer.
- After a yes, the fix is committed on the branch in `failed.branch`, the user is back on the branch
  they were on, and the release runs again without another question.
- Other uncommitted changes are the user's to commit or stash first. While a Cadence agent is working
  in this session, say the fix waits until it's done, and make it then.

To run it again, call `mcp__cadence__release`. Load it by name when the host lists it as deferred.
Without that tool, call the program again yourself, without `follow`.
</step>

<step name="clash">
A released patch clashes with a branch it goes into, and the merge of `clash.patch` is open on
`clash.branch`. What has to come out of it:

- The files in `clash.files` are settled, with the changes of both sides still there and nothing
  else changed. When both sides can't stand, ask the user.
- The merge is committed.
- The user is back on `clash.back`, which is a branch, or a commit when they were on none.
</step>

</process>
