# cad-config workflow

Shows and changes Cadence's settings. They live in one file, the user's own,
`~/.claude/cadence/config.json` or wherever `CADENCE_GLOBAL_CONFIG` points. Its top level
applies to every project, and a project that differs has a section under `projects` that
holds only what is different. The project's section wins over the top, and both over the
defaults. A list is replaced whole, not joined. The first command run in a
project with an old `.planning/config.json` moves it into the project's section and keeps a
backup. `bin/config.mjs` does every
read and write: never edit the file by hand. Show each entry of `warnings` once in the run.

## 1. Can the files be read?

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/config.mjs" get workflow.config_menu parallelization.use_worktrees
```

When the answer has `unreadable`, a file is damaged. Name it, say it has to be repaired
first, and stop, before asking anything. A project with no section yet is fine: its first
saved setting makes one.

When a warning says `stakes` was retired and is ignored, do the **Stakes migration** below
first, then go on.

## 2. What was asked

| `$ARGUMENTS` | Go to |
|---|---|
| `--review`, with or without `redetect` | Review provider setup |
| `--surfaces` | Risk surfaces |
| `--testing` | Testing policy |
| `--roles`, with or without `--global` | Roles interview |
| `--walk` | The walk |
| starts with `<key>=` | Direct set |
| nothing, with `workflow.config_menu` true | Read `${CLAUDE_PLUGIN_ROOT}/cadence-core/workflows/config-menu.md`, its **Opening screen** |
| nothing, otherwise | The walk |
| a sentence, with the menu on | the same file, its **A sentence** |
| a sentence, with the menu off | Say that the menu is off and that `/cad-config workflow.config_menu=true` turns it on, and change nothing |

In `<key>=<value>`, a value runs to the next `<key>=` or to the end, so it can hold spaces.

## The walk

Every setting in turn, for someone who wants to see them all. The outside reviewers and
the decision review's two keys aren't in it.

1. Show a one-screen summary of the values in force. When the user ran `/cad-config` alone,
   end it with: `A menu of six settings groups is off. /cad-config workflow.config_menu=true
   turns it on.`
2. Read the settings with
   `node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/config.mjs" keys --walk`, and the values in
   force with `config.mjs get`. Ask them in that order, four to a call
   (`references/seam-ask-user.md`), each with its own `question`:
   - The options come from `explain`: each entry's value, with its text as the
     description. Put the value in force first, labelled `(current)` when this project's
     file holds it and `(in force)` when it comes from the user's file or the defaults,
     and say which.
   - With more than four values, offer the one in force and the three most likely, and
     name the rest in the last description as "reachable via `Other`".
   - With fewer than two, offer the value in force and "Leave unchanged".
   - Numbers and text are typed through `Other`, and an empty answer means unset. A list
     is typed one entry a line, never split at commas, because a command or a path can
     hold one. Show a `hint` as text, not as an option.
   - Put the `review.triggers` gates, tiers and efforts behind one question, whether to
     go through them. For the risk surfaces setting, go to **Risk surfaces** instead.
   - The user can stop at any page.
3. Only a value that differs from the one in force is a change. With none, say nothing
   changed and write nothing.
4. Otherwise do **Saving**. Then offer **Review provider setup** once, and do **Where
   worktrees start**.

## Direct set

`worktree.baseRef=head` or `=fresh` is a setting of Claude Code, not of Cadence: go to
**Where worktrees start** with that value. Save everything else as **Saving** says, with no
question first when the user typed the keys and values out.

## Saving

Every change goes through here. Put each new value as JSON in its own file, in a folder
made for the run, because typed text can hold something the shell would run:

```
D="$(mktemp -d "${TMPDIR:-/tmp}/cad-XXXXXX")" && case "$D" in (*[!A-Za-z0-9._/-]*) echo "scratch-unsafe: $D" >&2; exit 1;; esac && echo "$D"
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/config.mjs" preview <key>="$(cat <D>/<file>)" ...
```

`preview` writes nothing. Show what it answers: the file each change goes to, what is in
force before and after, and what starts or stops applying. Ask for a yes, then save, one
call for each file it named:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/config.mjs" set [--global] <key>="$(cat <D>/<file>)" ...
```

- Some settings only count in the user's own file, such as the test command, the key
  file and the database's folder, `database.folder`. The script saves them there even
  without `--global`, and refuses a call that mixes them with project settings, so give
  them a call of their own.
- A call saves all of its changes or none. On `ok:false`, show each entry of `detail` and
  what it allows, and don't try a guess.
- An empty `changed` means the value was already there. Otherwise name the file it wrote,
  `file`, and what `changed`. A project's setting goes to its section of the user's file:
  say so, with the section's name, `section`.
- A `testing.*` setting is saved in `.github/cadence/coverage-policy.json` alone, which
  `file` and `policy` name. CI reads that one file and no config file holds a copy. Say it
  has to be committed.

**`git.auto_close`** does nothing until the project's section and the top of your own
file both turn it on. When `preview` answers a `second_file`, ask:

- header: "Both places"
- question: "This setting is still off. It only turns on when the top of your own config file, {file}, turns it on too. A value there applies in every project that also turns it on. Do you want to write it there too?"
- options:
  - "Write it there too - the setting is on in this project"
  - "Only this project - the setting stays off"

On "Write it there too", make the same `set` call again with `--global`.

To drop a setting instead of changing it, use `config.mjs unset [--global] <key>`.

## Where worktrees start

Stories are built side by side only when Claude Code starts a worktree from the local
HEAD. That is its own setting, `worktree.baseRef`, in the user's Claude Code settings
files. Look when `parallelization.use_worktrees` is on, or when the user asked for it:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/worktree-base.mjs" resolve
```

With `parallelSafe: true` and nothing asked, say the value and its file, and stop.
Otherwise ask where to write `"worktree": { "baseRef": "head" }`, or the value the user
named:

- header: "Worktrees"
- question: "Stories are built one at a time, because Claude Code starts worktrees from the remote branch. Where should the setting that changes this go?"
- options:
  - "This project (recommended) - .claude/settings.json, so every clone builds the same way"
  - "All your projects - ~/.claude/settings.json"
  - "Leave it - stories are built one at a time"

Read the file first and show its `worktree` part. Change that one key and nothing else,
then run the call again and report what it answers.

## Risk surfaces (`--surfaces`)

Read `${CLAUDE_PLUGIN_ROOT}/cadence-core/workflows/config-surfaces.md` and follow it.

## Testing policy (`--testing`)

Read `${CLAUDE_PLUGIN_ROOT}/cadence-core/workflows/config-testing.md` and follow it.

## Roles interview (`--roles`)

Read `${CLAUDE_PLUGIN_ROOT}/cadence-core/workflows/config-roles.md` and follow its **Roles
interview**.

## Stakes migration

Read `${CLAUDE_PLUGIN_ROOT}/cadence-core/workflows/config-roles.md` and follow its **Stakes
migration**.

## Review provider setup

Read `${CLAUDE_PLUGIN_ROOT}/cadence-core/workflows/config-review.md` and follow it.

## Before ending

When a review setting changed, read `review.reviewers`, with and without `--global`, and
the tier of each trigger. Say which outside models now review here. Name each one that
won't, and why: the user's own file doesn't list it, or it has no model at the tier a
trigger asks for. Those reviews go to Claude. Offer to fix it with `/cad-config --review`.
