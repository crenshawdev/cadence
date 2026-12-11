# new-project forge pick (cold branch)

A section of `new-project.md`, the project initialization run. It holds item 6 of `setup`, the forge pick. `new-project.md` reads it at `setup` item 6, and `agile-setup.md` at its forge question.

6. **Pick a forge**, from the `forge.mjs detect` line in `new-project.md`'s `setup` script.
   Branch on `action` alone:

   - `configured` - this repository has already answered. Say NOTHING and ask
     nothing.
   - `refuse` - print the envelope's `reason` and its `hint`, one line each, and
     stop the forge step here. A forge is a precondition (FRG-02): do not invent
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

     **On "None of these" the step REFUSES and stops** - it does not fall
     through. Say it in the same shape the `refuse` action uses, two lines: a
     REASON naming what was looked for, reading the binaries off the envelope's
     `installed` ("tea and gh are installed; no provider was picked"), and a
     HINT naming how to set one later - `config.mjs set
     git.forge_provider=<provider>` against this repository's own
     `.planning/config.json`. Then stop the forge step: do not ask questions b
     and c, and run NO `config.mjs set` on this arm, so nothing is half
     persisted for the next run to read back as an answered question.

     Do not re-ask inside this run and do not invent a no-forge mode: a forge is
     a precondition (FRG-02), and the fix is to re-run this entry point once a
     provider is picked.

     Persist the answers in ONE call, against this repository's own
     `.planning/config.json` (the default target - no `--file`, no `--global`):

     ```
     node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/config.mjs" set \
       git.forge_provider=<provider> git.forge_repo=<owner/name>
     ```

     On the forgejo arm that same call carries `git.forge_host=<host>` as a
     third pair. On `github` and `gitlab` the pair is OMITTED entirely rather
     than written empty: null there means "fixed host, nothing to name", and an
     empty string would read back as an answered question.

     **Then offer to CREATE it, when there is nothing to create it beside.**
     Only on the arm where `git remote get-url origin` names nothing. Ask
     through the ask-user seam as a plain confirm, so no option carries
     `(recommended)`, and put all four facts in the question itself:

       - header: "Create repo"
       - question: "Create <owner>/<name> on <provider> now? It will be created as a private repository."
       - options: "Create it - the repository is made on <provider> and set as this project's origin" / "Not now - setup carries on and nothing is created"

     Visibility is not a question and is never asked: every repository Cadence
     creates is private.

     Only on "Create it", and never ahead of one:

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
     and stop the forge step. Do not continue as though a repository exists, and
     do not re-run the create: a `created:true` on that envelope means the
     repository IS there and only the remote is missing.
