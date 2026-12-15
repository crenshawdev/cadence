<purpose>
Part of agile.md: the setup questions, asked once for a project. The ask step asks, and
writes nothing. The write step saves the answers after the project has started. What an
earlier run saved is never asked again.
</purpose>

<process>

<step name="ask">
Ask only what `setup` listed in `open`, in its order (`references/seam-ask-user.md`). Put
independent questions in one call. Keep each answer for the write step. A value that goes on
a command line is written in single quotes there, so ask again for one that holds a single
quote.

**reviewers.** See which outside models could review, in one message for `openai`, `gemini`,
`deepseek` and `deepinfra`:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/config.mjs" get review.key_file
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/review-provider.mjs" detect-models --provider <name> [--key-file '<review.key_file, when set>']
```

When none answers, don't ask: say that Claude reviews alone, and that
`/cad-config --review` adds others later. Otherwise ask, as a multi-select, and ask again
when Claude alone was picked together with another:

- header: "Reviewers"
- question: "Which outside models should review your work beside Claude? A model you pick reviews here only while your user-wide settings name it too, and /cad-config --review does that."
- options:
  - "{provider}" - one for each that answered
  - "Claude alone - no outside model reviews"

For each one picked, take its models from its answer: the first marked `flagship`, with
`high_effort: true` when there is one, the first `balanced` and the first `cheap`.

**forge.** Where the repository is hosted:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/forge.mjs" detect --dir .
```

- `configured`: it is answered. Ask nothing.
- `refuse`: print `reason` and `hint` and end, with nothing written. Cadence needs one
  host's command line tool.
- `ask`: don't ask what it already knows. When `installed` holds one provider, it is the one
  in `defaults.provider`, and `defaults.repo` is there, say "This project is
  {repo} on {provider}" and keep both. Otherwise ask what is missing:
  - header: "Code host"
  - question: "Which service hosts this project's repository?"
  - options:
    - "{provider} - uses the {binary} command" - one for each in `installed`, with `defaults.provider` first and labelled (recommended)
    - "None of these - setup stops here"
  - header: "Repository"
  - question: "Which repository is this project on {provider}? Write it as owner/name."
  - header: "Instance", only for Forgejo when `host` is null
  - question: "What address do you use in a browser to reach your Forgejo instance? Type just the host name, with no https:// and no path, and add the port as host:port only if it isn't the default one. This is the address you browse to, not the one git uses over SSH."

  On "None of these", say which tools were found and that
  `config.mjs set git.forge_provider=<provider>` sets one later, and end with nothing
  written.

**The repository itself.** Whenever a host is known, also when it was saved by an earlier
run, and `git remote get-url origin` prints nothing, ask, with none recommended:

- header: "Create repo"
- question: "Create {owner}/{name} on {provider} now? It will be created as a private repository."
- options:
  - "Create it - the repository is made on {provider} and set as this project's origin"
  - "Not now - setup carries on and nothing is created"

**surfaces.** Ask as `${CLAUDE_PLUGIN_ROOT}/cadence-core/references/risk-surface.md` says
under "Asking which surfaces count", and keep the picked `surfaces`:

- header: "Risky areas"
- question: "Which kinds of change should get an extra review?"

**git_identity.** Both, as open questions:

- header: "Git name"
- question: "What name should your commits in this project carry?"
- header: "Git email"
- question: "What email should your commits in this project carry?"

**records.** Git ignores the folder Cadence keeps its records in:

- header: "Records"
- question: "Git ignores your planning folder, so Cadence can't commit its records there. What should Cadence do?"
- options:
  - "Keep them local - the records stay in the folder and Cadence commits none of them"
  - "Stop - nothing is written, so you can change what git ignores and run /cad-agile again"

**testing.** Last. When the project has no code yet, ask first what it will be built with,
unless the design given with `--brief` says it in its `spine.md`:

- header: "Stack"
- question: "What will this project be built with? Name the language and the test tool, if you know them."

Then Read `${CLAUDE_PLUGIN_ROOT}/cadence-core/workflows/config-testing.md` and do its parts 1
to 3, without its question about the host. Part 4 waits.
</step>

<step name="write">
The project has started and the repository exists. Stop at the first failure, with its
`detail` and `hint`: what was written stays, and the next run asks only what is missing.

1. **Who commits,** when asked. Write the two answers to `name.txt` and `email.txt` with the
   Write tool, in a folder made with
   `D="$(mktemp -d "${TMPDIR:-/tmp}/cad-XXXXXX")" && case "$D" in (*[!A-Za-z0-9._/-]*) echo "scratch-unsafe: $D" >&2; exit 1;; esac && echo "$D"`,
   and save them in this repository only, never with `--global`:

   ```
   git config --local user.name "$(cat <D>/name.txt)"
   git config --local user.email "$(cat <D>/email.txt)"
   node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" check
   ```

   The check says whether a commit can be signed as that person.

2. **The answers,** in one call, each key only when it was asked:

   ```
   [ -e .planning/config.json ] || printf '{}\n' > .planning/config.json
   node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/config.mjs" set \
     'review.reviewers=["claude-subagent","<provider>"]' \
     'review.providers.<provider>.tiers.flagship=<id>' 'review.providers.<provider>.tiers.balanced=<id>' 'review.providers.<provider>.tiers.cheap=<id>' \
     git.forge_provider='<provider>' git.forge_repo='<owner/name>' git.forge_host='<host>' \
     'review.triggers.risk_surface.surfaces=["<surface>"]' planning.commit_docs=false
   ```

   `review.reviewers` is `["claude-subagent"]` when Claude reviews alone. Leave out a tier
   with no model. `git.forge_host` is for Forgejo, and `planning.commit_docs=false` is "Keep
   them local".

   Setup never writes the user's own file. For each outside model picked, look at
   `config.mjs get --global review.reviewers`, and when it isn't listed there, say that it
   reviews here only after `/cad-config --review`.

3. **The repository,** only after "Create it", which is what `--confirmed` says:

   ```
   node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/forge.mjs" create --provider <provider> --repo <owner/name> --confirmed --remote-url <url> --dir .
   ```

   The URL is `https://github.com/<owner>/<name>.git` on GitHub, and
   `https://<git.forge_host, with its port>/<owner>/<name>.git` on Forgejo. Leave
   `--remote-url` out on GitLab, whose tool sets the remote itself. On `ok:false`, print
   `reason` and `hint` and stop. When it also says `created: true`, the repository is there
   and only the remote is missing, so don't create it again.

4. **The testing policy,** when it was accepted: part 4 of
   `${CLAUDE_PLUGIN_ROOT}/cadence-core/workflows/config-testing.md`. When it wasn't asked
   and `policy_missing` is true, an earlier run saved the policy and stopped before its
   file:

   ```
   node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/planning.mjs" test-policy render --root .
   ```
</step>

</process>
