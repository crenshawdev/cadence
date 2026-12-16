# /cad-config: outside reviewers

Part of `config.md`. Gives each outside provider the models it reviews with, and turns it
on. Model names come from the provider, never from memory.

## 1. What each one offers

In one message, for `openai`, `gemini`, `deepseek` and `deepinfra`:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/review-provider.mjs" detect-models --provider <name> [--key-file <review.key_file, when set>]
```

- **`ok:true`:** `models` holds an `id`, a `tier` (`flagship`, `balanced`, `cheap`, or null
  for one Cadence doesn't know) and `high_effort`. Show its `warnings`.
- **`no-key`:** say where the key goes, from `detail`, and go on with the others.
- **Any other failure:** show `detail`, and ask whether to try again, type the model names,
  or skip this provider. `over-response` means the answer was too big, not that the
  network failed.

When none answered, Claude goes on reviewing alone. Say so and end.

## 2. Which model for which tier

For each provider that answered, fill the three tiers from the models marked with them,
taking one with `high_effort: true` for `flagship` when there is one. A tier with nothing
marked for it is empty. Show all three beside what is set now and ask:

- header: "{provider}"
- question: "Use these models for {provider}? flagship: {id}, balanced: {id}, cheap: {id}."
- options:
  - "Use them (recommended)"
  - "Change one - pick another model for a tier, or type its name"
  - "Skip {provider} - nothing changes for it"

Save the three as **Saving** in `config.md` says, as
`review.providers.<name>.tiers.flagship`, `.balanced` and `.cheap`. Save an empty one as
`null`, or its old model stays. A review whose tier is empty goes to Claude.

## 3. Turn it on

An outside model reviews a project only when the project's list and the top of the user's own
file both list it under `review.reviewers`. Add the name to the project's list, keeping the others.

Then look at the user's own list, `config.mjs get --global review.reviewers`. When it has
the name already, say that it reviews here from now on, and in every other project that
lists it. Otherwise ask, with none recommended:

- header: "Your file"
- question: "{provider} reviews here only when your own config lists it too. That lets it review, on your key, in every project that lists it, and in every project with no list of its own. Add it?"
- options:
  - "Add it - {provider} reviews this project"
  - "Not now - it stays off everywhere, and /cad-config --review asks again"

On a yes, add the name to that list, or to `["claude-subagent"]` when there is none, and
save it with `--global`. Then go to **Before ending** in `config.md`.
