# Testing policy

For a project that has accepted a testing policy (`testing.scope` is set). Read it
once, when you plan, write, review, debug or verify tests. The task that builds or
changes the CI coverage job also reads
`${CLAUDE_PLUGIN_ROOT}/cadence-core/references/test-policy-ci.md`.

## This project's policy

The accepted values come with your dispatch. Read them only when you work without
one:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/config.mjs" get \
  testing.scope testing.coverage.lines testing.coverage.branches testing.coverage.statements \
  testing.coverage.include testing.coverage.exclude testing.coverage.commands \
  testing.strong_areas testing.required_jobs review.triggers.risk_surface.surfaces
```

The scope sets how deep the tests go:

- **`focused`:** unit and component tests, with an integration test only where the
  interaction itself needs proving.
- **`integrated`:** the same, plus integration tests across the main paths, with
  the services they need.
- **`thorough`:** deeper failure and limit tests wherever a requirement or a likely,
  costly defect calls for them.

`testing.strong_areas` names the paths that get deeper tests whatever the scope, and
the project's answered risk surfaces count as well. A task that touches one says
which deeper tests it adds.

## The rules

- **What a test checks:** behavior the project supports, against an expectation you
  worked out without copying the code's own answer. A test double may stand in for a
  dependency, never for the behavior being checked.
- **What to cover:** supported behavior, the failures that matter, documented limits
  and real regressions. Leave out far-fetched extremes, repeated permutations and
  tests written only to have one.
- **Before adding a test, ask:** what likely defect would this catch that the
  existing tests would miss? The answer guides you. It goes in no table or report.
- **A change in behavior** needs enough automated coverage. Add or change tests only
  where the existing ones fall short.
- **A bug fix** reuses a test that already reproduces the bug when there is one. See
  it fail because of the bug, then pass after the fix.
- **Required behavior** needs an automated check, and only the user can make an
  acceptance line optional.
- **Where they run:** every required test runs unattended in GitHub Actions, with
  its setup, fixtures, services and cleanup.
- **The policy itself:** a plan or a build never changes a threshold, an exclusion,
  an accepted command or a required job. The user does that with
  `/cad-config --testing`.

## Planning the tests

Find the outcomes and failures that matter, check which are already covered, and
choose the fewest checks that prove the rest. Say what is enough and where testing
stops. Count the setup too: when fixtures, mocks or services would cost more than
the change is worth, simplify the approach before building it.

All of this is a short testing scope inside the task's **Verify**. One test for each
acceptance line isn't required.

## When testing is finished

> Run the agreed checks, the required suite and the coverage gate. Add more tests
> only for a demonstrated defect, an acceptance requirement nothing covers or a
> measured coverage shortfall. Name the gap and close it with the smallest check
> that does. Another failure or another way to build it that you can imagine is not
> a gap.

This is the completion rule, and reviewers are held to it too: finished testing is
reopened only by new evidence that meets it.

For a coverage shortfall, measure first. Keep the thresholds, report the real gap,
and add tests that check something, not tests that only run lines. When closing the
gap would take much more than the plan allowed for, say so once and leave the choice
to the user.
