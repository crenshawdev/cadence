<purpose>
Passes the questions of `/cad-agile` to the user and their answers back. The program decides
what to ask, checks every answer and saves it.
</purpose>

<process>

<step name="call">
```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/cad-agile.mjs" box <<'CADENCE'
{"title": "Exports", "answers": {"Tests": "Yes", "Risky 1/3": "None"}}
CADENCE
```

When there's no `AskUserQuestion`, call `print` instead of `box`.

- `title` is what the user typed after the command: `$ARGUMENTS`. Leave it out when they
  typed nothing.
- `answers` holds every answer given so far in this run, each under its question's name, which
  in the question box is the header. Leave `answers` out until there is one, and leave out
  every question the user didn't answer. Use `""` for one they chose to leave empty.
- Keep the user's words exactly as typed, and escape only what JSON needs.
- Send the JSON through this heredoc, never through a file.
- Keep the JSON on one line. A line break could end the heredoc early.
</step>

<step name="pass-on">
Show `missing` and `saved` word for word when they hold anything, and add nothing to the
program's text, here or below. Then:

- When `epic` came back, stop. The epic is saved, and another call would save a second one.
- Give each of `calls` to `AskUserQuestion` unchanged.
- When `text` holds anything, show it word for word, last, and end the turn. The user's next
  message holds the answers.

Then make the call again, with the new answers added to the earlier ones. Never make up an
answer.

On `ok:false`, correct the JSON and call again when `reason` is `bad-answers`. Otherwise show
`detail` and `hint` and stop.
</step>

</process>
