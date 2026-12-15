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

The first run asks for the settings the project doesn't have yet, then adds an epic: a Seldon design with `--brief <design folder>`, or your own answers. After that, `/cadence:cad-next` takes the next step each time you run it.

## The agile path

| Step | Command | What you decide |
|---|---|---|
| Add an epic and its rough items | `/cadence:cad-agile` | What it should achieve, and what must be true when each item is done. |
| Order the backlog | `/cadence:cad-backlog` | What comes first. It also drops an item or changes its done-when lines. |
| Refine the top of it into stories | `/cadence:cad-next` | Whether the stories, their acceptance lines and their sizes are right. |
| Plan a sprint | `/cadence:cad-next` | Which ready stories go in. |
| Build it | `/cadence:cad-next` | Only what the plan couldn't settle. |
| Review the sprint | `/cadence:cad-next` | Whether you accept it, send it back or have it fixed. |
| Look back | `/cadence:cad-next` | What to change next. Each change joins the backlog. |
| Cut a release | `/cadence:cad-release` | When. |
| Publish it | `/cadence:cad-land` | How. |

Each story is planned just before it's built, on the sprint's own branch, and it's done only when another agent has seen its acceptance lines pass. A story that fails twice is held for you, and the others carry on. An accepted sprint is merged into the release's branch. `/cadence:cad-release` merges that into main and tags it with notes made from the stories. Nothing is pushed until `/cadence:cad-land`, apart from the release branch's delete on the remote.

Two commands work outside the sprint. `/cadence:cad-task` is for an urgent fix: it branches off main, merges into main and is pulled into the open release. It pushes nothing. `/cadence:cad-capture` puts anything that can wait at the bottom of the backlog.

If your project was planned in phases, or made by Cadence 4.5.0 to 4.7.0, `/cadence:cad-agile` brings it over. It shows what it will move and asks first, archives the old files, and turns the unfinished work into backlog items.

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
| [Getting started](https://crenshawdev.github.io/cadence/getting-started/install.html) · [The agile path](https://crenshawdev.github.io/cadence/agile/start.html) | Installation and your first sprint. |
| [Commands](https://crenshawdev.github.io/cadence/reference/commands.html) | The full command reference; also available through `/cadence:cad-help`. |
| [Configuration](https://crenshawdev.github.io/cadence/configuration/index.html) | Options, defaults, types and configuration scopes. Use `/cadence:cad-config` to change them. |
| [Testing policy](https://crenshawdev.github.io/cadence/testing/policy.html) | Test scope, stopping rules, coverage and required CI jobs. |
| [Permissions and data](https://crenshawdev.github.io/cadence/reference/permissions.html) | Provider calls, credentials, local records, shell permissions and publishing. |
| [How it works](https://crenshawdev.github.io/cadence/how-it-works/roles.html) · [Controls and limits](https://crenshawdev.github.io/cadence/how-it-works/controls.html) | What the roles do and how the controls work. |
| [Cost](https://crenshawdev.github.io/cadence/how-it-works/cost.html) | How to see where the spend went on your own runs. |

Cadence adds no telemetry. Its records stay in your repository and go wherever you push them. When a review runs as a workflow, Cadence also reads that run's file and journal from Claude Code's session folder to collect the findings, and changes neither. It runs inside Claude Code, so your session is still subject to the host's data handling. An outside reviewer is sent project material only when your own configuration turns it on. [Permissions and data](https://crenshawdev.github.io/cadence/reference/permissions.html) lists exactly what it's sent.

## Help

Questions go in **#tools-help** on the [Foundation Discord](https://jcrenshaw.dev/discord), under the Cadence tag. Bugs go to [GitHub issues](https://github.com/crenshawdev/cadence/issues). See [Contributing](./.github/CONTRIBUTING.md) before proposing a change.

Cadence is maintained by John Crenshaw and distributed under the [MIT License](./LICENSE).

## Supporting Cadence

Cadence is free under the MIT License. If it's useful to you and you'd like to support the work, you can do that through [GitHub Sponsors](https://github.com/sponsors/crenshawdev) or [Ko-fi](https://ko-fi.com/jcrenshawdev).
