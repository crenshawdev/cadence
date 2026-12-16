---
name: cad-capture
description: "Capture something without losing your place - a backlog item at the bottom of the agile backlog, or --cadence for friction with Cadence itself"
argument-hint: "<text> | --cadence [todo | seed | note] <text>"
allowed-tools:
  - Read
  - Write
  - AskUserQuestion
  - PushNotification
---

<objective>
Park one thought and go on with the work. It becomes one item at the bottom of the
project's backlog. With `--cadence` it is about Cadence itself, and goes to Cadence's own
list on this machine instead.
</objective>

<process>
1. `$ARGUMENTS` is the thought, whole, in the user's words. When it is empty, ask for it.
   With `--cadence`, go to step 3.

2. **Into the backlog.** Write `{"name": "<the user's sentence>"}` to a scratch file with
   the Write tool:

   ```
   node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" backlog add --payload <that file>
   node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/config.mjs" get planning.commit_docs
   ```

   Show each `warnings[]` entry once, on `ok:false` too.
   On `ok:false`, nothing was saved. Say so, with the `detail`, the `hint` and the user's
   sentence, and stop.

   Unless `commit_docs` is false, apply the protected-branch guard
   (`references/git-guard.md`, rail 1) and commit only the backlog. When
   `git status --porcelain -- .planning/agile/backlog.md` prints a line with a `D`, the call
   moved an old list into the backlog: run
   `git rm --cached --quiet --ignore-unmatch -- .planning/agile/backlog.md`,
   and add that path to the commit but not to `git add`, which refuses a file that is gone:

   ```
   git add -- .planning/agile/backlog.json
   git commit -m "docs: capture a backlog item" -- .planning/agile/backlog.json
   ```

   Report the item's ID, `record.id`, and that it is at the bottom of the backlog. When
   the commit didn't happen, the item is saved all the same: give its ID, say what
   stopped the commit, and that running this again would add a second one.

3. **`--cadence`: into Cadence's own list.** A first word of `todo`, `seed` or `note` is
   the kind, and `todo` when there is none. Nothing here is committed or sent anywhere.

   The list is `CAPTURE.md` beside the user's own Cadence config: in the folder of
   `$CADENCE_GLOBAL_CONFIG` when that is set, and otherwise in `~/.claude/cadence/`. Write
   its path in full, starting with `/`. When you can't work it out, say so and stop. Never
   put the note in this project instead.

   The entry is the user's sentence and where it happened:
   `<text> (host: <host>, command: /cad-<name>)`. The host is
   `git remote get-url origin`, or the folder's name without one. The command is the one
   that caused it: ask once when it isn't clear. Add nothing else from this project: no
   code, no file contents, no paths. Write it to a scratch file:

   ```
   node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/planning.mjs" capture --kind <kind> --text-file <that file> --file <the full path of CAPTURE.md>
   ```

   On `capture-locked`, run it once more. On any other `ok:false`, print the `detail` with
   the user's sentence. Report the line and the file it is in.

Before you ask the user anything, send one `PushNotification` naming the command
and what is needed, in one line under 200 characters. Skip it when the host has
no such tool (`references/seam-ask-user.md`).
</process>

<guardrails>
- Don't start on it now.
</guardrails>
