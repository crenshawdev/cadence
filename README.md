![Cadence](https://raw.githubusercontent.com/crenshawdev/foundation/main/assets/cadence/cadence-banner.png)

[![Test](https://github.com/crenshawdev/cadence/actions/workflows/test.yml/badge.svg)](https://github.com/crenshawdev/cadence/actions/workflows/test.yml)
[![Latest release](https://img.shields.io/github/v/release/crenshawdev/cadence?label=release)](https://github.com/crenshawdev/cadence/releases/latest)
[![License: MIT](https://img.shields.io/github/license/crenshawdev/cadence)](LICENSE)

**Appearance is cheap. Verification is the work.**

Cadence is a Claude Code plugin that brings engineering practices to software you'll keep running after the session ends. It works from a written spec, plans before it writes code, commits once per task, has a subagent review the work in a fresh context, and verifies the result against acceptance checks set before the build.

Getting an agent to write code is usually the easy part. Keeping it working toward the thing you actually asked for takes more attention. Decisions get lost between sessions. A small change grows an abstraction nobody needed. The tests pass, but you still have to work out what they established.

Cadence gives that work a structure. Requirements, decisions, plans and results stay in your repository under `.planning/`, so they survive a `/clear`. Reviews run in a fresh context, apart from the work they check. A new session reads where the project stands and picks up from there, so you can clear between steps and keep context rot out of long work.

You decide what you're building and the constraints it needs to respect. Cadence carries those decisions through the work.

## Install

You'll need Claude Code with plugin support, Node.js, Git, and a signed-in forge CLI: `gh`, `glab` or `tea`. Testing-policy enforcement currently requires GitHub Actions. Cadence's own scripts have no runtime package dependencies.

```text
/plugin marketplace add https://github.com/crenshawdev/foundation.git
/plugin install cadence@foundation
```

Update with `/plugin update cadence@foundation`.

## Usage

In a new or existing repository:

```text
/cadence:cad-agile
```

That starts the agile path. In a folder with no `.planning/`, or one that holds none of the old path's files, it marks the project as on the agile path. In a project the old path started, it lists what it will move, asks, and moves those files into `.planning/_archive-old-path/`. It then adds an epic, from a Seldon design with `--brief <design folder>` or from its own questions, and the first run asks the setup questions once. It adds an epic while other work is open, and refuses a design already added.

A project on the old path, started with `/cadence:cad-new-project` or `/cadence:cad-adopt` and worked a phase at a time, keeps working as it did until you run `/cadence:cad-agile` on it, and the [guide](https://crenshawdev.github.io/cadence/) covers it.

## The agile path

`/cadence:cad-agile` starts it. On a project the old path started, it moves the old path's files into `.planning/_archive-old-path/` with their names and layout unchanged: `PROJECT.md`, `REQUIREMENTS.md`, `ROADMAP.md`, `STATE.md`, `phases/`, `CAPTURE.md`, `ARCHIVE.md`, `tasks/`, `spikes/`, `debug/`, `research/`, the old path's review files, logs and archives, and what it keeps in `records/`. It leaves `config.json`, `records/codemap`, `seldon/` and any file Cadence didn't write where they are. It copies the open work as well as archiving it: open captures become backlog items, the open requirements and the highest number of each prefix go to the agile path's requirements file, and the project file and the two ledgers of what was declined and filed are copied. It lists what it archives, what it leaves and what it copies, asks before it moves anything, and commits the move.

The switch waits until the old release has landed: no cycle open, no deferred finding waiting for a ruling and no carried risk rulings, with `/cadence:cad-land` as the way to clear the last two. Close a cycle with `/cadence:cad-milestone`, then run it again. A run cut short partway is finished by the next one.

Once a project is on the agile path, the old path's commands refuse it, and only `/cadence:cad-why` reads the archive. A project the agile path of Cadence 4.5.0 to 4.7.0 made is refused by every other command too, until it's converted: `/cadence:cad-agile` offers to convert it, and on a yes converts it once and commits the result. Converting makes the open release one epic, turns each unfinished story, and each unfinished epic not yet cut into stories, into a backlog item, and archives finished work inside `.planning/agile/`.

`/cadence:cad-next` takes the next step once setup is answered. When refinement is next, it runs on the release branch, which the first run makes from the main branch, and cuts the top of the backlog into stories, each with its acceptance lines and size, asks you to approve the sizes, moves them to ready and commits. When sprint planning is next, it lists the ready stories from the top of the backlog with their sizes, marks the set it suggests and why, and your pick becomes a planned sprint. When a build is next, it builds the next wave of the sprint's stories on the sprint's branch, each planned just before it's built and done only when its acceptance lines pass, and one run builds one wave. A run that plans a story ends before building it, and the next run builds it. When the review is next, it shows what the sprint delivered and asks whether you accept it: an accepted sprint lands on the release branch, and when something isn't right you choose between sending it back and fixing it inside the sprint. When the retrospective is next, it runs on the release branch once the review has finished: it shows the sprint's evidence, drafts what went well, what could be better and what to change next for you to approve, puts each change in the backlog, makes a lesson a standing rule only once it has happened in two sprints and shows in a commit, and closes the sprint.

`/cadence:cad-backlog` shows the backlog in order. It moves one entry a call, to the top, to a position, or before or after another entry, drops an item, or changes an item's done-when lines, and only Cadence writes the backlog file.

`/cadence:cad-release` cuts a release when you decide to. It ships everything accepted since the last release under the version its release branch was named for, and shows the stories by epic and which requirements ship and which are still open without stopping for the open ones. It writes the notes from the stories, commits them on the release branch, merges the release branch into main as one merge commit naming the version, and tags that commit with the notes as the tag's message. Then it deletes the release branch here and on its remote, so the next `/cadence:cad-next` asks for the next version and makes a new branch. Unfinished epics stay open and nothing is closed. The remote branch's delete is its only push, and `/cadence:cad-land` pushes main and the tag. A run stopped partway is finished by the next one.

On an agile project `/cadence:cad-task` is the urgent-fix flow: it branches off main, merges into main, then pulls main into the release branch, and pushes nothing. When the two collide it lists the conflicted files and offers an agent or you to fix them. Work that isn't urgent goes to `/cadence:cad-capture`.

### Testing policy

An agent can find a reason to write another test almost indefinitely. Cadence's testing policy, opt-in per repository, sets the scope before implementation: reuse existing tests that cover the behavior, add the fewest checks that prove the rest, and stop when the agreed behavior is covered and the required checks pass in GitHub Actions. Going past that needs a demonstrated defect, an uncovered acceptance requirement or a measured coverage shortfall. The [testing chapter](https://crenshawdev.github.io/cadence/testing/policy.html) has the rules, thresholds and supported tools.

The record stays with the project, so you can end a session without making the next one reconstruct your decisions from chat.

## Foundation

Cadence is one of the Claude Code plugins in Foundation, the marketplace you installed it from. Each lives in its own repository, and each installs the same way: `/plugin install <name>@foundation`.

| | Plugin | What it does |
|---|---|---|
| [![Cadence](https://raw.githubusercontent.com/crenshawdev/foundation/main/assets/cadence/cadence-avatar-128.png)](https://github.com/crenshawdev/cadence) | [cadence](https://github.com/crenshawdev/cadence) | Brings engineering practices to software you'll keep running after the session ends. |
| [![burnrate](https://raw.githubusercontent.com/crenshawdev/foundation/main/assets/burnrate/burnrate-avatar-128.png)](https://github.com/crenshawdev/burnrate) | [burnrate](https://github.com/crenshawdev/burnrate) | Builds a local, self-contained dashboard of your own Claude Code token usage from your transcripts, and answers quick usage questions in chat. |
| [![Headroom](https://raw.githubusercontent.com/crenshawdev/foundation/main/assets/headroom/headroom-avatar-128.png)](https://github.com/crenshawdev/headroom) | [headroom](https://github.com/crenshawdev/headroom) | Reminds you to `/clear` with a toast when your session's context fills past a point you choose, then again each step after. |
| [![Seldon](https://raw.githubusercontent.com/crenshawdev/foundation/main/assets/seldon/seldon-avatar-128.png)](https://github.com/crenshawdev/seldon) | [seldon](https://github.com/crenshawdev/seldon) | Does the design work before Cadence builds. It interviews you, then writes a brief, a PRD, an architecture spine and a set of epics. |

## Documentation

[Read the Cadence guide](https://crenshawdev.github.io/cadence/), or [browse the Markdown on GitHub](https://github.com/crenshawdev/cadence-docs/blob/main/guide/SUMMARY.md).

| Start here | What you'll find |
|---|---|
| [Getting started](https://crenshawdev.github.io/cadence/getting-started/install.html) · [Working with Cadence](https://crenshawdev.github.io/cadence/working/plan-execute.html) | Installation, the project cycle and your first phase. |
| [Commands](https://crenshawdev.github.io/cadence/reference/commands.html) | The full command reference; also available through `/cadence:cad-help`. |
| [Configuration](https://crenshawdev.github.io/cadence/configuration/index.html) | Options, defaults, types and configuration scopes. Use `/cadence:cad-config` to change them. |
| [Testing policy](https://crenshawdev.github.io/cadence/testing/policy.html) | Test scope, stopping rules, coverage and required CI jobs. |
| [Permissions and data](https://crenshawdev.github.io/cadence/reference/permissions.html) | Provider calls, credentials, local records, shell permissions and publishing. |
| [How it works](https://crenshawdev.github.io/cadence/how-it-works/roles.html) · [Controls and limits](https://crenshawdev.github.io/cadence/how-it-works/controls.html) | What the roles do and how the controls work. |
| [Cost](https://crenshawdev.github.io/cadence/how-it-works/cost.html) | Measured runs and where the spend goes. |

Cadence adds no telemetry. Its records stay in your repository and go wherever you push them. It also reads the host's run file for a workflow under the session directory, read-only, to price each agent and take the result: for a review workflow, for each `/cad-execute` or `/cad-next` wave, and for `/cad-map` after its typed yes. For a review workflow, the findings and rulings come from the run's journal beside that file, also read-only. The journal holds what each reviewer and checker returned, and it stays on your machine. It runs inside Claude Code, so your session is still subject to the host's data handling. Optional external reviewers receive project material only when enabled.

## Help and attribution

Questions go in **#tools-help** on the [Foundation Discord](https://jcrenshaw.dev/discord), under the Cadence tag. Bugs go to [GitHub issues](https://github.com/crenshawdev/cadence/issues). See [Contributing](./.github/CONTRIBUTING.md) before proposing a change.

Cadence is maintained by John Crenshaw and derives from [GSD](https://github.com/open-gsd/gsd-core) by Open GSD. It's distributed under the [MIT License](./LICENSE), with the original attribution retained in [NOTICE](./NOTICE.md). [Lineage](https://github.com/crenshawdev/cadence-docs/blob/main/LINEAGE.md) records where it came from.

## Supporting Cadence

Cadence is free under the MIT License. If it's useful to you and you'd like to support the work, you can do that through [GitHub Sponsors](https://github.com/sponsors/crenshawdev) or [Ko-fi](https://ko-fi.com/jcrenshawdev).
