# Working in a story's own worktree

Read this when your dispatch says "Workflow worktree executor on branch
`cadence/sprint-<N>-<story ID>`". Other stories are being built beside yours, each
in its own copy of the project, and the session merges the branches afterwards.

**Before the first task**

1. Read your brief at the full path the dispatch gives. It is in the main copy, so
   a path inside yours won't find it. When it isn't there, return a `blocked`
   checkpoint naming the path.
2. See where you are with `git branch --show-current` and `git rev-parse HEAD`.
   - You are on your branch already: you were restarted. Check that the commit the
     dispatch names is an ancestor of HEAD, and go on from the commits that carry
     your story's scope.
   - HEAD is the commit the dispatch names: make your branch there and switch to it.
   - Your branch exists but isn't checked out, or HEAD is some other commit: change
     nothing and return a `blocked` checkpoint with the commit you expected and the
     one you found. Earlier work may be on that branch.

**While you work**

- Before each commit, check that `git branch --show-current` still prints your
  branch. When it doesn't, return a `blocked` checkpoint and leave the branches as
  they are.
- Write only inside your copy, and in the report file the dispatch names. You may
  read the files it names outside.
- The story's records are in the main copy, so the file check takes
  `--dir <main copy>/.planning` and the full paths of the sprint's and the story's
  files. It may add a file to the story there. Make no other change to the records.
- Run one plain command in each Bash call. The host refuses one that leaves your
  copy, joins a git command to another, or writes a file through a heredoc, and
  each refusal costs a turn. Use the Read and Write tools for files.
- Never use `git stash`, which all copies share, nor `git clean`, `git reset
  --hard`, `git restore .`, `git merge`, `git rebase` or `git fetch`. To drop your
  own change to one file, use `git checkout -- <path>`.
