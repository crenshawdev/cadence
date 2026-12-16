# cad-debug workflow

Finds the cause of a bug before changing anything. Everything learned goes into one file
after every step, so `/clear` loses nothing: a later run reads only that file.

The file is `.planning/agile/debug/<slug>.md` on an agile project (`.planning/agile/` is
there), and `.planning/debug/<slug>.md` elsewhere:

```markdown
# debug: <the symptom, in one line>
Status: open | resolved | diagnosed
Mode: fix | diagnose
Next: <the one thing to do next, precise enough to start from>
Attempts: <fixes applied that didn't work>
Consults: <second opinions taken, and for which dead end>

## Symptom
<what happens, the exact failure, how to reproduce it, and what fixed looks like>

## Hypotheses
- [ ] <idea> - untested | testing | refuted | confirmed - <why it is ranked here>

## Observations
- <what was run> -> <what it showed> -> <what that rules in or out>

## Resolution
<the cause, the fix and its commit>
```

Never write a password, a key or somebody's personal data into it.

## What was asked

- `list`: for each session file there, print its slug, symptom and status, the open ones
  first. With none, say so.
- `status <slug>`: print that file.
- `continue <slug>`: read that file and go on from its `Next`.
- `--diagnose` before or after a symptom: find the cause and stop. `Mode` is `diagnose`.
- Anything else is a new symptom, with `Mode` `fix`.

## A new session

Get the exact failure, the way to reproduce it and what fixed looks like, and ask for
what is missing (`references/seam-ask-user.md`). Then take a name for it, a few words in
kebab-case:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/planning.mjs" task-record --start debug --slug <name>
```

Use the `slug` and `path` it answers: a name that is taken gets a number, so an earlier
session is never overwritten. Write the file.

## Finding the cause

Read the settings once, on a resumed session too:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/config.mjs" get memory.backend review.consult.enabled review.consult.attempt_threshold testing.scope workflow.test_command
```

Show each `warnings[]` entry once, on `ok:false` too.

1. **Ideas.** Read `${CLAUDE_PLUGIN_ROOT}/cadence-core/references/bug-patterns.md` before
   writing any down: a pattern whose sign fits comes with its cheapest check. When
   `memory.backend` is `builtin`, look for earlier work on the same thing too, with a few
   words in single quotes and no quote inside them:

   ```
   node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/planning.mjs" recall '<words from the symptom>'
   ```

   Read `${CLAUDE_PLUGIN_ROOT}/cadence-core/references/recall.md` for what it answers and
   how to use it. Write two to five ideas, the likeliest first, but put a cheap check that clears
   many at once ahead of them.
2. **Check one.** Say what you would see if it were true, then run the cheapest thing that
   tells. Change one thing at a time.
3. **Write it down.** Add the observation, mark the idea confirmed or refuted, and set
   `Next`.
4. **Then:** a confirmed cause goes on below. With ideas left, take the next one. With
   none, form new ones from what the observations now say. With nothing new to try, that
   is a dead end.

Nothing is fixed until the evidence confirms the cause.

## Fixing it

1. Say what the cause is and which observation shows it. In `diagnose` mode, write it and
   the fix you would make under Resolution, set `Status: diagnosed`, and end.
2. Propose the smallest fix and ask before applying it.
3. Apply the branch rule of `references/git-guard.md`, rail 1. Then note HEAD, in the
   repository the fix is in, and apply the fix.
4. **Check it before committing.** Reproduce the bug again. With `testing.scope` set, read
   `${CLAUDE_PLUGIN_ROOT}/cadence-core/references/test-policy.md` and follow its rule for
   a bug fix: see a test fail because of the bug and pass with the fix. Run
   `workflow.test_command` when it is set.

   When the bug is still there, or the fix broke something, undo exactly what you changed,
   leaving the user's own edits alone. Add one to `Attempts`, write what it changed and
   what it didn't, and go back to finding the cause. Every further fix is asked about
   again.
5. **Commit it:** only the files the fix touched, by name, as `fix: <what was wrong>`.
   When one of them already held the user's own edits, show them and ask first.
6. **Review it** when it touches a risk surface. Use the two commits written out, the HEAD
   you noted and the new one, and `--repo <dir>` when it is in a nested repository:

   ```
   node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/planning.mjs" risk-check run --phase 0 --base <before> --head <after>
   ```

   Read `${CLAUDE_PLUGIN_ROOT}/cadence-core/references/risk-surface.md` for what the answer
   means. The review is a task's review with this slug. You make its fixes, each checked
   and committed the same way. Set `Next` to the review before starting it, because the
   run may end there and be picked up later.
7. When the review has settled, or there was none, set `Status: resolved` and fill in
   Resolution with the commit. Say where the commit is, that nothing was pushed, and that
   the session's file stays uncommitted.

## Dead ends

With `review.consult.enabled` true, offer a second model when one of these is reached, N
being `review.consult.attempt_threshold`:

- N fixes were applied and the bug is still there;
- N rounds of checking left the test failing;
- there is no idea left to try.

Read `${CLAUDE_PLUGIN_ROOT}/cadence-core/references/consult.md` and follow it. It allows
one for each dead end, so write each one down under `Consults`, a refused offer too. When
none is available, say what is known and what would have to be learned, and ask how to go
on.
