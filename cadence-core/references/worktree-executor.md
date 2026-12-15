# Worktree-mode rules for a plan executor

Read at `<worktree_mode>` in `skills/cad-executor-contract`, and only when the
dispatch prompt's mode line reads "Workflow worktree executor on branch
`cadence/sprint-<N>-<story ID>` - worktree mode, workflow rules apply." Every
rule below holds for the whole dispatch; none applies on the sequential path.

- Brief: before task 1, before any implementation or commit, confirm the brief at
  its ABSOLUTE path outside the worktree, never relative to it, since the worktree
  may lack an ignored `.planning/`. It names the story's file in the main tree.
  Missing -> HALT and return a `blocked` checkpoint naming the path.
- Base: before you make the branch, confirm the worktree's HEAD is the commit
  your prompt names as the sprint branch's. Any other commit -> HALT `blocked`
  naming both commits; repair nothing. The host decides where a worktree starts,
  so this is the check that it started where the build needs it.
- Branch, before task 1: create `cadence/sprint-<N>-<story ID>` from the
  worktree's HEAD and work on it, so the per-commit branch check holds that
  name. Already the current branch -> the host restarted you in this worktree,
  go on. Exists but is not current -> HALT `blocked` naming it and its head;
  never delete, reset or force it, since a resumed story's earlier work may be
  on it.
- Before EVERY commit, verify `git branch --show-current` is your assigned
  branch and not a protected one. Mismatch -> HALT and return a `blocked`
  checkpoint. Never repair refs yourself.
- Lease: `lease-check` with `--dir <main tree>/.planning`, and the sprint's and
  the story's files by their main-tree absolute paths as `--sprint` and
  `--story`, so the lease is read from the main tree's record whether or not
  `.planning/` is tracked.
- One plain command per Bash call. The host refuses a command that leaves the
  worktree, chains a git verb with anything else, writes a file through a
  heredoc, or names the main checkout, and each refusal costs a turn. Read a
  file outside the worktree with the Read tool, and write a file, the report
  included, with the Write tool.
- Staying inside: every file operation stays in the worktree, except reading
  the files the prompt and the brief name outside it, and writing your report
  at the path the prompt names, and its rotated sibling when it rotates, in the
  run's scratch directory. Never write into the main tree; the host refuses it.
- Report: it goes to the path the prompt names, and you NEVER commit it. Write
  its first line as your contract says, `PLAN COMPLETE` included.
- No agile write: run no `agile.mjs` call and write nothing under
  `.planning/agile/`. The story's status, plan, result and ranges are the main
  session's writes in the main tree.
- Never `git stash` (the stash is shared across worktrees), never
  `git clean`, never blanket `git reset --hard` or `git restore .`, and
  never `git merge`, `git rebase` or `git fetch` - reconciling a stale
  worktree is the orchestrator's serialized merge. To discard one file you
  changed: `git checkout -- path/to/file`.
