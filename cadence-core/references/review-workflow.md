# The review panel as a workflow

Step 4 of `references/review-triggers.md` sends a fire here when it takes the workflow path. This file is one procedure, in order. The record's mechanics are `references/review-record.md`'s and the triage is `references/triage-gate.md`'s, and neither is restated.

The reviewers and one checker per raising voice, which rules on every finding that voice raised, run inside `workflows/review-panel.js`. Steps 1 to 3 of the fire stay with you, and so do the merge, the record and the triage. From the launch to the notice you dispatch nothing else: end the turn at the launch.

## 1. Compose `args`

Make this fire's scratch directory first and print it: `D="$(mktemp -d "${TMPDIR:-/tmp}/cad-XXXXXX")" && case "$D" in (*[!A-Za-z0-9._/-]*) echo "scratch-unsafe: $D" >&2; exit 1;; esac && echo "scratch dir: $D"`. Write the printed path as a literal into every later call, because each Bash call starts with `$D` empty. Every file of this fire lives in it, and no two fires share one.

One `args` object:

- `trigger`, `instruction`: step 2's.
- `artifact`: one string, since the script puts it straight into the reviewer's prompt, so compose it from step 2's shape. On a refs fire, where shape (a) is the object `{base_ref, head_ref}`, it is the text `git diff` then a space, then `<base_ref>..<head_ref>` with both filled in. On a staged scope it is the `git diff` call with `--cached` and its paths. On a path fire it is the path. On a refs fire whose site names a repository `<dir>`, as build-review.md's step 9b does for a clone's range, it is the same text with `-C <dir>` after `git`, then the two refs, so the reviewer reads the clone's range and not one the project's repository can't resolve. In this file's every `git -C <dir>`, `<dir>` is filled in single-quoted, a `'` inside it written as `'\''`, because a clone's directory may hold a space and the reviewer runs the text as given.
- `reviewers`: step 3's set.
- `agent_type`, `model`: the step-1 resolve's, `model` null when it answered none.
- Each provider in the set, composed before you launch. Run `references/review-cross-model.md`'s composer as written, check the run token there, and take the model, tier and effort off the step-1 line. Then pass:
  - `wrapper_agent_type`: the `agent_type` that `route.mjs agent-type --stem cad-reviewer-low` prints.
  - `providers`: `{"<name>": {"line", "envelope", "timeout_ms", "model"}}`. `line` is that file's seam call whole, with `--trigger <trigger>` on it and every path absolute, `${CLAUDE_PLUGIN_ROOT}` written out, because the variable is unset in a workflow agent. `envelope` is a new path in the scratch directory, where the wrapper tees the provider's own output. `timeout_ms` covers `review.request_timeout_ms`, at most 600000. `model` is the provider's, for the record.
- `plans` and `cross_agent_type`, on a `plan` fire over more than one plan file only: `plans` is a list of `{"plan", "path", "input"}`, one per plan file, `plan` its number, `path` written exactly as `artifact` writes it, and `input` that plan's input, from `planning.mjs`'s `brief --phase <N> --plan <k> --role reviewer --out-dir <the printed directory>` run once per plan file before the launch, written as the absolute path the answer names. A refused answer is named in one line and that entry goes without `input`, so its reviewer reads the artifact, then the phase input. `cross_agent_type` is the `agent_type` that `route.mjs agent-type --stem cad-reviewer-low` prints. The script then runs one reviewer per plan, handed its own plan and the artifacts the plans are checked against, and one cross-plan reviewer that reads across them for a success criterion no plan delivers and a broken `depends_on` or tests-pin chain. A fire over one plan file passes neither and runs one reviewer. Each provider's payload is still composed once, over every plan file. Step 3's envelope then lists each under `voices` by its own name, `claude-subagent-plan-<k>` and `claude-subagent-cross-plan`.
- `checker_artifact`: a checker holds no Bash, so it opens one file with Read. On a refs fire write the range's diff to a file in the printed directory, the way step 2's shape (c) does, and pass its path. On a staged scope write the staged diff the same way. On a path fire pass the same path as `artifact`. On a refs fire whose site names a repository `<dir>`, write that diff file from that repository with `git -C <dir>`.

## 2. Launch

Launch the `Workflow` tool by its named entry `cadence:review-panel` with `args`. If the name does not resolve, launch it with `scriptPath` set to `${CLAUDE_PLUGIN_ROOT}/workflows/review-panel.js`. The result prints `Transcript dir` and `Run ID`, so keep both.

A launch the host refuses is named in one line, and this fire's steps 4 and 5 run on today's path because no workflow ran.

Otherwise end the turn.

## 3. On the notice

The notice holds no finding text. The seam reads the run file whole, `workflows/<Run ID>.json` under the session directory `Transcript dir` names, and the findings and rulings from the run's journal beside it, `subagents/workflows/<Run ID>/journal.jsonl`, which it finds from the run file.

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/planning.mjs" workflow-run --phase <N> --run-file <run file> --out-dir <the scratch directory printed in step 1> --payload-ref <the payload reference step 2 assembled> [--plan-reads "<k>=<path>,<input>;..."] [--answers-file <path>] [--notice-tokens <n> --notice-turns <n> --notice-duration-ms <n>]
```

A story's run passes `--sprint <sprint>` in place of `--phase`, and `--plan-reads` names each story by the token key `review-panel` was given, which holds no `/` (not a path, as a wave's `--plans` takes).

The same call bills the run before it judges anything, so a killed or refused run still pays for its agents: one bracket per agent in the run file. Reviewers bill under `cad-reviewer`, checkers under `review-checker` and a provider wrapper under `review-provider-wrapper`. Pass `--plan-reads` with one `<k>=<path>,<input>` per `plans` entry that carried `input`, joined by `;`, from that entry's `plan`, `path` and `input`, so that plan's reviewer and its checkers bill what they were handed. Leave the flag off when no `plans` entry carried `input`. Write no bracket by hand; calling it again is safe, because a run is billed once. When the run file cannot be read or holds no agent rows, pass the notice's totals (its tokens, tool uses and duration in ms, as plain whole numbers) and it bills them as one `review-workflow` bracket.

A provider voice runs through a wrapper agent that retypes the envelope, so the seam judges the voice on the envelope file, which wins. A finding whose checked copy differs from the file, or that the agent left out, lands in `unruled`, and a retyped finding the file does not hold is dropped. With no readable envelope the seam uses the agent's own return. `notes` names each of these, `providers` says which source each voice came from, and a provider that reports `ok:false` is in `dropped` with its reason.

It writes `payload.json` (the record's payload), `survivors.json` (the review file's input) and `answers.json` (what you have answered so far) into the scratch directory, and prints one envelope: `counts`, the `voices` that ran, the voices `dropped` with their reasons, `unruled`, `needs_answer`, `ready` and, when it is not, `not_ready`. It adds no ruling of its own.

- **`providers` and `notes`**: print each `notes` line as it stands. Say in one line how many credential-shaped spans a voice's `redactions` replaced before sending, and relay its `warnings`, as `references/review-cross-model.md` states.
- **`unruled`** lists findings with no usable ruling: a checker returned nothing or none ran, a provider finding's checked copy differs from the envelope, or its ruling the record cannot store (a refutation with no counter-evidence file, a finding ruled neither with no next check, a blank heading). Open the cited code and rule each one yourself.
- **`needs_answer`** lists findings shown at `blocker` or `high` that no fix or override has settled, a downgraded one included, which the record takes only with a fix commit, a fix file or an override. A survivor ruled neither is marked `suspected`.
- **Answers** are a file, `{"answers": [{"voice": ..., "index": ..., ...}]}`, with the voice and index the envelope names. A ruling is `ruling` (`survived`, `downgraded` or `refuted`) with `counter_evidence` for a refutation, a `severity` below the raised one for a downgrade, and any of the six texts the finding lacks. A settlement is `fix_commit`, `fix_file` or `overridden: true`, and an override on a downgraded finding also re-rules it `survived`. Run the same call again with `--answers-file`: earlier answers are kept, and a later answer replaces only its own group on its own finding.

A `blocker` or `high` in `needs_answer`, a finding the checker proved higher than it was raised included, gets its answer from triage: a fix's commit or file, or an override. So it waits for step 4. `references/review-triggers.md` step 5's order stands: nothing is recorded while one is open.

Repeat until `unruled` is empty, then go to step 4.

A reviewer that returned nothing never reads as a verdict. Name each voice in `dropped` in one visible line with its reason before you go on. When none were left, the script already ran the `claude-subagent` fallback once (that voice is in `voices`). Rule each `unruled` finding by opening the code it cites, and answer with its ruling and all six headings, so its survivor's section is not missing from the review file.

A call the seam refuses has already run and spent its agents, so today's path is not run as well. Name the reason in one line, treat the gate as one that could not be evaluated, the arm `references/triage-gate.md` states, and ask whether to run this fire once more on today's path or move on. That includes `run-no-voice`, where even the fallback returned nothing: never say adjudication killed everything. It includes `journal-unusable` too, where the journal is missing, unreadable, over its cap or holds no result for a voice that ran: a run with findings never reads as clean.

## 4. Merge, then the file, the record and the triage

Merge duplicates and group shared root causes by editing `survivors.json`: join the `voices` of survivors that are one finding and set a one-line `root_cause` on those that share one. The rulings are already in `payload.json` per voice, so the merge costs the record nothing.

Then run the review file seam on `survivors.json` and triage, as `references/review-record.md` and `references/triage-gate.md` state. Put each answer triage settles into the answers file, a fix's `fix_commit` or `fix_file` on any finding or an override, and run step 3's call again with `--answers-file` until `ready` is true. Only then write the record and the receipts from `payload.json`, which the merge never touched.

**A blocking `risk_surface` fire** runs steps 1 to 3 as written, then merges and writes the review file from `survivors.json` as above. Then the gate is `references/triage-gate-blocking.md`'s, not a triage: nothing is asked when no `blocker` or `high` survives, and when one does the run halts, with the fix or the user's override as the only ways on. The seam's `needs_answer` and `ready: false` hold the record back until each such finding has a `fix_commit`, a `fix_file` or `overridden: true` in the answers file, and `risk-check status` refuses to report the plan done until the receipt is written.

## Where each site resumes

The launch ends the turn at every site, and the notice resumes the step that fired it, which states what follows: `/cad-plan` and `/cad-plan-review`, `/cad-execute` and step 5 of `references/execute-workflow.md`, `/cad-task`, `/cad-debug` and `/cad-verify`.

## Two notices close together

Two fires can be running at once. Each keeps its own scratch directory and its own run file, and a notice is handled only against its own fire: its `Run ID`, its directory, its label. Run step 3's call as each notice arrives, since that bills the run. A triage question ends the turn, so a second notice that arrives meanwhile waits: its survivors are presented after the first's answer is applied, one question at a time, each naming its trigger and discriminator. Nothing is merged across fires.
