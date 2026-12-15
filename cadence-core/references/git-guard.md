# Git rails: the guard

The commit-side rails. Rail 3 (never auto-push, and what the guard does NOT
see) is in `references/git-publish.md`. The one grammar both rails read is in
`docs/INTERNALS.md`'s push-guard section.

## 1. Protected-branch guard (before the FIRST commit of any task or run)

Read `git.protected_branches` and `git.on_protected` from config
(defaults: `["main", "master"]`, `ask`). If `git branch --show-current` is in
the protected list:

- `ask` (default) -> ask the user (ask-user seam), no preselected default,
  filling in the branch and a suggested name from the task's slug, or on an
  agile project the release branch (`git.release_branch_name`), from
  **Release branch** below:

  - header: "Branch"
  - question: "You're on {branch}, a protected branch. Cadence won't commit there unless you say so. What do you want to do?"
  - options:
    - "Make a new branch - create a work branch named {suggested name} and switch to it"
    - "Commit here anyway - the commits go on {branch}"
    - "Stop - nothing is committed"
- `refuse` -> stop with a one-line explanation.
- `allow` -> proceed silently.

Never auto-create a branch without asking. Never commit to a protected branch
unless the user chose to.

**Base integrity (same check, before the first commit).** This stops work
drifting away from a protected branch. Let `base` = `git.base_branch` if set,
else the first name in `git.protected_branches` that resolves as a local branch
(`git rev-parse --verify refs/heads/<name>`, since a bare name also matches a
tag):

- `git branch --show-current` is empty (detached HEAD) -> ask (ask-user
  seam) before committing, regardless of the rest.
- `git.base_branch` is set but does not resolve as a branch -> surface a
  base-branch configuration problem and ask; never fall back silently.
- `base` resolves but `git merge-base <base> HEAD` is empty -> the branch is
  on an unrelated line (no-main drift). Ask before committing. Test emptiness,
  not `--is-ancestor`: a branch whose `base` moved ahead still shares a
  merge-base and passes.
- No configured or protected base resolves -> the base is unknown: note the
  possible no-main drift and ask whether to set `git.base_branch` /
  `git.protected_branches` or continue.

A `base` that resolves and shares a merge-base with HEAD -> silent pass.

**Release branch (before the first commit).** Ask the seam what the next commit
should do about the release branch. It only advises, it never checks out:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/git-branch.mjs" decide
```

Relay the envelope's `warnings[]` to the user before acting: a config layer
that did not parse means the advice came from DEFAULTS, not the user's settings.

On an agile project (`.planning/agile/` exists) run it before the guard's question.
Its `branch` is the release branch,
from `git.release_branch_name`, and the question suggests it. Null -> no
release is open yet: say its `reason`, which points to `/cad-next`, where the
next release's version is asked and its branch made. Act on its
`action` only when that question wasn't asked. On `kept: true` the start was told
to commit this release on that branch, so `ask` asks nothing; `refuse` still
stops.

Whenever the guard is to make the release branch or move
onto it - the user chose the new branch at the question, or `decide` answered
`create` - never run `git checkout -b`, which starts from wherever HEAD is. Run:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" release-branch
```

It makes the branch at the first protected branch's commit, or reuses the one
already there. On `ok:true`, run `git switch --no-overwrite-ignore '<branch>'`
with the answer's `branch` single-quoted when `on_branch` is false, since git's
default writes over an ignored local file the release branch tracks. On `ok:false`, print `detail`
and `hint` and stop with nothing committed. The release branch is not a
protected branch, so commits and merges on it pass this guard.

Act on its `action`:

- `create` -> the release-branch call above.
- `ask` -> prompt once via the ask-user seam, no preselected default. With
  `branch` named: create it, which is the release-branch call / stay on the base /
  abort. With `branch` null: tell the user the `reason` and offer the last two.
- `stay` -> do nothing. A repo with no agile project always gets this, and commits
  land on the branch HEAD is on.

`git.auto_branch` picks how the branch is made: `ask` prompts
once, `auto` creates and switches silently, and `off` reads as `ask`.

## 2. Atomic conventional commits

One logical change per commit: `feat:`, `fix:`, `docs:`, `chore:`, `refactor:`,
`test:`, `perf:`, `style:`. Stage the specific files you changed, not `git add -A`.
Planning docs commit separately from code (`docs:` prefix) when
`planning.commit_docs` is true.

## 4. Risk surfaces

Detection is the seam's `risk-check run` (references/risk-surface.md), never a
reading of the diff against a list at commit time. A build and
`/cad-task` run it over the range a story or task committed, after its commits.
`/cad-debug`'s fix runs it with
`--base HEAD --staged` before its own. A match fires the `risk_surface` review
trigger, `blocking` by default. RE-READ
`${CLAUDE_PLUGIN_ROOT}/cadence-core/references/triage-gate.md` before the fix
that clears it lands: its re-arm rule lives only there, and no caller of this
file preloads it.
