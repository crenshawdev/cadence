# cad-verify failure routing (cold branch)

A section of `verify.md`, the UAT verification run. It holds the `route_failures` step: diagnosing each failed item, asking what to do about it and, on apply-now, landing the fix. The core's `route_failures` step Reads it and follows it.

<step name="route_failures">
For each item with `status: fail`:

1. **Diagnose inline**, starting from a `cause` already on the item - read the
   relevant code, find the root cause, and
   record it: `uat record ... --result fail --fields-file <path>`, the file
   holding `{"cause": "<root cause>"}` (references/conventions.md). When the
   item was recorded by the deep pass, open
   `.planning/phases/<N>/records/verifier-findings.json` AT THIS POINT - the only
   place this workflow opens it - and read the gap's `reason` and `expected` (or
   the human check's `why_human`) before diagnosing. If a
   diagnosis deserves a second opinion, use the review-trigger interface
   (references/review-triggers.md) - never an embedded reviewer loop. Its
   artifact is the failed item's cited file PATHS - shape (c) - plus the
   recorded `reported` and `cause` text, never file contents.
   review-triggers.md step 4 picks its path, and triage-gate.md states how its
   fix list is triaged; only a finding the user names, or the two-option ask
   sends to fix, goes on to step 2. With no reviewer set or tier on a route line, it takes
   `claude-subagent` alone, `verify` as the record's trigger token and
   `verify-<short HEAD sha>` as its discriminator on review-triggers.md step 5's
   grammar.
   RE-READ
   `${CLAUDE_PLUGIN_ROOT}/cadence-core/references/triage-gate.md`
   before presenting, since this workflow does not preload it.
2. **Propose the fix**, then ask the user (ask-user seam). The three options
   are the three arms below, named by their labels:

   - header: "Fix"
   - question: "This item failed: {item name}. The fix would be: {the proposed fix}. What do you want to do about it?"
   - options:
     1. "Apply now - make the fix here and commit it, then the item goes back to pending so you can test it again"
     2. "Re-plan - the item stays failed and you take the gap to /cad-plan yourself, which suits a gap the size of a phase"
     3. "Leave open - the item stays failed and verification moves on"
3. **Apply now** -> make the change, then `git add` exactly the files it
   touched, and only THEN ask the seam whether it touched a risk surface
   BEFORE the commit lands (references/git-guard.md section 4).

   ```
   node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/planning.mjs" risk-check run --phase <N> --base HEAD --staged
   ```

   `<N>` is the phase under verification. `empty: true` on this arm is NOT a
   pass: it is what an unstaged fix returns. Stage the fix and re-run; never
   commit on that answer. A non-empty `matches` or an
   `inconclusive: true` fires the `risk_surface` trigger and the fire carries
   the staged-diff scope, shape (b): the reviewer runs
   `git diff --cached` in the cwd it inherits; that gate is blocking, and
   triage-gate.md's blocking arm caps its re-arm. On the workflow path
   (`references/review-workflow.md`) the fire is the launch ending the turn and
   the notice resuming this step, with nothing else dispatched in between; the
   resumed step runs the gate on the staged fix and the narrowed re-arm if a
   FAIL was fixed, then the commit below. On an `ok:false` answer (`no-diff`,
   `surfaces-unanswered`), repair what its `hint` names and re-run; never land
   the fix on it. Then commit as an atomic conventional commit
   per references/git-guard.md (protected-branch guard, specific files) and
   set the item back to pending for retest:
   `uat record --item <k> --result pending --fix "{hash}, retest"` and ask
   whether to re-walk it immediately (first_pass keeps the original fail):

   - header: "Retest"
   - question: "The fix is committed. Do you want to test {item name} again now?"
   - options:
     1. "Test it now - you walk this item again straight away"
     2. "Not now - the item stays pending until you run /cad-verify again"
4. **Re-plan** -> `--fix "routed to /cad-plan"`, leave it failed, and tell
   the user to take the gap to `/cad-plan <N>`. Do not auto-run it.
5. **Leave open** -> record the decision, move on.

Never batch-fix silently; never loop fix-retest-fix without the user
between rounds.
</step>
