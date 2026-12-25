# cad-minimalism-review workflow

Asks whether the code the user names needs to exist, and returns a ranked list of
what could be deleted. It changes nothing.

## 1. Find the target

`$ARGUMENTS` names one file or one folder. When it names neither, or both, ask once
(`references/seam-ask-user.md`): "What should this pass try to delete? (a file or a
folder)", and go on with that answer.

When the target isn't there, say so and stop. Don't widen it to the folder above or
guess which file was meant.

## 2. Send the reviewer

Get the agent's name, and use plain `cad-reviewer` when the call answers `ok:false`:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/route.mjs" agent-type --stem cad-reviewer
```

Dispatch it once with the target's path, never its text, and this instruction:

> Find code that works and should not exist. There are four kinds. (1) Something the
> language, its standard library or a dependency already in this project provides.
> (2) An abstraction with one implementation: an interface, base class, factory or
> wrapper with a single subclass or a single caller. (3) Flexibility nothing uses: a
> parameter, hook, mode or extension point no caller exercises. (4) Configuration
> nobody sets: a key, flag or environment variable no code reads, or one every caller
> leaves at its default.
>
> When the target is a folder, list its files first and cover all of them. Search the
> whole repository for callers before you call something unused: tests, config,
> scripts and names built from strings count.
>
> `claim` says what can go and which kind it is. `failure_scenario` says what deleting
> it would cost: who has to change, and what stops working, or "nothing". `severity`
> is how much the deletion buys, from `blocker` for the most to `low` for barely worth
> it. A bug is not a finding here, and "it works" is no defense.

When the dispatch fails or its answer can't be parsed, say what failed and that
there is no list. Don't show an empty one.

## 3. Show the list

Order it by `severity`, the most valuable deletion first, and give each entry its
file and line, the claim, and the `failure_scenario` under the label "Cost of
deleting". Keep the reviewer's words. Don't print the word `blocker` as if something
were broken: call the four ranks most, much, some and little.

With no findings, say that the pass read `<target>` and found nothing to delete.

Close with one line: nothing was changed, and the user can delete what they pick or
park it with `/cad-backlog add`.
