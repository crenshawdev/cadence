# cad-decision-review workflow

Tries to prove one decision wrong, then checks each objection. It changes nothing: the
user decides what to do about what stands.

## 1. The decision

`$ARGUMENTS` is the path of a document that holds it, such as
`.planning/agile/project.md`. A decision is an `S-NN` line, or a line under Key decisions
or Decisions. When the path or the line isn't clear, ask
(`references/seam-ask-user.md`): "Which decision? (the document, and its S-NN or the
line)". When the line isn't in the file, say so and stop.

## 2. The reviewers

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/config.mjs" get review.reviewers review.decision_review.tier review.decision_review.effort
```

Show each `warnings[]` entry once, on `ok:false` too.

Write the instruction to a file in a scratch folder
(`D="$(mktemp -d "${TMPDIR:-/tmp}/cad-XXXXXX")"`):

> Refute the decision at <path>, line <n>: "<the decision, word for word>". Find the case,
> the limit or the alternative under which it is wrong, is already contradicted by the
> code, or costs more than it saves. Its wording is not the subject.

Send them in one message:

- **`claude-subagent`,** when the list holds it or is empty: the agent that
  `node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/route.mjs" agent-type --stem cad-reviewer`
  names, with the instruction as its prompt.
- **Outside models,** when the list holds any. The script uses those the user's own config
  turns on, at this command's tier and effort, and numbers the document's lines:

  ```
  node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/outside-review.mjs" run --trigger plan --decision --phase 0 --path <the document> --instruction-file <file> --out <a file in the scratch folder>
  ```

  Give the Bash call a timeout of 600000. `--out` holds each one's findings, and any
  `redactions` and `warnings`: say both when they are there. Name each entry of `dropped`
  with its reason.

When no reviewer is left, send `claude-subagent`. When that fails too, say that no
reviewer ran and stop. That is not the same as no objections.

## 3. Check each objection

- **A claim about a library or a service** is checked in its documentation: with Context7
  when a tool ending in `resolve-library-id` is there, whatever its prefix, and otherwise
  in the installed package's source, the lockfile's version or the docs in the repository.
- **A claim about the code** is checked in the code.
- What neither can settle is never ruled from memory.

Then rule each one:

- `survives`: it is right, and the decision has a gap.
- `partial`: it is right about less than it says, or something already covers part of it.
- `refuted`: the code or the documentation contradicts it.
- `unchecked`: nothing here could settle it. Say what would.

For `survives` and `partial`, write the change to the decision that would close the gap.

**With no objection,** check what the decision itself rests on: each statement in it
that would sink it if false. Call each one `confirmed` or `contradicted`, with where you
looked. A contradicted one is treated as an objection that survives.

## 4. Report

For each objection: the ruling, what settled it with its file and line or its source,
and the change you suggest. Then one line saying which reviewers ran, with the outside
models' tier and effort, and which didn't and why. When nobody objected, say that and
list what you confirmed.
