# The testing policy in CI

Read by the task that builds or changes the CI coverage job, by
`/cad-config --testing` when it recommends the commands, and by `/cad-land` while it
waits on the required jobs. The rules every role follows are in
`${CLAUDE_PLUGIN_ROOT}/cadence-core/references/test-policy.md`.

## Building the job

- Extend the workflow the project has. Never overwrite it.
- Copy the accepted commands from `testing.coverage.commands` into it with the
  thresholds filled in, name the jobs from `testing.required_jobs`, and change none
  of those values.
- Commit `.github/cadence/coverage-policy.json`. CI and `test-policy check --base`
  read it from the repository, and `check` fails until git tracks it.
- Read the coverage tool's own configuration files. `check` doesn't, so a setting
  such as Jest's `coveragePathIgnorePatterns` can narrow what is measured without
  it noticing. The report check catches that on Python only.
- Make sure the job that runs an accepted command is a required one. `check` finds
  the command as text in a workflow file. It doesn't run it or see which job holds
  it.

## Accepted command shapes

Thresholds appear as `{lines}`, `{branches}` and `{statements}`, and there is no
other token. What is measured, and the setting that counts files no test loads, stay
on the command line where they can be seen.

| Stack | Command shape |
|---|---|
| Node 26.7 or later | `mkdir -p coverage && node --test --experimental-test-coverage --test-coverage-include-all --test-coverage-include='src/**' --test-coverage-lines={lines} --test-coverage-branches={branches} --test-reporter=spec --test-reporter-destination=stdout --test-reporter=lcov --test-reporter-destination=coverage/lcov.info` |
| c8 | `c8 --all --src src --check-coverage --lines {lines} --branches {branches} --reporter=text --reporter=lcov npm test` |
| Jest | `jest --coverage --collectCoverageFrom='src/**' --coverageReporters=text --coverageReporters=lcov --coverageThreshold='{"global":{"lines":{lines},"branches":{branches}}}'` |
| Vitest | `vitest run --coverage.enabled --coverage.include='src/**' --coverage.reporter=text --coverage.reporter=lcov --coverage.thresholds.lines={lines} --coverage.thresholds.branches={branches}` |
| Python | `pytest --cov=src --cov-branch --cov-report=json`, then the report check on `coverage.json` |
| Rust | `cargo llvm-cov --workspace --fail-under-lines {lines}`; on nightly, with `--branch` and `--lcov --output-path lcov.info`, then the report check on `lcov.info` |
| Go | `go test -coverpkg=./... -coverprofile=cover.out ./...`, then the report check on `go tool cover -func=cover.out` |

Node before 26.7 has no `--test-coverage-include-all` and needs c8. Node's reporter
doesn't create `coverage/`, so the command does.

## The two guards for JavaScript

Each reads the `coverage/lcov.info` the command wrote, and runs after it as an
accepted command of its own:

| Guard | Command | Stacks | What it catches |
|---|---|---|---|
| Empty scope | `grep -q '^LF:[1-9]' coverage/lcov.info` | Node, c8, Jest, Vitest | All four exit 0 when the scope matches nothing. |
| A file no test loads | `! grep -qx 'LH:0' coverage/lcov.info` | Node, c8 | Both report that file's branches wrongly, so its branch result can't be trusted. |

## The report check

For Python, for Go, and for Rust branches on nightly, copy
`${CLAUDE_PLUGIN_ROOT}/cadence-core/templates/coverage-report-check.mjs` to
`.github/cadence/coverage-report-check.mjs`. It reads the thresholds, the scope and
the accepted commands from `.github/cadence/coverage-policy.json`:

```
node .github/cadence/coverage-report-check.mjs --format python --report coverage.json
node .github/cadence/coverage-report-check.mjs --format go --report cover.txt
node .github/cadence/coverage-report-check.mjs --format lcov --report lcov.info
```

For Go, write `go tool cover -func=cover.out` to `cover.txt` first. Go's figure is
the statement threshold, `testing.coverage.statements`, never a line threshold.

It prints one line for each metric and exits non-zero naming each one that failed. A
missing, empty or invalid report fails, and so does a threshold above 0 with no data.
A threshold of 0 prints as disabled. A valid report with branch measurement on and no
branches in it reads "not applicable—zero branches" and passes; on Rust that needs
`--branch` in an accepted command, because `BRF:0` alone doesn't show that branches
were measured.

## Packaging

Where the project ships something a person installs or runs (a `bin` entry in
`package.json`, `[project.scripts]` in `pyproject.toml`, a binary target in
`Cargo.toml`, a `Dockerfile` or a plugin manifest), a required job builds it,
installs it the way a user would, starts it and uses its entry point, with no
undeclared development dependency present.

A service started from a clean state with its dependencies provisioned is a separate
job.

## Waiting on CI

`/cad-land` reads the required jobs of one commit with `test-policy ci-status`, from
the main session. `--wait` is a number of seconds, at most 540 a call. When the time
runs out the answer is `pending`: nothing is recorded as passed, nothing lands, and
running the command again goes on waiting.

A required job has to pass in every workflow run on the commit that should have it,
so another unfinished run of the same workflow keeps the answer `pending`, even
before its jobs appear. So does a run that was cancelled or failed to start before
its required jobs appeared, until it is run again. A required job's name has to be
used by one workflow only, because ci-status can't tell that a queued second
workflow will run a job with the same name. Workflow runs that can't be read also
give `pending`, with the reason in `reason`.

When a run is run again, only its newest attempt counts: the answer stays `pending`
until that attempt has passed the required jobs, whatever an earlier attempt passed.
A required job GitHub didn't repeat, because only the failed jobs were run again,
keeps its pass. An attempt that can't be read also gives `pending`, with the reason
in `reason`.
