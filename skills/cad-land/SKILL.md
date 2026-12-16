---
name: cad-land
description: "Land finished work - report git state, then ask how to publish (push / MR or PR / tag / leave local). With git.auto_close set in both config layers, it runs PR -> merge -> tag unattended, a chain that asks once, before the tag push, and halts on a surviving blocker"
argument-hint: "[base branch | defaults to git.base_branch]"
allowed-tools:
  - Read
  - Task
  - AskUserQuestion
  - PushNotification
---

<objective>
Publish finished work: show where things stand, then do what the user picks, or run the
whole chain when they have turned that on. Nothing is reviewed here, and nothing is
fixed.
</objective>

<execution_context>
@${CLAUDE_PLUGIN_ROOT}/cadence-core/references/git-guard.md
</execution_context>

<process>
`<root>` is the repository's root, and `<branch>` the branch the run started on. Keep its
name: a later step switches away from it. Show each `warnings[]` entry of every call
once. When the conversation is compacted, read this skill again, and the part you were
in, before going on.

1. **Where things stand.**

   ```
   node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/config.mjs" get git.base_branch git.protected_branches git.create_tag testing.scope
   node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/land-cleanup.mjs" cleanup --dir <root> --base <base>
   ```

   `<base>` is `$ARGUMENTS`, or `git.base_branch`, or the first protected branch that the
   second call doesn't refuse. Let that call judge the name before any git command gets
   it. On `baseRefused: true`, print its `reason` and leave out everything below that
   needs a base.

   Then show the branch, its commits ahead of the base, the ones not pushed, the
   uncommitted changes, and the host its `origin` points at: GitHub, GitLab, Forgejo or
   Gitea, or none. `remote: null` means there is nowhere to publish, so only a local tag
   and leaving it local are offered later.

   Then the issues this branch names:

   ```
   node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/issue-check.mjs" check --dir <root> --base <base>
   ```

   On `report`, say in one sentence which issues the commits name and which are still
   open, with the ones it couldn't find or read called that. Print `open` only when
   `referenced` is empty. On `skip`, print its `reason` in one line and go on. On `off`,
   say nothing. Landing never closes an issue.

2. **A release that isn't published.** When the `cleanup` answer has a
   `release.version`, `/cad-release` has cut that release here:

   ```
   node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/git-publish.mjs" release --dir <root> --version <version>
   ```

   A release is published from the project's main branch, the answer's `base`, whatever
   branch this run lands into.

   - `push`, `request` or `tag`: it isn't fully published. Read
     `${CLAUDE_PLUGIN_ROOT}/cadence-core/workflows/land-release.md` and follow it first.
   - `published` or `local`: go on.
   - `ok:false`: print `detail` and `hint` and go on without the release.

   When `<branch>` is the base, or has no commit ahead of it, the run ends after this.

3. **Is it merged already?** Ask the host: `gh pr view '<branch>' --json state,headRefOid`
   on GitHub, or `glab mr view '<branch>' -F json` on GitLab. When the request is merged
   and its head is this branch's tip (`git rev-parse '<branch>'`), say so and go to
   step 6. When the head is another commit, say that the branch has changed since, and go
   on.

4. **Uncommitted changes.** Never commit them unasked. When there are any, ask
   (`references/seam-ask-user.md`):

   - header: "Uncommitted"
   - question: "You have changes that aren't committed. What should happen to them before this work is published?"
   - options:
     - "Commit them first - you give a message, the changes are committed, and then publishing goes on"
     - "Leave them out - publish only what is already committed, and the changes stay in your working tree"
     - "Stop - publish nothing"

   A commit here goes through the protected-branch guard (`references/git-guard.md`, rail
   1). It is published with no review.

5. **Publish.**

   ```
   node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/git-publish.mjs" authorized --dir <root>
   ```

   - `ok:true`: the user has turned on `git.auto_close` in this project's settings and at
     the top of their own config. Read `${CLAUDE_PLUGIN_ROOT}/cadence-core/workflows/land-unattended.md`
     and follow it.
   - `ok:false`: Read `${CLAUDE_PLUGIN_ROOT}/cadence-core/workflows/land-publish.md` and
     follow it. When `requested` is true, print `detail` first: only one of the two is on.

6. **Afterwards.** Only when the work is merged, by step 3 or step 5, Read
   `${CLAUDE_PLUGIN_ROOT}/cadence-core/workflows/land-after.md` and follow it. After
   opening a request or pushing a branch, the run ends, and `/cad-land` again takes it
   from step 3 once the request is merged.

Before you ask the user anything, send one `PushNotification` naming the command
and what is needed, in one line under 200 characters. Skip it when the host has
no such tool (`references/seam-ask-user.md`).
</process>
