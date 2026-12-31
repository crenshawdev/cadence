# Cadence commands

Invoke as `/cad-<name>`.

## Agile path

| Command | What it does |
|---|---|
| `/cad-agile [title]` or `/cad-agile edit <epic> [--initiative <number\|none>] [--catch-all <yes\|no>] [--review <date\|none>] [--branch <name>] [<what should change>]` | Adds an epic from your answers: its title, what it should achieve, whether it's a catch-all and when to review it, and whether it's part of an initiative. `edit` changes one: the flags are saved at once, and Claude writes new text that is saved after your yes. `--branch` names the branch the epic's work goes on, apart from bugs that go in a patch. The first run in a project asks the setup questions once. All of it is saved in Cadence's database, which `/cad-backlog` and `/cad-next` read too. |
| `/cad-backlog [add <line>\|<item> to top\|<item> to <place>\|<item> before <item>\|<item> after <item>\|drop <item>\|edit <item> [<what should change>]]` | Shows the backlog in order. In the terminal it opens a full window, where you read, move and drop items from the keyboard, and elsewhere it prints the list. With an argument it adds, moves, drops or changes one item. `--story`, `--bug` or `--spike` and `--epic <number>` go before the text of `add` and `edit`. It asks for what's missing, before it drops an item and before it saves text Claude wrote. It uses the same database as `/cad-agile` and `/cad-next`. |
| `/cad-next [<item>\|epic <number>]` | Shows what you can start: the backlog in your order with what's ready marked, and the open epics with no stories yet. In the terminal it opens the backlog's window, where `c` starts the selected line, and elsewhere it prints the list. For an item that isn't ready, or an epic with no stories, Claude drafts the stories, and only the ones you say yes to are saved. Picking a bug asks first, once, whether it goes in this release or in a patch release. The first bug for a patch asks what the patch branch should be called, and the next ones go onto it until it's released. The first pick from an epic asks which branch its work goes on, and Cadence switches to it before Claude reads the code, unless it's a bug that goes in a patch. When a ready story or bug needs a new class or changes what one does, you see the design in a window first and say whether it's how you'd do it. Then it's planned, you rule on the plan's choices (for a rare case that puts no work and no security at risk, the planner's pick counts), and it's built on a branch of its own, reviewed, checked and merged into the epic's branch, or into the patch branch for a bug in a patch. Plain `/cad-next` carries on with the one item that's started. For a spike, Claude shows what it'll try and you say yes, no or what should be different. After a yes it finds out, the answer is saved with the item and the item is closed, and `/cad-next <item>` shows it again. |
| `/cad-release [<version>]` | Releases the branch you're on, under a version it asks for when you don't type one. On a patch branch the finished bugs that go in that patch, and on an epic's branch the finished items of its epics without the spikes and the bugs that go in a patch, go into main as one merge commit, tagged with the list of them, and both are pushed. Nothing ships twice. Where main only takes a request, it opens one on GitHub, waits for the required checks, merges it and pushes the tag. Through a request it works on GitHub only for now. It follows the release job in a panel, and after a failed check Claude offers to fix it. Run it again after a stop and it goes on from there. After a patch it asks whether to bring the patch into the working branch. |
| `/cad-task <desc> [--plan]` | One small piece of work now, committed and checked. `--plan` writes a plan first, for work with several steps. On an agile project it is for urgent fixes: it branches off main, merges into main, and is pulled into the open release's branch. When both changed the same lines, it lists the files and offers an agent or leaves them to you. Work that isn't urgent goes to `/cad-backlog add`. Pushes nothing. |

## Review & quality gates
These run on demand; the automatic reviews are under Capabilities.

| Command | What it does |
|---|---|
| `/cad-plan-review <path>` | Reviews a plan before any code, for one written by hand, imported or just edited. Does nothing while `review.triggers.plan.gate` is `off`. |
| `/cad-decision-review [path]` | Tries to prove one decision wrong, an `S-NN` line or a line under Key decisions, and checks each objection against the code, and against Context7 when its tools are there. |
| `/cad-minimalism-review [path\|directory]` | Lists code that works and doesn't need to exist, the biggest saving first: rebuilt standard library, abstractions with one user, options nobody sets. Changes nothing. |
| `/cad-debug <symptom> [--diagnose] \| list \| status <slug> \| continue <slug>` | Finds a bug's cause before changing anything, and keeps what it learned in a file that survives `/clear`. `--diagnose` stops at the cause. An approved fix is committed. When it is stuck it can offer a second model's ideas, when `review.consult.enabled` is on. |
| `/cad-docs-verify [path or glob]` | Checks what the docs say about paths, commands, names and settings against the code. With no path it takes the README, the other user pages and `docs/`. Reports and changes nothing. |

## Lifecycle & git
| Command | What it does |
|---|---|
| `/cad-land [base branch]` | Publishes finished work, apart from releases, which `/cad-release` publishes itself. It shows the branch's state and the issues its commits name (`git.issue_check: false` turns that off), then asks how to publish, with nothing recommended: push, open a request, tag, or leave it local. With `git.auto_close` on in both config files it opens the request, merges it and cleans up by itself, and asks once, before a tag is pushed. It reviews nothing. |

## Support
| Command | What it does |
|---|---|
| `/cad-config [--walk \| --review [redetect] \| --surfaces \| --testing \| --roles [--global] \| <key>=<value> ... \| a sentence]` | Shows and changes the settings. The menu is off by default, and `/cad-config workflow.config_menu=true` turns it on. With it on, no argument opens six groups with counts, and a sentence (`make reviews cheaper`) finds the matching settings and saves after a yes. With it off, no argument opens the walk. `--walk` goes through every setting. `--review` sets up outside review models, and `redetect` looks for newer ones. `--surfaces` picks the risky areas. `--testing` accepts or reopens the testing policy. `--roles` sets a model and effort for each role, for this project or with `--global` for every one. |
| `/cad-help [command]` | This reference (a command name shows just that entry). |
| `/cad-why <path>[:<line>]` | Why is this code like this: the commits behind one file or line, with the story, task, decision and review each belongs to. Read-only. |

## Capabilities (not standalone skills)
- **Automatic reviews** - references/review-triggers.md. Cadence reviews a plan, a diff and
  any change that touches a risky area, as `review.triggers` says. Claude does it by
  default, and `/cad-config --review` adds OpenAI, Gemini, DeepSeek or DeepInfra.
- **Asking a second model** - references/consult.md. `/cad-debug` and a build can offer it
  when they are stuck, once `review.consult.enabled` is on.

## Help and bug reports
Questions: #tools-help on the Foundation Discord, https://jcrenshaw.dev/discord.
Bugs: https://github.com/crenshawdev/cadence/issues.
