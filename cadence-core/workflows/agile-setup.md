<purpose>
Read on demand by agile.md: /cad-agile's setup, the one place it is asked. The
ask step puts every question the project hasn't answered, once, before anything
is written, and the write step writes the answers. A later step that finds a
question open refuses and points to /cad-agile.
</purpose>

<process>

<step name="ask">
Ask only the questions `agile.mjs setup` listed, in the order it listed them.
Write nothing in this step: each answer is held until the write step. A value
that goes on a command line is single-quoted there, and one holding a single
quote is asked again. Every question goes through the ask-user seam
(`references/seam-ask-user.md`) and holds no backtick, dotted key or internal
term.

When `forge` is listed, run this first, so a refusal comes before any question:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/forge.mjs" detect --dir .
```

On `refuse`, print its `reason` and `hint`, one line each, and stop with
nothing written.

**reviewers.** Read `review.key_file`, then in ONE message detect openai,
gemini and deepseek:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/config.mjs" get review.key_file
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/review-provider.mjs" detect-models --provider <name> [--key-file '<review.key_file, only when it is set>']
```

Offer each provider that answered `ok:true`, multi-select, and last "Claude
alone". Claude alone chosen with a provider is asked again.

- header: "Reviewers"
- question: "Which outside models should review your work beside Claude? A model you pick reviews here only while your user-wide settings name it too, and /cad-config --review does that."
- options:
  - "{provider}" - one option for each provider that answered
  - "Claude alone" - no outside model reviews

When none answered, ask only this:

- header: "Reviewers"
- question: "No outside review provider answered, so Claude alone reviews. You can add outside reviewers later with /cad-config --review."
- options:
  - "Claude alone" - no outside model reviews

Hold the answer as the list `["claude-subagent", ...the providers chosen]`.
There is no way to leave it unanswered, so a later run never asks it again.

**forge.** Pick a forge, from the detect line above.
Branch on `action` alone:

- `configured` - this repository has already answered. Say NOTHING and ask
  nothing.
- `refuse` - print the envelope's `reason` and its `hint`, one line each, and
  stop the run here with nothing written. A forge is a precondition: do not invent
  a no-tracker mode, and do not fall through to the questions below.
- `ask` - put the questions to the user through the ask-user seam
  (`references/seam-ask-user.md`), in this order:

  a. **Which forge**, as a structured choice over the envelope's `installed`
     entries - one option per entry, naming the provider and the binary that
     drives it. When `defaults.provider` names one of those providers, put
     that option FIRST and label it `(recommended)`; when it is null, offer
     them in the order the envelope lists and label NOTHING. Always offer one
     more option than there are providers - **None of these**, last in the
     list.

     - header: "Code host"
     - question: "Which service hosts this project's repository?"
     - options:
       - "{provider}" - uses the {binary} command, one option for each installed service
       - "None of these" - none of these is the service this project uses, so setup stops here
  b. **Which repository**, as `owner/name`. Pre-fill it from `defaults.repo`
     when the envelope offers one, so the user CONFIRMS rather than retypes;
     ask it outright when it does not.

     - header: "Repository"
     - question: "Which repository is this project on {provider}? Write it as owner/name."
     - options:
       - "{owner}/{name}" - the repository this project's remote already points to, shown only when setup found one, otherwise you type it

  c. **Which Forgejo instance** - asked ONLY when the chosen provider is
     `forgejo` and the envelope's `host` is null. Open-ended per the ask-user
     seam, with NO default offered. Ask for the instance the user reaches in
     a BROWSER - `forge.example.com` - and NOT the SSH endpoint the remote
     URL carries, which is often a different name (`ssh.example.com`). Say
     that the answer may carry a PORT when the instance is not on the default
     one, spelled `host:port` - `forge.example.com:3001` - and that it is the
     port the BROWSER reaches, never the SSH port. `github` and `gitlab` are
     never asked this; their hosts are fixed.

     - header: "Instance"
     - question: "What address do you use in a browser to reach your Forgejo instance? Type just the host name, with no https:// and no path, and add the port as host:port only if it isn't the default one. This is the address you browse to, not the one git uses over SSH."
     - options: none, you type the address

  **On "None of these" the run REFUSES and stops with nothing written** - it does
  not fall through. Say it in the same shape the `refuse` action uses, two lines: a
  REASON naming what was looked for, reading the binaries off the envelope's
  `installed` ("tea and gh are installed; no provider was picked"), and a
  HINT naming how to set one later - `config.mjs set
  git.forge_provider=<provider>` against this repository's own
  `.planning/config.json`. Do not ask questions b
  and c, and run NO `config.mjs set` on this arm, so nothing is half
  persisted for the next run to read back as an answered question.

  Do not re-ask inside this run and do not invent a no-forge mode: a forge is
  a precondition, and the fix is to re-run /cad-agile once a
  provider is picked.

**Then offer to CREATE it, when there is nothing to create it beside.**
Only on the arm where `git remote get-url origin` names nothing. Ask
through the ask-user seam as a plain confirm, so no option carries
`(recommended)`, and put all four facts in the question itself:

  - header: "Create repo"
  - question: "Create <owner>/<name> on <provider> now? It will be created as a private repository."
  - options: "Create it - the repository is made on <provider> and set as this project's origin" / "Not now - setup carries on and nothing is created"

Visibility is not a question and is never asked: every repository Cadence
creates is private.

Hold the provider, the repository, the host when asked, and whether to create it.

**surfaces.** Run
`node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/planning.mjs" detect-surfaces --root .`
and ask as `references/risk-surface.md` states under "The set is chosen ONCE":
its eight definitions as the question's context, the envelope's `options` in
the order they came, the first marked (recommended).

- header: "Risky areas"
- question: "Which kinds of change should get an extra review?"

Hold the chosen option's `surfaces` list.

**git identity.** Ask both, with no options:

- header: "Git name"
- question: "What name should your commits in this project carry?"
- header: "Git email"
- question: "What email should your commits in this project carry?"

Hold both. They are written to this repository's git config and nowhere else.

**records.** Listed only when git ignores the planning folder while records are
set to be committed:

- header: "Records"
- question: "Git ignores your planning folder, so Cadence can't commit its records there. What should Cadence do?"
- options:
  - "Keep them local" - the records stay in the folder and Cadence commits none of them
  - "Stop" - nothing is written, so you can change what git ignores and run /cad-agile again

"Stop" ends the run with nothing written. Hold "Keep them local".

**testing.** Last. Read `${CLAUDE_PLUGIN_ROOT}/cadence-core/workflows/config-testing.md`'s
Testing policy arm once and follow its items 1 to 3. The forge is already
answered, so skip item 2's forge step. With `--brief`, the stack the user
states is the design's `spine.md` stack decisions. Hold the accepted values.
Item 4 waits for the write step.
</step>

<step name="write">
Run after `agile.mjs start` and agile.md's own `git init` line, so the
repository exists, and before the switch commit, so that commit is made as the
identity written here. Make no `git init` here. Stop at the first failure with
its `detail` and `hint`.

1. The identity, only when it was asked. Make a scratch folder, write the name
   and the email into it with the Write tool as `name.txt` and `email.txt`,
   then run the two lines with that folder's path. Never `--global`
   (`references/conventions.md`, Caller-derived text):

   ```
   D="$(mktemp -d "${TMPDIR:-/tmp}/cad-XXXXXX")" && case "$D" in (*[!A-Za-z0-9._/-]*) echo "scratch-unsafe: $D" >&2; exit 1;; esac && echo "$D"
   ```

   ```
   git config --local user.name "$(cat <D>/name.txt)"
   git config --local user.email "$(cat <D>/email.txt)"
   ```

2. Judge signing again, now in the repository with the identity it will commit
   as. On `ok:false`, stop:

   ```
   node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" check
   ```

3. A new project has no config file, and `config.mjs set` refuses without one.
   Write an empty one when it's missing, and never a copy of the template, which
   answers the reviewers question for a run stopped after it:

   ```
   [ -e .planning/config.json ] || printf '{}\n' > .planning/config.json
   ```

4. One `config.mjs set` holding every held answer except testing, each key only
   when its question was asked: `review.reviewers`, `git.forge_provider`,
   `git.forge_repo` and, for forgejo, `git.forge_host`,
   `review.triggers.risk_surface.surfaces` and `planning.commit_docs=false`:

   ```
   node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/config.mjs" set \
     'review.reviewers=["claude-subagent","<provider>"]' git.forge_provider='<provider>' git.forge_repo='<owner/name>' \
     'review.triggers.risk_surface.surfaces=["<surface>"]' planning.commit_docs=false
   ```

   For each outside provider chosen, read
   `config.mjs get --global review.reviewers`. When it doesn't name the
   provider, say in one line that it reviews here only once the user-wide
   settings name it, and that /cad-config --review does that. Setup never writes
   the user-wide settings.

5. When the user said to create the repository:

   ```
   node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/forge.mjs" create \
     --provider <provider> --repo <owner/name> --confirmed \
     --remote-url <url> --dir .
   ```

   `--confirmed` says the user was asked and answered "Create it": pass it only
   on that answer.

   `--remote-url` is passed on `forgejo` and `github` and OMITTED on `gitlab`.
   Those two providers' create commands wire no git remote, so the seam adds
   `origin` itself and needs the URL to point it at; `glab` wires its own. On
   `forgejo` build it from the `git.forge_host` just confirmed above - WHOLE,
   port and all, since the seam refuses a URL whose port the configured
   instance does not serve - and on `github` from the fixed `github.com`, each
   with the answered slug - `https://<host>/<owner>/<name>.git`.

   On an `ok:false`, print the envelope's `reason` and `hint`, one line each,
   and stop. Do not continue as though a repository exists, and
   do not re-run the create: a `created:true` on that envelope means the
   repository IS there and only the remote is missing.

6. Item 4 of the testing arm, only when testing was asked: its `config.mjs set`,
   then:

   ```
   node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/planning.mjs" test-policy render --root .
   ```

A run stopped partway leaves what it wrote, and the next one asks only what is
still open.
</step>

</process>
