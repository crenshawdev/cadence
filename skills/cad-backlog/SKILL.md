---
name: cad-backlog
description: "Shows the agile backlog in order, and moves one entry: to the top, to a position, or before or after another entry, drops one item, or changes one item's done-when lines"
argument-hint: "[<entry> to top | <entry> to <position> | <entry> before <entry> | <entry> after <entry> | drop <item> | edit <item> <done-when lines>]"
allowed-tools:
  - Write
  - AskUserQuestion
  - PushNotification
---

<objective>
Show the backlog in order, or make one move in it, drop one item, or change
one item's done-when lines. Only `agile.mjs` writes the
backlog file: the user orders it through this command and never edits it, and
this command never reaches it with any other tool.
</objective>

<process>
1. **Show.** One call:

   ```
   node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" backlog show
   ```

   On `ok:false`, print `detail` and `hint` and stop. Otherwise print one line
   per entry, numbered from 1 at the top:
   - an item: its ID, its name and its epic, or "standalone"
   - a story: its ID, what it delivers, its status, its size and its epic, or
     "standalone"

   With no argument, that is the whole run.

2. **Move, drop or edit.** Only when the argument names one. The user gives an entry and one
   placement: to the top, to a position, or before or after another entry.
   Make exactly one of these calls:

   ```
   node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" backlog move --id <entry> --to top
   node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" backlog move --id <entry> --to <position>
   node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" backlog move --id <entry> --before <entry>
   node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" backlog move --id <entry> --after <entry>
   ```

   A drop takes one item, never a story, out of the order. Its ID is never
   used again:

   ```
   node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" backlog drop --id <item>
   ```

   An edit takes one item, never a story, and the new done-when lines the user
   gives, which replace its old ones whole. Write the payload, a JSON object
   `{"done_when": [<one string per line>]}`, to a scratch file with the Write
   tool, and pass its PATH; never put the lines in the command line. The copy
   each open sprint holds changes with the item; a closed sprint keeps its own:

   ```
   node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" backlog edit --id <item> --payload <path>
   ```

   On `ok:false`, print `detail` and `hint`. The script has left the backlog
   file unchanged, so stop.

   On `ok:true`, read the setting:

   ```
   node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/config.mjs" get planning.commit_docs
   ```

   Unless it is false, stage ONLY `.planning/agile/backlog.json` and commit it
   by path with `docs: reorder the backlog`, or `docs: drop <item> from the
   backlog` after a drop, or `docs: change <item>'s done-when lines` after an
   edit, with `.planning/agile/sprints/<n>/sprint.json` for each number in its
   `sprints` added to the paths (protected-branch guard applies,
   `references/git-guard.md` rail 1):
   `git commit -m "docs: reorder the backlog" -- .planning/agile/backlog.json`.
   When `git ls-files --deleted -- .planning/agile/backlog.md` prints that path,
   stage it and add it to the commit's paths, so the old capture file's removal
   lands with the backlog.
   When it is false, make no commit. Then show the new order as step 1 does.

   An argument that isn't one move, one drop or one edit is asked about once, in plain words, never
   guessed, and the run ends on the question.

Before any question to the user, send one `PushNotification` naming the
command, the phase or position line and what is needed, in one line under 200
characters, and skip it when the host has no such tool
(`references/seam-ask-user.md` has the full rule).
</process>
