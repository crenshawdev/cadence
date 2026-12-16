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
Show the backlog in order, or make one change to it: move an entry, drop an item, or
replace an item's done-when lines. `agile.mjs` makes the change, never an edit of the file.
</objective>

<process>
Every call below starts with `node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs"`. On
`ok:false`, print `detail` and `hint` and stop: nothing changed. Show each `warnings[]` entry once, on `ok:false` too.

1. **With no argument, show it:** `backlog show`. Print one line for each entry, numbered
   from 1. For an item: its ID, its name, and its epic or that it has none. For a story: its
   ID, what it delivers, its status, its size, and its epic or that it has none. That is the
   whole run.

2. **With an argument, make that one change:**

   | Change | Call |
   |---|---|
   | to the top, or to a position | `backlog move --id <entry> --to <top or position>` |
   | before another entry | `backlog move --id <entry> --before <entry>` |
   | after another entry | `backlog move --id <entry> --after <entry>` |
   | drop an item | `backlog drop --id <item>` |
   | replace an item's done-when lines | `backlog edit --id <item> --payload <file>` |

   Only an item can be dropped or edited, and a dropped item's ID is never used again. For
   an edit, write `{"done_when": ["<one line>"]}` to a scratch file with the Write tool. The
   new lines replace all the old ones, in the backlog and in each open sprint that holds the
   item. A closed sprint keeps its own.

   When the argument isn't one of these, or could mean two, ask which is meant, in plain
   words, and end the turn.

3. **Commit it,** unless the answer says `changed: false` or `planning.commit_docs` is
   false, under the protected-branch guard (`references/git-guard.md`, rail 1):

   ```
   node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/config.mjs" get planning.commit_docs
   git add -- .planning/agile/backlog.json
   git commit -m "docs: reorder the backlog" -- .planning/agile/backlog.json
   ```

   The message is `docs: drop <item> from the backlog` after a drop, and
   `docs: change <item>'s done-when lines` after an edit. After an edit, add
   `.planning/agile/sprints/<n>/sprint.json` to both commands for each number in the answer's
   `sprints`. When `git status --porcelain -- .planning/agile/backlog.md` prints a line with a
   `D`, an old list was moved into the backlog: run
   `git rm --cached --quiet --ignore-unmatch -- .planning/agile/backlog.md`,
   and add that path to the commit but not to `git add`, which refuses a file that is gone.
   When git refuses, print what it said, and say the change is saved but
   not committed.

   Then show the backlog, as step 1 does.

Before you ask the user anything, send one `PushNotification` naming the command
and what is needed, in one line under 200 characters. Skip it when the host has
no such tool (`references/seam-ask-user.md`).
</process>
