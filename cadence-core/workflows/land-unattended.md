# /cad-land: the unattended chain

Step 5 of `/cad-land`, when `git.auto_close` is on in both the project's settings and the top of the user's config. It opens a
request, merges it and cleans up, and asks once, before a release tag is pushed. Any
`ok:false` below stops the chain: print the `reason` and `detail`, and don't do the same
thing another way in Bash. Nothing already done is undone.

When the base itself is checked out, there is no branch to open a request from. Say so
and stop.

1. **Is anything still unfixed?**

   ```
   node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/land-cleanup.mjs" gate --dir <root> --base <base>
   ```

   It reads this branch's own risk reviews. On `action: "halt"`, print its `reason`, each
   finding with its file and line, and each review file it names as never settled, and
   stop. `references/review-triggers.md` says how to pick up a review that stopped. Print
   `overridden` whether or not it halts: those are findings the user let stand.

2. **Open the request,** or take the one that is open:

   ```
   node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/git-publish.mjs" open --dir <root> --forge <github|gitlab|forgejo> --base <base>
   ```

   It pushes the branch first when the remote is behind, and checks that an open request
   has this target and this commit. Keep `sha` and `index`.

3. **The required jobs,** when `testing.scope` is set. Check the commit, then wait for its
   jobs, with a Bash timeout of 600000:

   ```
   node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/planning.mjs" test-policy check --root <root> --base <base> --commit <sha>
   node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/planning.mjs" test-policy ci-status --root <root> --commit <sha> --wait 540
   ```

   A policy that disagrees, or a weakening in `base.changes`, stops the chain. So does any
   `answer` but `pass`. On `fail`, name the jobs. On `pending`, say that nothing was
   merged and that `/cad-land` again goes on waiting.

   Cadence reads job results on GitHub only. On GitLab and Forgejo the next call is
   refused as `ci-unavailable`: say that the request is open and has to be merged by hand
   once its jobs pass.

4. **Merge it:**

   ```
   node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/git-publish.mjs" merge --dir <root> --forge <forge> --base <base>
   ```

   Add `--sha <sha>` on GitHub, so nothing newer is merged, and `--index <index>` on
   Forgejo. Then make sure the host says it is merged: `gh pr view <index> --json state`,
   `glab mr view <index>` or `tea pr <index>`. One that is still open, waiting on a rule
   or a job, hasn't landed. Say so and stop.

Then go to step 6 of `/cad-land`.
