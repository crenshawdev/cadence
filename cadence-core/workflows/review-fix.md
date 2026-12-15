# The sprint's review: fixing it inside the sprint

Part of `review.md`. The sprint goes back to building with a new story that fixes what is
wrong. No finished story is reopened, and the sprint's "done when" lines stay as they are.

1. **Draft the fix** from what the user said and from the findings that are open. One story,
   or more than one when the work would be an L: what it delivers, its acceptance lines with
   one check a line, the files it changes, what it builds on, and its size, S or M.

   When there is nothing to fix, because only held stories and the ones that build on them
   are left, draft nothing. Put the sprint back to building, and go to the commit:

   ```
   node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" sprint move --id <N> --to building
   ```

2. **Ask,** showing the stories in the question:

   - header: "Fix"
   - question: "Write these fix stories at these sizes, or change them? Nothing is written until you approve."
   - options:
     - "Write - the stories as shown, at those sizes"
     - "Change - I'll say what changes"

3. **Write them** to a scratch file with the Write tool, in one go. In `builds_on`, a number
   is an earlier story in this list, counted from 1, and an ID is a story of the sprint or a
   done one:

   ```json
   {"stories": [{"delivers": "...", "acceptance": ["..."], "files": ["..."], "builds_on": [], "size": "S"}]}
   ```

   ```
   node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" sprint fix-story --id <N> --payload <file>
   ```

   It adds them at the end of the sprint and puts the sprint back to building. On `ok:false`,
   nothing was written: print `detail` and `hint` and end.

4. **Commit** on the sprint's branch, unless `planning.commit_docs` is false, under the
   protected-branch guard:

   ```
   git add -- .planning/agile/backlog.json .planning/agile/sprints/<N>/ .planning/agile/stories/
   git commit -m "docs: review sprint <N>" -- .planning/agile/backlog.json .planning/agile/sprints/<N>/ .planning/agile/stories/
   ```

Report each new story with its ID and size, and that `/cad-next` builds next. When only held
stories are left, name each one with `agile.mjs story unhold --id <story>`, and say that
nothing builds until a hold is lifted: before that, `/cad-next` opens this review again. The
next review looks at the whole sprint again and replaces this one. The run ends.
