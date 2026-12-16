# cad-spike workflow

Answers one question with an experiment whose code is thrown away. The record is
`SPIKE.md` in `.planning/agile/spikes/<slug>/`, or in `.planning/spikes/<slug>/` when
the project has no `.planning/agile/`.

## 1. The question

Write the unknown as one question, and name the decision that waits on it. Ask when
`$ARGUMENTS` doesn't settle both (`references/seam-ask-user.md`). When nothing would
change whatever the answer is, say so and stop.

## 2. The criteria and the limit

Before building anything, write each criterion as Given/When/Then with a result that
can be observed, and the opposite result that rules the approach out. Use a number,
an output or a behavior. "It feels fast enough" decides nothing.

Agree on a limit in the same ask: how long the spike may run, or how many tries it
gets. Suggest one that fits the question.

The slug is a short kebab-case form of the question. When that folder is already
there, add `-2`, `-3` and so on, so an earlier spike's record stays whole. Write the
question, the decision, the criteria, the limit and the start time (`date`) to
`SPIKE.md` now.

## 3. The experiment

Test first whatever is most likely to rule the approach out. When it fails, the spike
is over and the other criteria aren't run.

Build the least that gives an answer, in the spike's folder or a temporary one, never
in the project's own source. After each criterion, write what you saw to `SPIKE.md`
and check the limit. At the limit, stop and go to the verdict with what you have.

## 4. The verdict

- **validated:** every criterion held, and the approach is safe to plan on.
- **invalidated:** a criterion failed. Say which one and what happened instead.
- **inconclusive:** the limit came first, or something outside the spike is needed.
  Say what would decide it. When a criterion failed, the verdict is invalidated, even
  if others weren't run.

Add to `SPIKE.md` the verdict, the result for each criterion, and what the plan
should do about it. Delete the throwaway code you made, or say where it is.

## 5. Save it

Read `planning.commit_docs` with
`node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/config.mjs" get planning.commit_docs`. Show each `warnings[]` entry once, on `ok:false` too.
When it is true and `git check-ignore -q <path to SPIKE.md>` finds no rule, apply the
protected-branch guard (`references/git-guard.md`, rail 1), then:

```
git add -- <path to SPIKE.md> && git commit -m "docs: spike <slug>" -- <path to SPIKE.md>
```

Otherwise say in one line that the record stays uncommitted. Report the verdict, the
evidence for it and the record's path.
