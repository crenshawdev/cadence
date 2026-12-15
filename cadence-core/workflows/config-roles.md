# /cad-config: models and effort

Part of `config.md`. Each of Cadence's five roles has a model and an effort it starts at.
Every question carries what is in force, so the user can keep it.

## Roles interview (`--roles`)

### 1. Which file

Look whether the user's own file has any roles set, since that decides what this run writes:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/config.mjs" layers --group "Models and effort"
```

- **No role has a value in the user's file,** or `--global` was given: the answers go to the
  user's file, all ten, whatever was picked.
- **Otherwise** they go to this project's file, and only the ones that changed.

Say which file it is before asking.

### 2. The questions

Three calls (`${CLAUDE_PLUGIN_ROOT}/cadence-core/references/seam-ask-user.md`): model and
effort for `cad-planner` and `cad-verifier`, then for `cad-reviewer` and `cad-executor`, then
for `cad-plan-checker`, with the risk question below.

**Model,** word for word:

- `cad-planner`: "Which model writes your plans? Everything built later follows them, so a stronger model costs more here and saves rework later."
- `cad-verifier`: "Which model checks each built story against its acceptance lines? A stronger one misses less."
- `cad-reviewer`: "Which model runs the Claude reviewer? If you use it, it runs on every review, so a cheaper model saves the most and a stronger one catches more."
- `cad-executor`: "Which model writes the code, one run per story? It is the largest cost in a sprint, so a cheaper model saves the most and a stronger one makes fewer mistakes."
- `cad-plan-checker`: "Which model checks each plan before any code is written? It runs only when plan checking is on, and the work is short, so a cheaper model often does."

The choices are the session's model ("use whatever model you are running", saved as
`null`), `opus` ("strongest, costs the most"), `sonnet` ("in the middle, and most work fits
here") and `haiku` ("cheapest, least capable"). Put the one in force first, labelled
`(current)` when this file holds it and `(in force)` when it comes from elsewhere. When it is
another name, it takes the place of the one least like it, and the last description names
what was left out, as "reachable via `Other`". Name `fable` there too, with its conditions: it
needs 30-day data retention and refuses some security review work.

A typed name is saved as it is. One this session can't use still runs, on the session's
model, with a warning, so read the saved name back to the user.

**Effort,** for each role in turn: "How hard should the {planner | verifier | Claude reviewer
| executor | plan checker} work when it starts? If the setting Retry a failure at higher
effort is on, a failed try retries one step harder."

The choices are `low` ("light thinking, fastest"), `medium` ("moderate thinking"), `high`
("deep thinking"), `xhigh` ("very deep thinking, slower"), `max` ("the deepest thinking,
slowest and costliest") and the role's default, saved as `null`. Offer the one in force first
and the three likeliest, and name the rest as "reachable via `Other`".

**The plan review.** A story whose files touch a risky area has its plan review made
blocking. Ask:

- header: "Risky plans"
- question: "Which risky areas should not make a story's plan review blocking? The review of the actual changes still runs."
- options:
  - "Leave it as it is (recommended) - areas already skipped stay skipped"
  - "Choose areas to skip - you pick them next"

After "Choose areas to skip", ask which, as multi-selects over two questions of four, with
what each one means from `${CLAUDE_PLUGIN_ROOT}/cadence-core/references/risk-surface.md`, and
the ones skipped now named in the question. The picked list replaces the old one.

### 3. Save

Do **Saving** in `config.md`. The risk answer is a setting of its own,
`review.triggers.risk_surface.waive_routing_floor`: save it in this project's file, in a call
of its own, and only when areas were picked. Name each file that was written. With no change,
write nothing.

## Stakes migration

`stakes` was one level that set every role's model and effort. Nothing reads it any more, and
its value has to be turned into the ten settings before it is removed.

1. Read both files for a top-level `stakes`, each by itself. This is the one time they are
   read directly, because the question is which file holds it.
2. Turn the value of each file that has one into ten settings for that same file:

   | Was | Models | Effort |
   |---|---|---|
   | `solo` | `sonnet` for all five | planner, verifier and executor `high`, reviewer `medium`, plan checker `low` |
   | `shipped` | `opus`, and `sonnet` for the plan checker | planner, reviewer and executor `high`, verifier and plan checker `medium` |
   | `critical` | `opus` for all five | `xhigh` for all five |

3. Show the ten for each file and ask:

   - header: "Roles"
   - question: "Your old setting `stakes` is retired. These ten settings do what it did. Save them in {file}?"
   - options:
     - "Save them as shown (recommended)"
     - "Change some - you go through the questions, starting from these"

4. Save all ten in that file, the ones the user kept as shown included, as **Saving** in
   `config.md` says. Only when that answered `ok:true`, remove the old key from the same file:

   ```
   node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/config.mjs" unset [--global] stakes
   ```

5. Say which files changed, and that the review settings didn't come across: the gates, and
   the outside reviewers' tiers and efforts, are at their defaults unless set by name. Then
   run the command that brought you here again.
