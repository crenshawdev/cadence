# Cadence conventions

Rules a command points to when it needs one. Nothing loads this page by itself.

## Paths

- Cadence's own files: `${CLAUDE_PLUGIN_ROOT}/cadence-core/`.
- The project's records: `.planning/` at the repository's root, with the agile
  records under `.planning/agile/`. What scripts and gates keep is in
  `.planning/records/`, a story's records sit beside its file, and a task's sit in
  the task's folder.
- `.planning/records/state.json` says which path the project is on. Only scripts
  write it.

## Config resolution

Read settings with one call that names every key you need:
`node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/config.mjs" get <key> ...`. It puts the
project's file over the user's file over the defaults, which reading one file by
hand doesn't. A key the schema doesn't have fails the whole call, so fix the name
and run it again.

## Caller-derived text

Text that came from an agent, a file, a commit or a forge goes to a script as a path:
write it to a scratch file with the Write tool and pass `--<field>-file <path>`, or
`-F <path>` for `git tag` and `git commit`. Inside double quotes the shell runs
`$(...)` and backticks before the script ever starts, and a path can't do that.

Text the command wrote itself goes inline: a fixed word, a template, or something the
user typed at a shell.

## Bulk tool output

When a call's output is over about 10,000 bytes, its output rides a file, not the
transcript: redirect it (`> "$D/<name>"`, where `D` is a directory this run made) and
read back only the fields the step uses.

- Make the directory once for the run:
  `D="$(mktemp -d "${TMPDIR:-/tmp}/cad-XXXXXX")"`. Other runs share the temp folder,
  so never use a fixed name there. Leave the directory for the system to clean up,
  and never `rm -rf` a path a step computed.
- When one command both writes and reads back, join them with `&&`, so nothing reads
  after a failed write.
- Shell variables don't last from one command to the next. When a later command reads
  the file, have the first print the directory and a token it also saved inside, and
  use both printed values. The later command compares the token, because a file left
  by an earlier run would still open.
- A read-back stops when it can't trust the file: `scratch-unreadable` when it can't
  be read or parsed, `scratch-shape` when the field isn't there, `scratch-stale` when
  the token differs. Never fill in a default, because an empty list reads as a real
  answer. At a blocking gate this counts as neither a pass nor a fail, so ask.

A call its own flags keep short (`--stat`, `--name-only`), or one that runs in another
agent's context, stays inline.

## Parallel work

Numbered steps give the order things are decided in. Calls inside them that don't
need each other's answers go out together in one message.

## Reporting

- Say what changed, the commit hashes and the files.
- When everything the command produced is saved, and committed where the config says
  so, say in one line that it is safe to `/clear` and what survives it, and mark it
  with `clear-point.mjs`.
- Suggest at most one next step, unless the work really forks.
