# Cadence commands

Invoke as `/cad-<name>`.

## Agile path

| Command | What it does |
|---|---|
| `/cad-agile [--brief <design folder>]` | Adds an epic from a Seldon design or its own questions, while other work is open, and refuses a design already added. The first run asks the setup questions once. A project planned in phases is first listed, asked, archived and its open work copied, a 4.5.0 to 4.7.0 agile project is offered a conversion, and a new one is marked as on the agile path. |
| `/cad-backlog [<entry> to top\|<position>\|before <entry>\|after <entry>\|drop <item>\|edit <item> <done-when lines>]` | Shows the agile backlog in order, one numbered line per entry. With a move it makes that one move, with `drop` takes one item out, or with `edit` replaces one item's done-when lines and each open sprint's copy, commits the files and shows the new order. |
| `/cad-next` | The agile path's next step. Needs setup (`/cad-agile`). Refinement and sprint planning run on the release branch (made from main on the first run). Refinement proposes stories with acceptance lines, files, builds-on and size, asks you to approve sizes, splits an L, moves them to ready, commits. Sprint planning lists the ready stories with sizes, marks a suggested set and why, and your pick becomes a planned sprint. A build works the next wave of the sprint's stories on the sprint's branch, each planned just before it's built and done only when its acceptance lines pass, one wave a run, and a run that plans a story ends before building it. The review runs once every story is done or held and shows what the sprint delivered: an accepted sprint lands on the release branch, and when something isn't right you choose between sending it back and fixing it inside the sprint. The retrospective runs once the review has finished, on the release branch. It shows the sprint's evidence, drafts what went well, what could be better and what to change next for you to approve, puts each change in the backlog, makes a lesson a standing rule only once it has happened in two sprints and shows in a commit, and closes the sprint. |
| `/cad-release` | Cuts a release when you decide to. Needs the agile path (`/cad-agile`). It ships everything accepted since the last release under the version its release branch was named for, and shows the stories by epic and which requirements ship and which are still open without stopping for the open ones. It writes the notes from the stories, commits them on the release branch, merges the release branch into main as one merge commit naming the version, and tags that commit with the notes as the tag's message. Then it deletes the release branch here and on its remote, so the next `/cad-next` asks for the next version and makes a new branch. Unfinished epics stay open and nothing is closed. The remote branch's delete is its only push, and `/cad-land` pushes main and the tag. A run stopped partway is finished by the next one. |
| `/cad-task <desc>` | Small task, atomic commits (`--plan` for multi-step). Agile project: urgent fixes, off main, into main, then the release branch; a collision lists the files, offers an agent or you. Not urgent: `/cad-capture`. Pushes nothing. |

## Review & quality gates
These run on demand; the automatic reviews are under Capabilities.

| Command | What it does |
|---|---|
| `/cad-plan-review <path>` | On-demand plan review through the `plan` trigger (for hand-written / imported / edited plans). |
| `/cad-decision-review <path>` | On-demand refute-then-adjudicate pass over one load-bearing decision, grounded against the codebase, and against Context7 when its tools are available. |
| `/cad-minimalism-review [path\|dir]` | On-demand ranked delete-list over code that works and should not exist - reinvented stdlib, one-implementation abstractions, dead flexibility, config nobody sets. Applies nothing. |
| `/cad-debug <symptom>` | Scientific-method debugging with `/clear`-persistent state; user-gated consult at dead-ends (`list`/`status`/`continue`/`--diagnose`). |
| `/cad-docs-verify [path]` | Verify doc claims (paths, commands, symbols, config) against the live code. Reports; never rewrites. |

## Lifecycle & git
| Command | What it does |
|---|---|
| `/cad-land [base]` | Publish - report git state plus the tracker (which issues this branch's commits reference, which are still open; reads only, closes nothing; `git.issue_check: false` turns it off), ask the mechanism with NO default (push / MR-PR / tag / leave local), do exactly that. With `git.auto_close` true in both config layers it closes unattended instead (PR -> merge), asking once, before the tag push. Fires no review of its own. |

## Support
| Command | What it does |
|---|---|
| `/cad-capture <text>` or `/cad-capture --cadence [todo\|seed\|note] <text>` | Adds the text as an item at the bottom of the backlog. `--cadence` sends it to Cadence's own queue instead, for friction with Cadence noticed on another project. |
| `/cad-config [--walk \| --review \| --surfaces \| --testing \| --roles [--global] \| key=value \| a sentence]` | Configure the config. The opt-in menu is off by default; `/cad-config workflow.config_menu=true` turns it on. With it on, no argument opens six groups with counts, and a sentence (`make reviews cheaper`) shows each matching setting's current value, new value and file and writes after a yes. With it off, no argument opens the walk. `--walk` walks the settings the walk carries. `--review` sets up review providers with model detection. `--surfaces` re-opens the risk-surface question. `--testing` accepts or reopens the testing policy. `--roles` sets a model and a start rung per role, then the risk floor, writing repo diffs, or the user-global layer with `--global`. |
| `/cad-help [command]` | This reference (a command name shows just that entry). |
| `/cad-spike <question>` | Time-boxed risk-first experiment with falsifiable criteria and a verdict. Throwaway code, one SPIKE.md. |
| `/cad-why <path>[:<line>]` | Why is this code like this - a git-log chain over one file (or file and line), joined to the story, task, decision and review record on disk. Read-only. |

## Capabilities (not standalone skills)
- **Adversarial review** - references/review-triggers.md. Fires at plan / diff /
  risk_surface; claude-subagent by default, OpenAI, Gemini,
  DeepSeek or DeepInfra via `/cad-config --review`.
- **Consult** - references/consult.md. User-gated second-model help at dead-ends,
  offered by cad-debug and a build (structural stop).

## Help and bug reports
Questions: #tools-help on the Foundation Discord, https://jcrenshaw.dev/discord.
Bugs: https://github.com/crenshawdev/cadence/issues.
