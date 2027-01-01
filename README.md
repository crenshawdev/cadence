![Cadence](https://raw.githubusercontent.com/crenshawdev/foundation/main/assets/cadence/cadence-banner.png)

[![Test](https://github.com/crenshawdev/cadence/actions/workflows/test.yml/badge.svg)](https://github.com/crenshawdev/cadence/actions/workflows/test.yml)
[![Latest release](https://img.shields.io/github/v/release/crenshawdev/cadence?label=release)](https://github.com/crenshawdev/cadence/releases/latest)
[![License: MIT](https://img.shields.io/github/license/crenshawdev/cadence)](LICENSE)

**Appearance is cheap. Verification is the work.**

Cadence is a Claude Code plugin for software you'll keep running after the session ends. The model writes the code. Cadence handles the process around it: what comes next, what can be built now, and what has to pass before a story is done.

Getting an agent to write code is usually the easy part. Keeping it working toward the thing you actually asked for takes more attention. Decisions get lost between sessions. A small change grows an abstraction nobody needed. The tests pass, but you still have to work out what they established.

Much of that comes from leaving the process to the model. Left to itself, it picks the next step from whatever is still in the conversation and can call the work finished because it looks finished. Cadence moves those calls into scripts that read the project's records. Requirements, decisions, plans and results stay in your repository under `.planning/`, so after a `/clear` a new session picks up where the last one stopped.

You decide what you're building and the constraints it needs to respect. Cadence carries those decisions through the work.

## What Cadence handles

| Question | How it's settled |
|---|---|
| What comes next? | `/cadence:cad-next` shows what you can start, with code marking what's ready, and you pick. |
| What can be built now? | The stories that build on nothing unfinished. Cadence builds them one at a time, each on a branch of its own. |
| When is a story done? | When another agent has checked every acceptance line against the commits that were built, what was wrong has had its round of fixes, and the test suite has run again after them. The script that records that result is the only way a story gets marked done. |
| What if it fails? | What's wrong gets one round of fixes, and then the test suite runs again. There's one check, so nobody reviews the fixes, and the report says which acceptance lines were fixed after it. When tests still fail, you're asked what to do about them. |
| What has to be reviewed? | Every plan, and everything built, once. Fixes after that review aren't reviewed again. Nothing turns the review off. |

Some of this still rests on a model's judgment. An agent writes the code, and another one rules on each acceptance line. Scripts control what happens with the answer, and they can't prove the answer is right. [Controls and limits](https://crenshawdev.github.io/cadence/how-it-works/controls.html) says which rules are code and which are instructions.

Cadence also does something a single session can't do well by itself:

- **Another model can check the work.** Claude reviews in a fresh context by default. OpenAI, Gemini, DeepSeek and DeepInfra models review too, on your own key, once you pick them in the questions a project is asked at its start.

## Install

You'll need Claude Code with plugin support, Node.js and Git. To publish a release of a project on GitHub you also need `gh`, installed and signed in. Cadence's own scripts have no runtime package dependencies.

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

The first run asks the setup questions, then adds an epic from your answers. `/cadence:cad-backlog add` and a line puts work in it. Both commands save in Cadence's database, and `/cadence:cad-next` reads it too: it shows what you can start, gets what you pick refined and builds it.

## The agile path

| Step | Command | What you decide |
|---|---|---|
| Add an epic | `/cadence:cad-agile` | What it should achieve, whether it needs a review date, and whether it's part of an initiative. |
| Fill and order the backlog | `/cadence:cad-backlog` | What's in it and what comes first. You add, move, drop and change items, in a full window or with one line. |
| Pick what's next and refine it | `/cadence:cad-next` | What to start, whether a bug goes in this release or in a patch release, which branch its epic's work goes on or what a new patch branch is called, and whether each drafted story is right. |
| Answer a spike | `/cadence:cad-next` | Whether Claude should try what it says it will, or what should be different. |
| Plan and build it | `/cadence:cad-next` | Whether the design is how you'd do it, and the choices the plan leaves open, before anything is built. For a rare case that puts no work and no security at risk, the planner's pick counts. |
| Review, check and merge it | `/cadence:cad-next` | What to do about tests that still fail after the fixes. |
| Cut a release | `/cadence:cad-release` | When, which version, and after a patch release whether to bring it into the working branch. |

Each item is built on a branch of its own and merged into its epic's branch when it's finished, or into the patch branch for a bug that goes in a patch release. A spike is a question on the backlog and builds nothing: Claude finds out, the answer is saved with the item and the item is closed. `/cadence:cad-release` releases the branch you're on and publishes it by itself: the finished items go into main under a version, with a tag, and on to the remote. Where main only takes a request it opens and merges one, which works on GitHub only for now. Any other push is your own.

Cadence 7 starts fresh. It doesn't bring over a project that was planned in phases or made by Cadence 4.5.0 to 4.7.0.

## Foundation

Cadence is one of the Claude Code plugins in Foundation, the marketplace you installed it from. Each lives in its own repository, and each installs the same way: `/plugin install <name>@foundation`.

| | Plugin | What it does |
|---|---|---|
| [![Cadence](https://raw.githubusercontent.com/crenshawdev/foundation/main/assets/cadence/cadence-avatar-128.png)](https://github.com/crenshawdev/cadence) | [cadence](https://github.com/crenshawdev/cadence) | Handles the process around the model's code: what comes next, what can be built now, and what has to pass before it's done. |
| [![burnrate](https://raw.githubusercontent.com/crenshawdev/foundation/main/assets/burnrate/burnrate-avatar-128.png)](https://github.com/crenshawdev/burnrate) | [burnrate](https://github.com/crenshawdev/burnrate) | Builds a local, self-contained dashboard of your own Claude Code token usage from your transcripts, and answers quick usage questions in chat. |
| [![Headroom](https://raw.githubusercontent.com/crenshawdev/foundation/main/assets/headroom/headroom-avatar-128.png)](https://github.com/crenshawdev/headroom) | [headroom](https://github.com/crenshawdev/headroom) | Reminds you to `/clear` when your session's context fills past a point you choose. Cadence 7 reminds you and clears by itself, so it switches Headroom off when both are installed. Headroom is for the older versions of Cadence. |
| [![Seldon](https://raw.githubusercontent.com/crenshawdev/foundation/main/assets/seldon/seldon-avatar-128.png)](https://github.com/crenshawdev/seldon) | [seldon](https://github.com/crenshawdev/seldon) | Does the design work before Cadence builds. It interviews you, then writes a brief, a PRD, an architecture spine and a set of epics. |

## Documentation

[Read the Cadence guide](https://crenshawdev.github.io/cadence/), or [browse the Markdown on GitHub](https://github.com/crenshawdev/cadence-docs/blob/main/guide/SUMMARY.md).

| Start here | What you'll find |
|---|---|
| [Getting started](https://crenshawdev.github.io/cadence/getting-started/install.html) · [The agile path](https://crenshawdev.github.io/cadence/agile/start.html) | Installation and your first sprint. |
| [Commands](https://crenshawdev.github.io/cadence/reference/commands.html) | The full command reference. |
| [Configuration](https://crenshawdev.github.io/cadence/configuration/index.html) | Every setting: its default, what it takes, and whether you can set it for one project or for all of them. Use `/cadence:cad-config` to change them. |
| [Permissions and data](https://crenshawdev.github.io/cadence/reference/permissions.html) | Provider calls, credentials, local records, shell permissions and publishing. |
| [How it works](https://crenshawdev.github.io/cadence/how-it-works/roles.html) · [Controls and limits](https://crenshawdev.github.io/cadence/how-it-works/controls.html) | What the roles do and how the controls work. |
| [Cost](https://crenshawdev.github.io/cadence/how-it-works/cost.html) | How to see where the spend went on your own runs. |

Cadence adds no telemetry. Its records stay in your repository and go wherever you push them. It runs inside Claude Code, so your session is still subject to the host's data handling. An outside reviewer is sent project material only once you've picked it in the questions a project is asked at its start. [Permissions and data](https://crenshawdev.github.io/cadence/reference/permissions.html) lists exactly what it's sent.

## Help

Questions go in **#tools-help** on the [Foundation Discord](https://jcrenshaw.dev/discord), under the Cadence tag. Bugs go to [GitHub issues](https://github.com/crenshawdev/cadence/issues). See [Contributing](./.github/CONTRIBUTING.md) before proposing a change.

Cadence is maintained by John Crenshaw and distributed under the [MIT License](./LICENSE).

## Supporting Cadence

Cadence is free under the MIT License. If it's useful to you and you'd like to support the work, you can do that through [GitHub Sponsors](https://github.com/sponsors/crenshawdev) or [Ko-fi](https://ko-fi.com/jcrenshawdev).
