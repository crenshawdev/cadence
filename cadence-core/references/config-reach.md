# Where each setting reaches

One row for every key in `cadence-core/config.schema.json`, saying where its value is
used. It is for people who change Cadence: `cadence-core/bin/self-verify.mjs` reads it
with `cadence-core/bin/lib/config-reach.mjs`, and no command does. A setting that is
saved and then ignored somewhere is hard to see, so a new key fails the check until
somebody has answered for it here.

The check compares this table with the schema: every key has a row, every row names a key,
and a key that reaches less than it seems to says so in its own `purpose`. It can't tell
whether either one matches the code. That is for whoever adds the key.

## Adding a key

Ask two things:

1. Is there a case where the value is read and then not used, such as one reviewer that
   honors it and another that drops it?
2. Is it used by less than its `purpose` suggests, such as one command?

When both are no, the reach is `universal`. Otherwise write the narrower reach as a short
phrase, and put the same phrase in the key's `purpose`, word for word. Use a phrase from
the rows below when one fits.

## How the table is read

`Key` is the schema's key. `Reach` is `universal` or the phrase. `Used by` is for people
and isn't checked. Backticks and extra spaces don't count, and `Universal.` reads as
`universal`. The rows go under the heading below, which stays last in the file.

| Problem | What it means | Fix |
|---|---|---|
| `missing-reach-section` | the `## Reach rows` heading is gone | put it back |
| `malformed-reach-row` | a row lacks a cell | write all three |
| `missing-reach-row` | a key has no row | add one |
| `unknown-reach-key` | a row names no key | correct it, or delete the row of a retired key |
| `unstated-reach` | the key's `purpose` doesn't hold the row's phrase | add it there, word for word |
| `duplicate-reach-row` | a key has two rows, and the first one counts | keep one |

## Reach rows

| Key | Reach | Used by |
|---|---|---|
| `model.escalate_on_failure` | universal | `bin/route.mjs`: whether a failed attempt runs again one step higher |
| `roles.cad-planner.model` | universal | `bin/route.mjs`: this role's model. Unset sends none, so the role runs on the session's model. A name the host doesn't take warns and sends none |
| `roles.cad-verifier.model` | universal | `bin/route.mjs`: this role's model. Unset sends none, so the role runs on the session's model. A name the host doesn't take warns and sends none |
| `roles.cad-reviewer.model` | universal | `bin/route.mjs`: this role's model. Unset sends none, so the role runs on the session's model. A name the host doesn't take warns and sends none |
| `roles.cad-executor.model` | universal | `bin/route.mjs`: this role's model. Unset sends none, so the role runs on the session's model. A name the host doesn't take warns and sends none |
| `roles.cad-plan-checker.model` | universal | `bin/route.mjs`: this role's model. Unset sends none, so the role runs on the session's model. A name the host doesn't take warns and sends none |
| `roles.cad-planner.effort` | universal | `bin/route.mjs`: the effort this role starts at. Unset takes the default here, and no risk area moves it |
| `roles.cad-verifier.effort` | universal | `bin/route.mjs`: the effort this role starts at. Unset takes the default here, and no risk area moves it |
| `roles.cad-reviewer.effort` | universal | `bin/route.mjs`: the effort this role starts at. Unset takes the default here, and no risk area moves it |
| `roles.cad-executor.effort` | universal | `bin/route.mjs`: the effort this role starts at. Unset takes the default here, and no risk area moves it |
| `roles.cad-plan-checker.effort` | universal | `bin/route.mjs`: the effort this role starts at. Unset takes the default here, and no risk area moves it |
| `workflow.plan_check` | universal | `bin/lib/agile-plan-run.mjs`: whether the plan checker reads a plan before code |
| `workflow.max_plan_tasks` | universal | `bin/lib/agile-plan-run.mjs`: told to the planner, then counted against the written plan. A story over it is split |
| `workflow.max_plan_bytes` | plan-size report only | `bin/lib/agile-plan-run.mjs`: told to the planner, then compared with the sizes of the story's files. A story over it is reported, and still planned and built |
| `workflow.test_command` | user-global config layer only | `bin/agile.mjs` (a landing's suite), `bin/lib/agile-wave-run.mjs` (the suite after a wave merges), `workflows/task.md`, `workflows/debug.md` and the executor contract. `bin/lib/config-merge.mjs` drops a project's value, because the repository would be choosing a command to run, and names it in `scopeWarnings` |
| `workflow.lint_command` | user-global config layer only | the executor contract's static checks. Unset, the project's own manifests supply them. A project's value is dropped as above |
| `parallelization.enabled` | universal | `bin/lib/agile-wave-run.mjs`: whether a wave builds side by side |
| `parallelization.max_concurrent_agents` | universal | `bin/lib/agile-plan-run.mjs` and `bin/lib/agile-wave-run.mjs`: how many stories are planned or built at once |
| `parallelization.use_worktrees` | universal | `bin/lib/agile-wave-run.mjs`: a worktree for each story built side by side |
| `git.protected_branches` | universal | `bin/lib/protected-branches.mjs`, for every script that guards, names or returns to a branch. The first one is the main branch when `git.base_branch` is unset |
| `git.on_protected` | universal | `bin/git-guard.mjs` and `references/git-guard.md`: ask, refuse or allow on a protected branch |
| `git.auto_branch` | universal | `bin/lib/branch-advice.mjs`: whether the release's branch is switched to without asking |
| `git.base_branch` | universal | `bin/agile.mjs` (where a release starts and merges), `bin/land-cleanup.mjs`, `bin/git-publish.mjs`, `bin/issue-check.mjs` and `references/git-guard.md` |
| `git.create_tag` | universal | `workflows/land-after.md`: the tag after a merge, outside the agile path. On it, `/cad-release` makes the tag |
| `git.on_land_cleanup` | universal | `bin/land-cleanup.mjs` and `bin/git-publish.mjs`: return to the base, pull, and remove the branch after a merge |
| `git.issue_check` | universal | `bin/issue-check.mjs`: the issues `/cad-land` lists |
| `git.forge_provider` | universal | `bin/forge.mjs`, `bin/issue-check.mjs`, `bin/issue-filing.mjs` and `bin/planning/testing-policy.mjs`: which host, in place of reading it from the origin's address |
| `git.forge_repo` | universal | the same four: the repository on that host |
| `git.forge_host` | universal | `bin/forge.mjs`, `bin/issue-check.mjs` and `bin/issue-filing.mjs`: the Forgejo or Gitea server |
| `git.guard_bypass` | only when both config layers set it | `bin/git-guard.mjs`, its push and commit checks, read from the project's section and the top of the user's file by `bin/lib/config-merge.mjs`. Opening and merging a request never read it. A leftover old project file that says `false`, or that is there but can't be read, keeps it off in that checkout |
| `git.auto_close` | only when both config layers set it | `bin/git-publish.mjs` and `bin/land-cleanup.mjs`, through `bin/lib/repo-auto-close.mjs`, and `/cad-land` step 5, which asks them. Either place alone turns nothing on, and a leftover old project file that says `false`, or that is there but can't be read, keeps it off in that checkout |
| `git.release_files` | universal | `bin/agile.mjs`, its `release files` call, which `workflows/release.md` runs before the record is written: the version in the manifests and the date on the changelog. Only this repository's own file turns it on, and `config.mjs set --global` refuses it |
| `workflow.config_menu` | /cad-config menu opening only | `workflows/config.md` section 2: with no argument, or with a sentence |
| `database.folder` | user-global config layer only | `storage/src/settings.rs`: the folder that holds the storage program's database. The program stops when it isn't there. `bin/lib/config-merge.mjs` drops a project's value, so a repository can't choose where the records are kept |
| `planning.commit_docs` | universal | every command that commits records (`references/git-guard.md`, rail 2), and `bin/agile.mjs`, which reads a release's record from git when they are committed |
| `testing.scope` | universal | `bin/planning/testing-policy.mjs`, `bin/lib/agile-wave-run.mjs`, and `references/test-policy.md` for every role, from `.github/cadence/coverage-policy.json`: the one file that holds the testing policy, committed so CI reads it, with no copy in any config file. `config.mjs set --global` refuses it |
| `testing.coverage.lines` | universal | `bin/planning/testing-policy.mjs`, through `readTestingPolicy` in `bin/lib/config-merge.mjs`, which reads `.github/cadence/coverage-policy.json`: CI reads it too, and no config file holds a copy. A value in the user's own file is dropped |
| `testing.coverage.branches` | universal | `bin/planning/testing-policy.mjs`, through `readTestingPolicy` in `bin/lib/config-merge.mjs`, which reads `.github/cadence/coverage-policy.json`: CI reads it too, and no config file holds a copy. A value in the user's own file is dropped |
| `testing.coverage.statements` | universal | `bin/planning/testing-policy.mjs`, through `readTestingPolicy` in `bin/lib/config-merge.mjs`, which reads `.github/cadence/coverage-policy.json`: CI reads it too, and no config file holds a copy. A value in the user's own file is dropped |
| `testing.coverage.include` | universal | `bin/planning/testing-policy.mjs`, through `readTestingPolicy` in `bin/lib/config-merge.mjs`, which reads `.github/cadence/coverage-policy.json`: CI reads it too, and no config file holds a copy. A value in the user's own file is dropped |
| `testing.coverage.exclude` | universal | `bin/planning/testing-policy.mjs`, through `readTestingPolicy` in `bin/lib/config-merge.mjs`, which reads `.github/cadence/coverage-policy.json`: CI reads it too, and no config file holds a copy. A value in the user's own file is dropped |
| `testing.coverage.commands` | universal | `bin/planning/testing-policy.mjs`, through `readTestingPolicy` in `bin/lib/config-merge.mjs`, which reads `.github/cadence/coverage-policy.json`: CI reads it too, and no config file holds a copy. A value in the user's own file is dropped |
| `testing.strong_areas` | universal | `references/test-policy.md` and `bin/lib/agile-wave-run.mjs`, from `.github/cadence/coverage-policy.json`. A value in the user's own file is dropped |
| `testing.required_jobs` | universal | `bin/planning/testing-policy.mjs`: the jobs `/cad-land` waits for, from `.github/cadence/coverage-policy.json`. A value in the user's own file is dropped |
| `memory.backend` | universal | `bin/planning/recall.mjs`: `builtin` searches the records, `none` turns it off |
| `review.reviewers` | universal | `bin/route.mjs`: who reviews. An outside model counts only when the user's own file names it too |
| `review.key_file` | user-global config layer only | `bin/review-provider.mjs`: where the API keys are. `bin/lib/config-merge.mjs` drops a project's value, so a repository can't point at a file of keys |
| `review.request_timeout_ms` | universal | `bin/review-provider.mjs`: when a request is given up |
| `review.max_prompt_tokens` | cross-model provider calls only | `bin/review-provider.mjs`: a request over it is refused before anything is sent |
| `review.providers.openai.tiers.flagship` | universal | `bin/outside-review.mjs` and `references/consult.md`: the model used at that tier |
| `review.providers.openai.tiers.balanced` | universal | `bin/outside-review.mjs` and `references/consult.md`: the model used at that tier |
| `review.providers.openai.tiers.cheap` | universal | `bin/outside-review.mjs` and `references/consult.md`: the model used at that tier |
| `review.providers.gemini.tiers.flagship` | universal | `bin/outside-review.mjs` and `references/consult.md`: the model used at that tier |
| `review.providers.gemini.tiers.balanced` | universal | `bin/outside-review.mjs` and `references/consult.md`: the model used at that tier |
| `review.providers.gemini.tiers.cheap` | universal | `bin/outside-review.mjs` and `references/consult.md`: the model used at that tier |
| `review.providers.deepseek.tiers.flagship` | universal | `bin/outside-review.mjs` and `references/consult.md`: the model used at that tier |
| `review.providers.deepseek.tiers.balanced` | universal | `bin/outside-review.mjs` and `references/consult.md`: the model used at that tier |
| `review.providers.deepseek.tiers.cheap` | universal | `bin/outside-review.mjs` and `references/consult.md`: the model used at that tier |
| `review.providers.deepinfra.tiers.flagship` | universal | `bin/outside-review.mjs` and `references/consult.md`: the model used at that tier |
| `review.providers.deepinfra.tiers.balanced` | universal | `bin/outside-review.mjs` and `references/consult.md`: the model used at that tier |
| `review.providers.deepinfra.tiers.cheap` | universal | `bin/outside-review.mjs` and `references/consult.md`: the model used at that tier |
| `review.triggers.plan.gate` | universal | `bin/route.mjs`: what a plan review's findings do |
| `review.triggers.plan.tier` | cross-model reviewers only | `bin/route.mjs`, for `bin/outside-review.mjs`. The local reviewer's model is `roles.cad-reviewer.model` |
| `review.triggers.plan.effort` | cross-model reviewers only | `bin/route.mjs`, for `bin/outside-review.mjs`. The local reviewer's effort is `roles.cad-reviewer.effort` |
| `review.triggers.diff.gate` | universal | `bin/route.mjs`: what a diff review's findings do |
| `review.triggers.diff.when` | universal | `bin/lib/agile-wave-run.mjs`, `workflows/build.md` and `workflows/review.md`: `phase_end` reviews the whole sprint once, anything else reviews each story |
| `review.triggers.diff.tier` | cross-model reviewers only | `bin/route.mjs`, for `bin/outside-review.mjs`. The local reviewer's model is `roles.cad-reviewer.model` |
| `review.triggers.diff.effort` | cross-model reviewers only | `bin/route.mjs`, for `bin/outside-review.mjs`. The local reviewer's effort is `roles.cad-reviewer.effort` |
| `review.triggers.risk_surface.tier` | cross-model reviewers only | `bin/route.mjs`, for `bin/outside-review.mjs`. The local reviewer's model is `roles.cad-reviewer.model` |
| `review.triggers.risk_surface.effort` | cross-model reviewers only | `bin/route.mjs`, for `bin/outside-review.mjs`. The local reviewer's effort is `roles.cad-reviewer.effort` |
| `review.triggers.risk_surface.surfaces` | universal | `bin/route.mjs` and `bin/planning/risk-check.mjs`: which areas count. Unset means all eight |
| `review.triggers.risk_surface.waive_routing_floor` | universal | `bin/route.mjs`: the areas that don't make a plan review blocking. It turns off no review |
| `review.consult.enabled` | universal | `references/consult.md` section 1, for `/cad-debug` and a build |
| `review.consult.tier` | universal | `references/consult.md`: which model is asked |
| `review.consult.effort` | universal | `references/consult.md`: how hard it thinks |
| `review.consult.attempt_threshold` | universal | `workflows/debug.md`: failed fixes before a second model is offered |
| `review.decision_review.tier` | cross-model reviewers only | `bin/outside-review.mjs run --decision`, for `workflows/decision-review.md` |
| `review.decision_review.effort` | cross-model reviewers only | the same call |
