# Git rules

Every command that commits or publishes follows these. Others point here by number.

## 1. Before the first commit: the branch

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/config.mjs" get git.protected_branches git.on_protected git.base_branch
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/git-branch.mjs" decide
git branch --show-current
```

Show each `warnings[]` entry of the first two: a config file that can't be read means
their answers are the defaults, not the user's.

**On a protected branch,** `git.on_protected` decides:

- `allow`: go on.
- `refuse`: stop, and say why in one line.
- `ask`, the default: go on without asking when `decide` answered `kept: true`, because
  the user already chose to work on this branch for this release. Otherwise ask, with
  none recommended (`references/seam-ask-user.md`):

  - header: "Branch"
  - question: "You're on {branch}, a protected branch. Cadence won't commit there unless you say so. What do you want to do?"
  - options:
    - "Make a new branch - create a work branch named {suggested name} and switch to it"
    - "Commit here anyway - the commits go on {branch}"
    - "Stop - nothing is committed"

  On an agile project the suggested branch is the open release's, the `branch` that
  `decide` answered. When it is null no release is open: leave the first option out and
  say that `/cad-next` opens one. Elsewhere, suggest a short name for the work.

**On any other branch,** an agile project's `decide` may still answer `action: "create"`
or `"ask"`, because the work belongs on the release's branch. `create` is the user's own
`git.auto_branch: auto`, so make the switch. On `ask`, offer it once, beside staying here
and stopping.

**Going to the release's branch** is this call, never `git checkout -b`, which would
start from wherever HEAD is:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" release-branch
```

On `ok:true` with `on_branch` false, run
`git switch --no-overwrite-ignore '<branch>'`. The flag keeps git from writing over an
ignored local file that the branch tracks. When git refuses, or the call does, print
what it said and stop with nothing staged or committed. The changes stay as they are.

**Then check where the branch comes from.** The base is `git.base_branch`, or the first
protected branch that exists (`git rev-parse --verify 'refs/heads/<name>'`). Ask before
committing when:

- HEAD is detached: `git branch --show-current` printed nothing.
- `git.base_branch` names a branch that isn't there, or no base exists at all.
- `git merge-base '<base>' HEAD` prints nothing: this branch shares no history with the
  base, so the work could never be merged into it.

A base that has moved ahead is fine.

## 2. One change, one commit

`feat:`, `fix:`, `docs:`, `chore:`, `refactor:`, `test:`, `perf:` or `style:`, and what
changed. Stage the files you changed by name, never `git add -A`. Planning records are
committed apart from code, and only when `planning.commit_docs` is true.

## 3. Nothing is pushed unasked

Two commands publish. `/cad-release` publishes a release by itself: main and the tag, and
where main only takes a request, a temporary branch for it. `/cad-land` publishes everything
else: what the user picks, or its chain when `git.auto_close` is on in both the project's
settings and the top of the user's config. Nothing else pushes, and a push another command
wants is the user's to make through `/cad-land`.

Cadence's hook also asks before a Bash `git push` that could reach a protected branch. It
is a safety net and doesn't see every way to run git, so don't count on it, and never
word a command so that it goes past it.

## 4. Risk surfaces

What was committed goes through the risk check before the work counts as done:
`references/risk-surface.md`.
