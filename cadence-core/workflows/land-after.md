# /cad-land: after the merge

Step 6 of `/cad-land`. The work is merged on the host. This brings the base up to date
here, then offers a tag, then removes the branch, in that order.

1. **Update the base:**

   ```
   node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/land-cleanup.mjs" cleanup --dir <root> --base <base> --branch '<branch>' --merged true --sync
   ```

   It switches to the base and pulls. On `action: "halt"`, print its `reason` and stop: no
   tag, and nothing is deleted. On `action: "skip"`, `git.on_land_cleanup` is off: print
   the `reason`, leave the branch and HEAD where they are, and end.

2. **The release tag.** On an agile project `/cad-release` makes it, and step 2 of
   `/cad-land` publishes it, so run that step's `release` call again now that the base is
   up to date. When it answers `tag`, take the tag part of
   `${CLAUDE_PLUGIN_ROOT}/cadence-core/workflows/land-release.md`.

   Anywhere else, only when `git.create_tag` is true: the version is the one in the
   project's manifest, spelled the way its earlier tags or its release job spell it, such
   as `v1.2.0`. When `git tag --list` doesn't have it, write the message to a file, run
   `git tag -a '<name>' -F <file>`, and ask:

   - header: "Push tag"
   - question: "Do you want to send the release tag to the remote?"
   - options:
     - "Push the tag - send it to the remote"
     - "Keep it local - the tag stays on this machine"

   A tag is never pushed without that answer.

3. **Remove the branch,** when step 1 answered `reap: true`:

   ```
   node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/git-publish.mjs" reap --dir <root> --branch '<branch>' --base <base>
   ```

   It deletes the local branch only, and refuses one that isn't merged. The host's copy
   stays unless the host removes it. On `ok:false`, print the reason and leave it.

Report the branch that is checked out, what it was updated to, the tag, and whether the
branch was removed.
