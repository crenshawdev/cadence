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
A capture is one backlog item, added at the bottom of
`.planning/agile/backlog.json`. With `--cadence` it lands in Cadence's own queue
instead (step 4).
</objective>

<process>
1. **Parse** `$ARGUMENTS`: an optional `--cadence` - this note is about CADENCE,
   not about the project you are in, so it goes to step 4 instead of steps 2-3.
   Without it, the user's sentence, whole, is the name of one backlog item.

2. **Capture through the seam.** Write the payload, a JSON object whose `name` is
   the user's sentence, to a scratch file with the Write tool, and pass its PATH to
   one call - never put the sentence in the command line:

   ```
   node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" backlog add --payload <path>
   ```

   An `ok:false` return STOPS the capture: report its `detail` and `hint` back
   with the user's own sentence, and skip step 3. An item that did not land is
   never reported as captured.

3. **Persist** - never under `--cadence`. Read `planning.commit_docs` with
   `node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/config.mjs" get planning.commit_docs`.
   Unless it is false, stage ONLY `.planning/agile/backlog.json` and commit it
   by path with `docs: capture a backlog item` (protected-branch guard applies) -
   this never touches the user's in-flight changes:
   `git commit -m "docs: capture a backlog item" -- .planning/agile/backlog.json`.
   When `git ls-files --deleted -- .planning/agile/backlog.md` prints that path,
   stage it and add it to the commit's paths, so the old capture file's removal
   lands with the backlog.
   When it is false, make no commit. Report the new item's ID and that it sits
   at the bottom of the backlog.

4. **`--cadence`: the note is about Cadence itself.** REPLACES steps 2-3. A leading
   `todo`, `seed` or `note` is its kind, `todo` when omitted.
   - **The queue** sits beside the global config layer: `CAPTURE.md` in the
     directory part of `CADENCE_GLOBAL_CONFIG` when that variable is set, in
     `~/.claude/cadence/` otherwise. Never `${CLAUDE_PLUGIN_ROOT}`. Resolve the
     queue's path yourself, write the entry to a scratch file and pass the PATH,
     never interpolate it (caller-derived text -
     `cadence-core/references/conventions.md`). The seam creates the file
     and its directory when absent and owns every byte of it, so do not reach that
     file with any other tool:

     ```
     node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/planning.mjs" capture --kind <kind> --text-file <path> --file <resolved dir>/CAPTURE.md
     ```

     On `ok:false`, report its `reason` with the user's own sentence.
     `capture-locked` means another writer holds the queue at this instant, and
     running the call again is the whole fix.

   - **The entry** is the user's own sentence plus two fields, carried inside
     the `--text-file` sentence: `<text> (host: <host>, command: /cad-<name>)`.
     HOST: this repo's `origin` URL (`git remote get-url origin`), else the
     basename of the root from `git rev-parse --show-toplevel`, else the
     absolute working directory when this is not a repo. COMMAND: the `/cad-*`
     whose behaviour caused the friction, from the invocation when the user names
     one, asked for once when not.
   - **Quote nothing else from this tree** - no diff, no file contents, no path
     out of the user's own work. The seam strips URL credentials from the entry
     on this arm, and nothing else; this rule covers everything else.
   - **Three rails.** (a) NO commit - not in this repo, not in the global
     directory, which is not a working tree at all - so step 3 does not run. (b)
     Nothing is transmitted; a note meant for a maintainer who is not the user
     stays a manual export the user makes. (c) If that directory cannot be
     resolved (`homedir()` throws under an arbitrary UID) or the seam refuses
     the path, say so and STOP - NEVER fall back to a file in this repo,
     since a note landing in the host repo is the failure this arm exists to
     close.
   Report the one line captured and the file it landed in.

Before any question to the user, send one `PushNotification` naming the
command, the position line and what is needed, in one line under 200
characters, and skip it when the host has no such tool
(`references/seam-ask-user.md` has the full rule).
</process>

<guardrails>
- Do not act on the item now - capture is parking, not doing.
</guardrails>
