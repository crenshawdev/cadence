# /cad-config: the testing policy

Part of `config.md`. The project accepts one testing policy, and Cadence's agents follow it
from then on. Running it again shows the policy in force beside what the project has today.

The rules are in `${CLAUDE_PLUGIN_ROOT}/cadence-core/references/test-policy.md`. The
commands and what each tool needs are in
`${CLAUDE_PLUGIN_ROOT}/cadence-core/references/test-policy-ci.md`. Read both.

## Testing policy (`--testing`)

1. **The policy in force.** `testing.scope` null means there is none:

   ```
   node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/config.mjs" get \
     testing.scope testing.coverage.lines testing.coverage.branches testing.coverage.statements \
     testing.coverage.include testing.coverage.exclude testing.coverage.commands \
     testing.strong_areas testing.required_jobs git.forge_provider
   ```

2. **The project.** Read its workflow files in `.github/workflows/`, the coverage settings
   in its manifests and tool configs, and any coverage report. Quote each threshold and
   exclusion with its file and line. A project that ships something people install or run
   needs the packaging job. With no code yet, go by the stack the user has named, and call
   every coverage figure unknown.

   The policy is enforced with GitHub Actions only. With no `git.forge_provider`, see which
   service hosts the project:

   ```
   node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/forge.mjs" detect --dir .
   ```

   On `refuse`, print `reason` and `hint`, leave the host unset and go on. On `ask`, when
   `installed` holds only `defaults.provider` and `defaults.repo` is there, say "This project
   is {repo} on {provider}" and keep both. Otherwise ask what is missing:

   - header: "Code host"
   - question: "Which service hosts this project's repository?"
   - options:
     - "{provider} - uses the {binary} command" - one for each in `installed`, with `defaults.provider` first and labelled (recommended)
     - "None of these - it stays unset"
   - header: "Repository"
   - question: "Which repository is this project on {provider}? Write it as owner/name."
   - header: "Instance", only for Forgejo when `host` is null
   - question: "What address do you use in a browser to reach your Forgejo instance? Type just the host name, with no https:// and no path, and add the port as host:port only if it isn't the default one. This is the address you browse to, not the one git uses over SSH."

   On another service, say that the policy guides the agents and nothing enforces it.

3. **One recommendation,** to accept or adjust
   (`${CLAUDE_PLUGIN_ROOT}/cadence-core/references/seam-ask-user.md`). It holds:

   - the scope, `focused`, `integrated` or `thorough`, and why it fits;
   - line and branch thresholds: 85 each, or a higher one the project already has;
   - what is measured, what is left out, and the commands;
   - the strong areas, each with the requirement or the likely, costly defect behind it,
     and the answered risk surfaces;
   - the required jobs, with packaging when it applies;
   - what changes from today, and what this stack can't measure.

   Mark each coverage figure as measured, estimated or unknown. An estimate never becomes a
   threshold. A project below a threshold keeps it: say how far below it is and what work
   closes the gap. Lowering one, turning one off or leaving more out happens only when the
   user says so, and is shown as that.

   - **Go** measures statements only: `statements: 85`, `lines: 0`, `branches: 0`. Say that
     it isn't the same as a line threshold.
   - **Rust on stable** can't measure branches. Ask whether to use nightly or set
     `branches: 0`.

   - header: "Testing"
   - question: "Accept this testing policy for the project?"
   - options:
     - "Accept it - Cadence's agents follow it from now on"
     - "Adjust it - you say what to change, and it is shown again"

4. **Save it** in one call, as **Saving** in `config.md` says, each list as JSON from its own
   file: `testing.scope`, the three `testing.coverage` thresholds, `testing.coverage.include`,
   `.exclude` and `.commands`, `testing.strong_areas` and `testing.required_jobs`, with
   `git.forge_provider`, `git.forge_repo` and Forgejo's `git.forge_host` when they were asked. The
   commands keep `{lines}`, `{branches}` and `{statements}` as they are. The call writes
   `.github/cadence/coverage-policy.json` and no other file: the policy lives there, CI reads
   it, it has to be committed, and no config file holds a copy.

   Then check it:

   ```
   node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/planning.mjs" test-policy check --root .
   ```

   A project whose CI job isn't built yet reports its commands and jobs as missing and the
   file as untracked. That is expected. Say that the job still has to be built, and on an
   agile project add it to the backlog, at the top, as "Build the CI coverage job the
   testing policy asks for", unless an item for it is there. The calls are
   `agile.mjs backlog add --payload <file>`, with `{"name": "<the item>"}` in the file, and
   then `agile.mjs backlog move`.
