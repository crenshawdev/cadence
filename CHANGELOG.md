# Changelog

All notable changes to Cadence are recorded here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and Cadence follows
[Semantic Versioning](https://semver.org/spec/v2.0.0.html).
Releases 1.0.0 through 3.0.0 are in [docs/history/CHANGELOG-v1-v2.md](https://github.com/crenshawdev/cadence-docs/blob/main/history/CHANGELOG-v1-v2.md).
Releases 3.1.0 through 3.11.1 are in [docs/history/CHANGELOG-v3.md](https://github.com/crenshawdev/cadence-docs/blob/main/history/CHANGELOG-v3.md).

## [Unreleased]

### Added

- **Cadence's repository now holds the source of the storage program.** It is a Rust program in `storage/` that saves
  and reads epics, backlog items, stories, sprints, retrospectives, the backlog's order, the standing rules, the
  requirements, the project note, releases, landings, reviews, the answers to findings, risk checks, the snapshots of a
  build and the notes of tasks, spikes and debugging in one SQLite database. Each release now carries a zip of the
  plugin with the program built for Linux (x86_64 and arm64), Mac (Intel and Apple silicon) and Windows (x86_64), and
  `cadence-core/bin/storage.mjs` starts the copy that fits the machine, so nothing is compiled or downloaded on the
  user's machine. A release isn't published when one of the five copies fails to build or start. Nothing in Cadence uses
  the program yet.
- **The storage program knows a project by its main folder.** A command run in a git worktree uses the main checkout's
  records, so side-by-side builds share one set of them, and a folder it doesn't know is never matched by name, history
  or remote. When a folder isn't known and a known project's folder is gone, it refuses with the question whether this
  is the same project, naming the old folder, and reads and saves nothing until you answer with `project same <old
  folder>` (the records come along with the same IDs) or `project new` (an empty project of its own).
- **The storage program has one save and one read for every type of record.** Each type is described once, and the save
  and the read work from that description. An update sends only the fields that changed, and a record that isn't saved
  yet has to be whole. One error names everything missing, extra or wrong in a request, and nothing is saved. The
  backlog's order holds items and stories together and is changed by moves (an item or a story to the top, the bottom
  or out, or before or after another), made to the order as it stands, so a record another session added meanwhile stays
  in it. `read` takes the types and IDs it is asked for on stdin and answers in the shape the save takes.
- **The storage program saves stories, sprints and retrospectives, and keeps what happened to a story.** They are saved
  in the shape Cadence's files hold today and read back the same. Past checks, tries at a build and acceptance lines are
  kept, and `read` with `"history": true` gives them beside the record. A changed acceptance line becomes the next
  version and the old one stays, a check is kept whole with its time and the versions of the lines it judged, and a story
  sent back and built again has both tries. A story that builds on one that isn't saved, one that two sprints which
  aren't closed both list, and a status word that isn't allowed are each refused, and nothing from that request is saved.
  A new story goes to the bottom of the backlog's order, as a new item does.
- **The storage program saves the rest of a project's planning documents.** The standing rules, the requirements, the
  project note, releases, landings with the test output of each try, and the notes of tasks, spikes and debugging are
  saved in the shape Cadence's files hold today and read back the same. A note is a name and its files, so a task's plan,
  record and reports come back together, and a release is known by its version. A landing that was dropped and tried
  again keeps both tries: reading it gives the new one, and `"history": true` gives every try with its own output. A
  landing for a sprint that isn't saved, a release naming a story that isn't saved and a rule for a sprint that isn't
  saved are each refused, and nothing from that request is saved.
- **The storage program saves reviews, the answers to findings, risk checks and the snapshots of a build.** They are saved
  in the shape Cadence's files hold today and read back the same, so it now holds every type of record a project has. A
  review keeps its findings, the ruling on each and its write-up, and a second review and a second risk check of the
  same build are kept beside the first ones. A risk check is never changed once it is saved, and neither are the findings
  and rulings of a review that passed, was fixed or was overridden. Each try at a build keeps its own snapshot, and
  `"history": true` gives all of them with the number of each try. A risk check that belongs to no sprint, build or task,
  a finding with a severity that isn't allowed and a snapshot of a try the story hasn't reached are each refused, and
  nothing from that request is saved.
- **The storage program's database can be in another folder.** One setting in your own settings file, `database.folder`,
  names it, and it can be on another drive. The program stops and says so when that folder isn't there, and never starts
  an empty database somewhere else. A project's settings can't set it. Moving an existing database is up to you: close
  your other Claude Code sessions, move `cadence.db` and any file beside it whose name starts with `cadence.db`, then change the setting.

### Changed

- **`/cad-next` goes from the top of the backlog.** When no ready story above the first item that isn't split into
  stories can be planned, the next step is refining that item, and sprint planning lists only the ready stories above
  it. A ready story further down can still be picked by its ID.
- **A plan is saved only for a story in an open sprint.** Sending a plan for a story that isn't in a sprint, or whose
  only sprint is closed, is refused, and the refusal says to put the story in a sprint first. That holds for `story
  edit`, `story add`, `backlog cut` and `story split`; the same calls without a plan are saved as before.
- **Cadence no longer commits planning records from refinement to the end of a sprint's review and retrospective, and
  in capture, backlog, spike and task runs.** It reads them only as saved, never from a commit or from another branch,
  so a sprint is accepted or sent back, and its next step named, from the records as they stand. The code of a sprint
  is still committed, merged and picked as before.

## [6.0.2] - 2026-12-18

### Fixed

- **A credential no longer reaches the outside AI reviewer on a removed diff line, in a flag, or under an unusual key.**
  Text sent to the reviewer now loses the value on a removed line such as `-password: v`, in a `--password=` or
  `--token=` flag, and under npm's `_authToken`, `_password` and `_auth` keys in `.npmrc`. A YAML block under a dotted,
  hyphenated, camelCase or quoted credential key, such as `tls.key`, `private-key`, `privateKey` or `"private_key"`,
  loses its block too. Words that only look like credentials, such as `monkey=1` and `git --no-verify`, still cross
  unchanged.
- **A redo journal that arrived with a commit can no longer overwrite local planning records.** The journal a locked
  agile write leaves while it runs now lives in the working tree's git folder, where no commit can put one. A
  `pending.json` in `.planning/agile` is refused with a hint naming it and is never replayed, so one an older Cadence
  left behind has to be looked at and removed. A journal writes only Cadence's own record files, never a `.git` folder,
  and a landing never carries a `.git` path.

## [6.0.1] - 2026-12-16

### Added

- **The Discord link in the welcome message.** The message after an install or update now says where to ask for help.
- **`git.release_files`, off by default.** Turn it on for a project and `/cad-release` sets the version in
  `.claude-plugin/plugin.json` and `package.json`, whichever exist, and dates the changelog's Unreleased section. An
  empty Unreleased section, or an uncommitted change in one of those files, stops the release before anything is written.

### Changed

- **All your settings are in one file.** `~/.claude/cadence/config.json`, or the file `CADENCE_GLOBAL_CONFIG` names, holds
  them. Its top applies to every project, and a project that differs has its own section under `projects`, matched by
  the git remote's repo name (`github.com/octo/toolshed`) or by the folder path when there is no remote. `/cad-agile`
  setup no longer creates `.planning/config.json`, and `/cad-config` saves a project's setting in its section.
- **The first command in a project converts its old `.planning/config.json`.** The settings move into the project's
  section, a `config.json.bak` is kept beside the original, and the original is removed (git's record of it is left for
  you to commit, and everybody else on the project and your other machines should run a Cadence command first, since
  the section is only in your file). The answer names the settings it dropped because Cadence no longer uses them. A
  setting that needs a yes in both files, such as `git.auto_close`, is still off unless both said yes, and a file that
  comes back later from a pull isn't read, except that a `false` in it for `git.auto_close` or `git.guard_bypass` keeps
  that setting off in that checkout, and the warning names what differs. A file there that can't be read or parsed keeps
  both off, and the warning says to repair or delete it. A project whose `.planning` is a symlink to
  another folder is left alone. A conversion that can't finish leaves your files as they were.
- **The testing policy lives only in `.github/cadence/coverage-policy.json`.** That is the file CI reads. No config file
  holds a copy any more, and `test-policy check` accepts a project whose policy is only there. An old file whose
  `testing` differs from a policy file already there isn't converted until `/cad-config --testing` settles the two.

### Removed

- **`review.triggers.risk_surface.gate`.** The risky code review always blocks, but `/cad-config` still offered this
  setting and said `off` would turn the review off. It never did. The setting is gone from the menu and the walk. A
  config that still holds it works as before with no warning, and `config.mjs set` refuses it.

### Fixed

- **Setting descriptions that no longer matched.** `workflow.plan_check`, `parallelization.enabled` and
  `git.guard_bypass` described how Cadence used to work. The config template also still held `review.mode`, which 6.0.0
  retired.
- **A release merged through a pull request on the host counts as released.** An annotated version tag on a commit that
  main holds, and that holds the release's commit, is now read as that release's tag. Before, the next `/cad-release`
  stopped on it.
- **The CI check waits for every run on the commit.** `test-policy ci-status` answers pending while another run of the
  same workflow still owes a required job. When a run is run again, only the new attempt counts, so an earlier pass
  can't let a merge go ahead.

## [6.0.0] - 2026-12-15

### Added

- **A welcome message after an install or update.** The first Claude Code session after either shows a banner and the
  text in `cadence-core/welcome.txt`: where to start, and what changed. It shows once and comes back only when a
  release changes that text. Claude never sees it, so it costs no tokens.
- **`/cad-land` publishes a release.** `/cad-release` merges and tags locally, and until now nothing sent the result to
  the remote: a push or a request from main was refused under a testing policy or `git.auto_close`. `/cad-land` sees a
  release that isn't published, pushes main or opens a request from a branch at the release commit, then asks about the
  tag.
- **Repositories inside the project get the same treatment.** Commits in a nested clone such as `tests/` or `docs/` are
  checked for risk, reviewed, shown in the sprint's review and explained by `/cad-why`. They aren't moved: when a sprint
  is accepted, sent back or released, the report names those commits, and they stay on the branch they were made on.

### Removed

- **The phase path.** Cadence runs only the agile path now. These commands are gone: `/cad-new-project`, `/cad-adopt`,
  `/cad-context`, `/cad-plan`, `/cad-execute`, `/cad-verify`, `/cad-progress`, `/cad-pause`, `/cad-undo`, `/cad-phase`,
  `/cad-milestone`, `/cad-audit`, `/cad-coverage` and `/cad-health`, along with `/cad-report` and `/cad-suggest`, which
  only printed that they were deprecated. The workflows, templates, scripts and the assumptions analyzer agent behind
  them went too. `/cad-plan-review` and `/cad-minimalism-review` take a path now, not a phase number.
- **`/cad-map` and the code map.** The phase planner was what read the map, so nothing was left to build it for. A map
  already in `.planning/records/codemap/` stays there, and you can delete it.
- **Verification publishing.** `/cad-verify` was the only caller of `git-publish.mjs verify-publish`, so that call, the
  question `/cad-config --testing` asked about it and the `publish_authorized` field of `test-policy check` are gone.
  Nothing reads `cadence.publishForVerification` in `.git/config` now.
- **The settings that went with them.** `granularity`, `workflow.research`, `workflow.skip_discuss`,
  `workflow.verifier`, `parallelization.min_plans_for_parallel`, `git.integration_branch`,
  `git.integration_branch_name`, `planning.max_capture_bullets`, `planning.code_map`, `review.triggers.phase_diff.*`,
  `roles.cad-assumptions-analyzer.*` and `roles.cad-mapper.*`. A config that still holds one works as before with no
  warning, and `config.mjs set` refuses it.
- **The `deferred` review gate.** A config that still has it is treated as `blocking`, with one warning, and
  `config.mjs set` refuses it. The stop in `/cad-land` for its queue went with it.
- **`review.mode`.** Each reviewer's findings are always checked one reviewer at a time. A config that still has the
  setting works, with no warning.
- **`git.release_branch_name`.** The open release's branch is now recorded in the repository's local Git config, as
  `cadence.releaseBranch`. The old place was `.planning/config.json`, and where that file is tracked, opening a release
  left an uncommitted edit that stopped the first accepted sprint from merging. A name already in the config file is
  still read.
- **`NOTICE.md`.** `LICENSE` names only Cadence now.

**Upgrading a project planned in phases.** Run `/cad-agile` in it. Until you do, the commands that work on its plans and
records stop and tell you to. It shows what it will move and asks first, then archives the phase files in
`.planning/_archive-old-path/` and puts the unfinished work in the backlog. It no longer waits for the open cycle to
close or its release to land: each unfinished phase becomes a backlog item with its success criteria as the done-when
lines, and review findings nobody ruled on become one item that names their files. `/cad-why` still reads the archived
history.

### Fixed

- **A fix is reviewed once more, and that review has to finish.** The count of earlier rounds always read zero for a
  story, so the limit of one never held. The round was also recorded when it started, and that alone cleared the gate,
  so a run cut off there left the fix unreviewed. The count is kept for each review now, and only a settled review
  clears it.
- **The agent contracts match the code they run against.** A review of the role contracts found rules that contradicted
  the workflows that dispatch them, or described steps Cadence no longer runs. The ones a run would hit:
  - The executor no longer stops on a lint error the task didn't cause.
  - A continuation no longer renames away the earlier task rows.
  - The executor reads `workflow.lint_command` through `config.mjs get`, never from the repo's own config.
  - The verifier copies a story's acceptance lines without their numbers, so the script accepts them.
  - The planner returns `## STORY TOO BIG`, which was `## PHASE TOO BIG`, and opens it with the reason.
  - The plan checker holds a plan to the story's acceptance lines, spine decisions and standing rules.
  - The reviewer has defined `high` and `medium` severities.
- **Tests that were already red before a plan reach you.** The executor's base-commit proof is gone: it couldn't run in
  a worktree, and the exported base had no installed dependencies. When the suite is still red after the repair round,
  the executor lists the tests it believes were already failing, and `/cad-next` asks whether to accept them as
  open items or fix them.
- **The `/cad-next` workflows match the scripts they call.** A review of the twelve agile workflow files found the same
  kind of drift. The ones a run would hit:
  - In a side-by-side wave where one story's risk run matched, its wave-mates no longer skip their diff review.
  - A release cut between a sprint's review and its retrospective no longer strands the retrospective, or a review
    still in progress: both ask for the next release's version and carry on.
  - A wave story that merged but stayed `in-progress` goes on to its gate and its check on the next run, instead of
    being built again.
  - Each story's risk status is read from its own row, so one unsettled wave-mate no longer holds every story.
  - A plan the checker folds or revises has its executor brief checked again, so a broken brief can't reach the
    build.
  - A held story can't be put in a sprint: `sprint ready --set` and `sprint add` refuse it with `held`.
  - Record names use 16-character shas, so a resumed run finds the review it already fired. A record written before
    this upgrade under a shorter name isn't found, so that one review fires again.
  - Refinement and sprint planning commit the whole `sprints/` folder, which takes in a closed sprint an earlier
    stopped run left uncommitted.
- **More places a sprint went wrong.**
  - When stories built side by side pass alone and the suite is red once they're merged, they go to a repair. They used
    to be marked done anyway.
  - After a merge conflict, the finished stories behind it are merged by the next run instead of being built again.
  - A planned sprint whose stories are all held goes on to its review. `/cad-next` used to answer "build" every time.
  - A release cut while a sprint is planned no longer blocks that sprint's build. It asks for the next version.
  - A sprint's review that was stopped and picked up again always goes through its diff review, so an open finding can't
    be accepted unseen. Sending a sprint back can't land a story while a serious finding in its files is open.
  - Done-when lines you edit on a sprint's branch survive the merge back into the release.
  - A requirement counts as shipped only when every story that names it has landed.
  - A project in a folder with a space in its name can be planned and built side by side.
- **Setup and settings.**
  - A project whose main branch is `master` can open a release.
  - Moving a phase project over no longer insists on a new epic. The unfinished work is in the backlog already, so you
    can stop there.
  - `/cad-config` saves the test command, the lint command and the key file where they count, in your own config. It
    used to write them to the project, where they're ignored, and report success.
  - Changing a testing setting rewrites `.github/cadence/coverage-policy.json` with it, so the two can't drift apart and
    stop a landing.
- **The everyday commands.**
  - `/cad-why` finds the story behind a commit. It only knew phases and tasks, so every story's commit came back
    unresolved.
  - `/cad-spike` can commit its record.
  - Two tasks, spikes or debug sessions with the same name no longer overwrite each other. The second gets a number.
  - `/cad-task` stops and asks when its checks still fail after a repair, before anything reaches main.
  - `/cad-land` checks that an open request has the right target and the right commit before it merges, stops when it
    can't update main instead of going on to tag and delete, and leaves the branch alone when `git.on_land_cleanup` is
    off.
  - Under a testing policy, `/cad-land` no longer merges unattended on GitLab or Forgejo, where Cadence can't read the
    job results. It opens the request and leaves the merge to you.
- **Outside reviewers.** A letter such as é split across two network chunks no longer arrives garbled, the reasoning
  effort is left out for models that reject it, and a second opinion goes only to a provider your own config turns on.

### Changed

- **A file a story didn't list is added without asking.** Saving a plan adds every file it names to the story. When the
  executor finds it needs another one, it adds that too and the report says why. It waits only when another story being
  built has the file.
- **A story that fails its check twice is held, and the rest go on.** Stories that don't build on it are still built,
  and it goes to the sprint's review, where you can split it or lift the hold.
- **A build that was cut off goes on by itself.** It asks only when a second try commits nothing new.
- **Outside reviewers stay on the automated path.** An advisory review by OpenAI or another provider used to hand every
  story back to the session, and with no Claude reviewer beside it the findings were never saved. It runs inside the
  workflow now, and the findings are in the story's records for the sprint's review.
- **`/cad-debug` commits its fix.** Once you approve a fix and it checks out, it's committed, and the review covers that
  commit. The old review took everything you had staged, unrelated work included.
- **Fewer questions.** Refinement asks once for the stories and their sizes together, and setup doesn't ask what it can
  already tell.
- **The one-at-a-time build and the story check take their prompts from scripts.** `sprint exec-prompt` writes the
  executor's prompt, the same one the side-by-side build uses, and `sprint wave-check --round 2` writes the check
  after a fix round, so the session no longer composes either by hand.
- **The prompts are rewritten and much shorter.** The skills, agents, workflows, references and templates went from
  980 KB in 5.1.2 to 318 KB, part of it from removing the phase path. Each rule is stated once, with its reason when
  the reason isn't obvious, and the long workflows are split so a run reads only the part it reaches. An accepted
  sprint's review used to load 48 KB of instructions and now loads 9.
- **The docs are rewritten to match.** Every page describes the agile path as it works now.

## [5.1.2] - 2026-12-14

### Fixed

- **Every release gets a branch of its own, and none is reused.** The release branch was one name, asked once at
  `/cad-agile` setup, and after a release `release forward` moved it up to the tag and kept the name, so the next
  release went out on a branch named for the last one. The branch is now `release/<version>`, the version `v` then the
  number. With no release open, refinement or sprint planning in `/cad-next` asks for the next version, and
  `release-branch --version` makes the branch from main and records it in `git.release_branch_name`. `/cad-release`
  asks for no version and ships under the branch's. Its last step, `release close`, replaces `release forward`: it
  deletes the branch on its remote and here, keeps one holding a commit the tag doesn't, and clears the name. A version
  that's already tagged is refused, so a released branch can't come back. Setup no longer asks for a release branch
  name. Tests: `agile-branches.test.mjs`, `agile-release.test.mjs`, `agile-release-git.test.mjs`,
  `agile-setup.test.mjs`.
- **Fixes work between releases.** `fix-branch` needed a release branch name though it only branches off main, so it
  refused while no release was open. It no longer does, `pull-in` with no release open merges nothing, and `/cad-task`
  pulls main into a release branch only when one is open. Tests: `agile-fix.test.mjs`.
- **Upgrading.** A `git.release_branch_name` that isn't `release/v<number>` is refused by `release-branch` with
  `release-branch-old-name`. Finish or drop what that branch holds, run
  `config.mjs unset --file .planning/config.json git.release_branch_name`, and the next `/cad-next` asks for the
  version.

## [5.1.1] - 2026-12-14

### Fixed

- **A plan its revision fixed goes on to the build.** On the agile path, `workflows/plan-wave.js` took only
  `## PLANNING COMPLETE` or `## PHASE TOO BIG` from a planner, but the planner contract has a planner in revision mode
  return `## REVISION COMPLETE`. So a revision or a warning fold that fixed the plan came back planner-unusable, and the
  story stopped there. It now takes `## REVISION COMPLETE` too. The old path's `workflows/plan-phase.js` doesn't read a
  revision's marker and wasn't affected. Tests: `agile-plan-run.test.mjs`.

## [5.1.0] - 2026-12-13

### Changed

- **`/cad-agile` asks whether a new epic's items go at the top or the bottom of the backlog.** They always went at the
  bottom, so work carried in a switch sat above the epic built from it. `epic intake --at top|bottom`; bottom when left
  out. Tests: `agile-intake.test.mjs`.
- **A todo carried in a switch is named by its first sentence.** The `(backlog)` tag comes off, a long name is cut at a
  word near 100 characters, and the whole text becomes the item's outcome. A capture the old `backlog.md` still holds is
  named the same way when the backlog takes it in. Existing backlogs are not rewritten. Tests:
  `agile-backlog.test.mjs`, `agile-switch.test.mjs`.
- **An item's done-when lines can be changed.** `agile.mjs backlog edit --id <item> --payload <file>` takes `done_when`
  and rewrites the item's lines and the copy in every open sprint file that holds them, in one write under the agile lock;
  a closed sprint keeps its copy. `/cad-backlog edit <item>` makes the call. Tests: `agile-backlog.test.mjs`,
  `arg-contract.test.mjs`.
- **A fix to an uncommitted record settles an adjudicated finding.** When "Fix it" changes a record git doesn't track,
  such as a story's plan with `planning.commit_docs` false, the finding is recorded with `fix_file` naming it and no commit
  is attempted. Tests: `reference-routers.test.mjs`.
- **Refinement's sizes ask carries the stories.** Each proposed story and its size is in the question itself, so the ask
  never goes out with nothing shown. An acceptance line that needs paid model runs (`claude -p`, a live eval) is named,
  with how many runs one check takes, before the ask. Tests: `agile-next.test.mjs`.
- **Refinement names the fields a cut story takes**: `delivers`, `acceptance`, `files`, `builds_on` and `size`.
  Tests: `agile-next.test.mjs`.
- **The planner and the plan reviewer are told how a story builds.** Their prompts say whether it builds in a worktree
  and what that forbids. A plan that sets `main_tree: true` builds in the main tree, as a story reaching a nested
  repository does. Tests: `agile-plan-run.test.mjs`, `agile-wave.test.mjs`.
- **Every phase is planned inside one workflow.** `/cad-plan` runs `planning.mjs plan-prep`, settles its asks, then
  launches `workflows/plan-phase.js`, where a haiku clerk runs `planning.mjs plan-step` between the planner, checker and
  reviewer, through the commit. Main gets the phase back only where it needs you; `plan.md` names where it resumes. A
  clean run drops from about 20 main calls to 4. Recall now searches the phase's name and goal. WARNINGs alone are
  folded by a planner run, not by main. Tests: `planning-plan-run.test.mjs`.
- **The planner runs its Verify commands and checks outside tools against their docs before it returns a plan.** In a
  measured planning run both plan-checker BLOCKERs, each costing a revise and a re-check, were the planner's own to catch:
  a Verify command that printed nothing and could never pass, and a permissions list built on how Claude Code behaved
  rather than how its current docs say it does. The planner contract now has the planner run each Verify command once on
  the current tree, where it must fail for the reason the task fixes, and fix one that prints nothing or fails for any
  other reason, skipping `human-verify` lines and commands that change state. Before a task relies on how an outside
  tool, library or service behaves, the planner checks that claim against its current docs. The five planner agents now
  list Context7's tools as `mcp__plugin_context7_context7__*` and `mcp__context7__*`, so either install is reachable, and
  a planner still launches without it. Tests: `rung-agent.test.mjs`.
- **Every agile story is planned inside one workflow, and main makes a handful of calls.** Planning a story used to have
  the main session make every hop itself: resolve the planner, dispatch it, write the plan, size it, check the brief,
  resolve the checker, dispatch it, revise, re-check, fire the review and mark the plan, each call re-sending the
  session's whole context. Now `/cad-next`'s build runs `agile.mjs sprint plan-prep`, which picks the stories this run
  plans, side by side or one at a time, composes each one's input and writes its planner prompt, then launches
  `workflows/plan-wave.js` and reads where each story stands with `sprint wave-state`, which now answers each story's
  `planned` flag and hold. Inside the workflow a haiku clerk runs the new `agile.mjs sprint plan-step` between the
  agents: `write` puts the plan file in the record, sizes it and checks the executor's brief; `check`, `recheck`,
  `revise` and `fold` resolve their agent and write its prompt file; `review` fires the plan review and marks the plan.
  A refused brief gets one revision, a checker BLOCKER one revision and a narrowed re-check, and WARNINGs alone are
  folded by the planner. A story comes back to main only for files to add, `PHASE TOO BIG` or a plan over the task
  ceiling, a BLOCKER still standing, a plan review gate other than `off` or an advisory Claude reviewer, or an empty or
  unusable return; `build-plan.md` names where main resumes each, and `sprint plan-prep --story --from write|review`
  sends a settled story back in. There is no switch to plan in the session instead, and planning needs the `Workflow`
  tool. Tests: `agile-plan-run.test.mjs`, `agile-build.test.mjs`, `agile-wave-run.test.mjs`, `agile-next.test.mjs`,
  `arg-contract.test.mjs`.
- **The planner writes a story's plan to a file, and the plan never passes through main.** The planner used to return
  the plan as text, the session retyped it into a JSON payload for `story edit`, and `story edit` answered with the whole
  record, plan included. Now the planner writes the plan to `<scratch>/<story>-plan.md` and returns only its marker, its
  task count and any `Files to add:` list. The new `agile.mjs story edit --plan-file <file>` reads the plan from that
  file, alone or beside `--payload`, and a revision edits the same file in place. `story edit` now answers
  `{ok, id, changed, planned}`: the fields whose values changed and the plan mark, never the record. Run `story show`
  for the record. `--payload` works as before. Tests: `agile-records.test.mjs`, `agile-build.test.mjs`,
  `agile-moves.test.mjs`, `arg-contract.test.mjs`.
- **A resumed story's advisory diff review doesn't run twice over the same commits.** An agile story's advisory `diff`
  findings file is now `REVIEW-diff-<short first>-<short last>.md`, named by its range like the blocking and adjudicated
  records, and the unfinished-story step skips the review when that file is there. It used to be `REVIEW-diff.md`, which
  said nothing about which commits it covered, so every resume fired the review again. The old phase path's names are
  unchanged. Tests: `agile-wave-run.test.mjs`, `agile-build.test.mjs`.
- **Your own uncommitted work no longer blocks a story's check.** Moving a story to in-progress records what's already
  changed or untracked outside `.planning/`; the verifier's new `agile.mjs story tree-check` blocks only on paths the build
  added or changed. That record lives under git's common folder (`cadence/<story>-tree.snapshot`), shared by worktrees and
  never committed, so local path names and content hashes stay out of history. Tests: `agile-tree-snapshot.test.mjs`.
- **A host worktree no longer blocks a story's check.** The verifier's untracked-file block and the landing's clean-checkout
  check leave out `.claude/worktrees/`, where the host keeps the worktree of a workflow agent Cadence ran, so a wave-mate's
  kept worktree stops a check no more. A verifier that returns `blocked:` is handed back with its own blocked line, not as a
  missing result file. Tests: `agile-wave-run.test.mjs`, `agile-result.test.mjs`.
- **A side-by-side wave builds through one workflow, and main makes a handful of
  calls.** `/cad-next`'s build used to launch `execute-wave` for the executors
  and then make every merge, range, risk run, status, move, review dispatch and
  check by hand, one call each, while the run's whole context rode along on
  every one. A wave of two or more planned stories now goes through the new
  step 4a: `agile.mjs sprint wave-prep` tests step 5a's conditions and makes the
  moves, briefs, resolves and prompts in one call, and the new
  `workflows/build-wave.js` runs the executors in worktrees, then
  `agile.mjs sprint wave-settle` (steps 5d and 5e: merges, ranges, the suite,
  risk runs, statuses, moves and each advisory `diff` reviewer's prompt) and
  `agile.mjs sprint wave-check` (step 10's verifier dispatch), each run by a
  clerk agent, and the existing `story result` call. A story off the routine
  path, an executor that didn't settle, a merge conflict, a risk match, a `diff`
  gate other than `advisory` or `off`, a refused status or move, or a failing or
  unusable check, comes back with a reason, and main goes on from the step
  build-wave.md step 5c's table names, so no gate runs any differently: a clean
  story whose wave-mate's risk run matched waits for that fire as `awaiting-fires`
  and gets its status in the same run. Main routes on `agile.mjs sprint
  wave-state`, each story's status read from its record, never on the clerk's
  relay, and the script names every prompt and result file itself, so a clerk
  answer naming another file or agent hands the story back as `relay-mismatch`.
  With
  `workflow.test_command` unset and a testing policy active, the wave runs no
  suite of its own and each verifier runs the project's suite at the merged
  HEAD. Steps 5b and 5c, the `execute-wave` launch and its notice, are gone from
  the agile build; `/cad-execute` keeps `execute-wave`. Tests:
  `agile-wave-run.test.mjs`, `arg-contract.test.mjs`.

- **The risk gate counts recorded commit ranges, not agent records.**
  `risk-check status` used to learn which plans and stories owed a risk check
  from each executor's `return` record in the run record. On the agile path it
  now counts the closed `range` entries of every `in-progress` or `review`
  story in the sprint, the clones' included, and a side-by-side wave checks
  each story over the range it recorded rather than its merge pair. On the old
  path the orchestrator records each plan's range, a plan stopped with "Stop
  here" included, with the new `planning.mjs plan-range --phase <N> --plan <k>
  --first <pre-plan HEAD> --last HEAD`, into
  `.planning/phases/<N>/records/ranges.json`, which is committed, and the gate
  counts every range written since the phase's last `uat_verdict` `complete`,
  so gap plans run after `SUMMARY.md` still owe theirs. A recorded range
  carries both ends, so a missing check can always be run again. Tests:
  `tests/risk-diff.test.mjs`, `tests/agile-build.test.mjs`, `tests/plan-key.test.mjs`,
  `tests/planning-adjudication.test.mjs`, `tests/phase-spelling.test.mjs`,
  `tests/arg-contract.test.mjs`.

### Removed

- **`workflow.inline_plan_threshold`, and planning in the main session.** The planner agent writes every plan. On the
  agile path a story at or under the threshold used to be planned by the session itself, and `/cad-plan --inline` did
  the same for a small phase. Both are gone. `/cad-plan --inline` prints that it is retired and plans with the agent.
  A config holding it at any value but the template's 3 warns on every read, and `set` of it is refused. Drop it from
  both layers:

  ```
  node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/config.mjs" unset workflow.inline_plan_threshold
  node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/config.mjs" unset --global workflow.inline_plan_threshold
  ```

  Tests: `retired-keys.test.mjs`, `config-layers.test.mjs`, `code-map-block.test.mjs`, `workflow-plans.test.mjs`.

- **Per-agent records and the reports built on them.** Cadence no longer
  writes a dispatch, return, checkpoint or escalation record for each agent, or
  the `routing/resolve` and `provider/request` events. Main makes no
  `trace close` call after an agent, `route.mjs resolve` takes no
  `--bracket-read`, `--bracket-plan` or `--no-record`, and `workflow-run` and
  `codemap write` read outcomes without billing, so `--payload-ref`,
  `--notice-tokens`, `--notice-turns`, `--notice-duration-ms` and `--plan-reads`
  are gone. The `SubagentStop` hook (`subagent-trace.mjs`) and the
  `PostToolUse` read hook (`read-trace.mjs`, `reads.jsonl`) are removed, along
  with `trace suggest`, `trace window`, `planning.mjs reads`,
  `executor-counts.mjs`, the retrospective's `Run record:` line and
  `/cad-progress --trace`. `/cad-milestone` no longer runs `/cad-suggest`.
  Only reports read these figures, and each close was a main-session turn on
  every dispatch. Claude Code's own session logs hold each agent's token use.
  `trace render` keeps the outcome records the gates read: risk checks, review
  settles, re-arm counts and the `phase_start` anchors. Tests:
  `tests/trace.test.mjs`, `tests/route.test.mjs`,
  `tests/planning-workflow-run.test.mjs`, `tests/codemap-write.test.mjs`,
  `tests/hook-events.test.mjs`, `tests/agile-retro.test.mjs`; the tests of the
  removed code are deleted with it.
- **`/cad-report` and `/cad-suggest` are deprecated.** Each prints one line
  saying Cadence no longer records per-agent cost, and does nothing else.
- **The six `workflow.max_dispatch_tokens.<role>` keys.** They were read only by
  `trace window`. A config that still holds one warns on every read, and `set`
  of one is refused. Drop them from both layers, for example:

  ```
  node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/config.mjs" unset workflow.max_dispatch_tokens.cad-executor
  node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/config.mjs" unset --global workflow.max_dispatch_tokens.cad-executor
  ```

  Tests: `tests/retired-keys.test.mjs`, `tests/config-layers.test.mjs`.

## [5.0.0] - 2026-12-11

### Added

- **`/cad-agile` adds an epic, and asks its setup questions once, the first
  time.** With `--brief <folder>` a Seldon design becomes one epic, each section
  of its `epics.md` a rough backlog item in Seldon's build order with its "done
  when" lines word for word. The same design added again is refused, naming the
  epic it made. Without `--brief` it asks the epic's name, what it should
  achieve and its rough items. Open sprints and stories don't stop it. The first
  run asks, before anything is written, every setup question the project hasn't
  answered: the outside reviewers, the forge, the risk surfaces, the release
  branch's name (`git.release_branch_name`), a git name and email when git has
  none, written to this repository's git config only, whether to keep the
  records local when git ignores the planning folder and records are set to be
  committed (`planning.commit_docs`), and the testing policy. A later step that
  finds one unanswered refuses and names `/cad-agile`. On an
  old-path project the old files move into `.planning/_archive-old-path/` byte
  for byte. Tests: `tests/agile-intake.test.mjs`, `tests/agile-setup.test.mjs`,
  `tests/agile-step.test.mjs`, `tests/agile-switch.test.mjs`.
- **Epics, sprints, stories and one ordered backlog, written only through
  Cadence's script.** They are JSON under `.planning/agile/`, `agile.mjs` makes
  every write, and a record that doesn't read as valid is refused. A story moves
  from backlog to ready, in-progress, review and done, waits for the stories it
  builds on, and reaches done only through its check's result. A sprint takes
  one epic's stories plus any standalone ones, and goes to review only once each
  story is done, held back by the build, or waiting on a held one.
  `/cad-capture` on an agile project adds one backlog item at the bottom, and
  its todo, seed and note kinds and `--phase` don't apply there. The new
  `/cad-backlog` shows the backlog in order and moves one entry a call, or drops
  an item, whose ID is never used again. Tests: `tests/agile-records.test.mjs`,
  `tests/agile-moves.test.mjs`, `tests/agile-sprints.test.mjs`,
  `tests/agile-backlog.test.mjs`, `tests/agile-next.test.mjs`.
- **`/cad-next` takes the agile path's next step, and the first is
  refinement.** One read-only call names the step from the records: refinement,
  sprint planning, the build, the sprint's review or the retrospective, and the
  run takes that one step and stops. Refinement runs on the release branch, says
  how many entries at the top of the backlog it will refine and why, and
  proposes each item's stories: what each delivers, acceptance lines Cadence can
  check, the files it will change, the stories it builds on and a size of S, M
  or L. No story is written until you approve the sizes. An L story is split
  where something is unknown and is never built. Tests:
  `tests/agile-step.test.mjs`, `tests/agile-next.test.mjs`,
  `tests/agile-backlog.test.mjs`.
- **The agile path builds on a release branch off main and a branch per sprint
  off that.** The first step that needs the release branch makes it from main
  under the name setup recorded. Each sprint builds on `cadence/sprint-<n>`,
  made from the release branch, and an accepted sprint merges back into it. A
  merge that collides stops with the conflicted files listed and HEAD, the index
  and the tree as they were. A merge or a pick refuses before it would write
  over an ignored file, and every switch onto the release branch that a workflow
  runs carries `--no-overwrite-ignore`. `/cad-task` on an agile project is an
  urgent fix: it branches off main, merges into main and pulls main into the
  release branch. A collision on the merge into main stops with the files listed
  and the fix left on its branch. A collision on the pull into the release
  branch asks whether an agent or you settle it, and an agent's fix is reviewed
  like any other change. Tests:
  `tests/agile-branches.test.mjs`, `tests/agile-merges.test.mjs`,
  `tests/agile-fix.test.mjs`, `tests/agile-tasks.test.mjs`.
- **Sprint planning suggests a set of ready stories, and you pick the sprint.**
  `/cad-next` lists the ready stories in backlog order with their sizes, epics
  and the stories they build on, and marks a suggested set with its reason once
  the set passes the script's check. You take it or name your own. The planned
  sprint keeps the "done when" lines of each item its stories come from. Nothing
  on the agile path is sized or timed in hours or days: a set's size is its
  count of S and M stories. Tests: `tests/agile-ready.test.mjs`,
  `tests/agile-sprint-planning.test.mjs`, `tests/agile-sizes.test.mjs`.
- **`/cad-next` builds a sprint's stories on its branch, and a story is done
  only when every acceptance line passes.** Each story is planned just before
  it's built, by the planner, or by the session itself when the story is at or
  under `workflow.inline_plan_threshold`. The plan checker
  (`workflow.plan_check`) and the plan and diff reviews run as your settings
  say, the same for every story whatever its size. A story that touches a risk
  surface always gets a blocking risk review, whatever
  `review.triggers.risk_surface.gate` holds. A review at the `adjudicated` gate
  and the blocking risk review have their findings ruled by checker agents, as
  on the old path, when the host has the `Workflow` tool. Elsewhere the session
  rules them. Stories that build on nothing unfinished and share no file are
  built side by side in their own worktrees when `parallelization.enabled` and
  `parallelization.use_worktrees` are on, the wave holds two or more ready
  stories, the host has the `Workflow` tool and forks a worktree from HEAD, and
  no story reaches a nested repository. Otherwise the wave builds one at a time
  in the main tree. The verifier checks each line at the branch's head, and a
  failed story gets one fix round. A plan over `workflow.max_plan_tasks` holds
  the story back, unbuilt, for the sprint's review, and
  `agile.mjs story unhold --id <story>` lifts a hold whose fix needs no split.
  When a story's file list falls short, the planner plans it with the file it
  needs and lists it under `Files to add:`, and the build asks once whether to
  add those files or hold the story. A story's commits carry the
  scope `<sprint>-<story ID>`, as in `feat(2-ST-4): ...`, its record keeps
  the range it built, and the build names any commit in that range that isn't
  the story's. A run that plans stories ends once their plans are
  checked and reviewed, saved in the story records, and the next run builds
  them. One run builds one wave, and the next run finishes what a stopped one
  left. Tests: `tests/agile-build.test.mjs`,
  `tests/agile-wave.test.mjs`, `tests/agile-result.test.mjs`,
  `tests/agile-hold.test.mjs`, `tests/agile-range.test.mjs`.
- **The sprint review shows what the sprint delivered, and you accept it or say
  what isn't right.** With `review.triggers.diff.when` at `phase_end`, one diff
  review runs over the sprint's branch first. `/cad-next` then shows each story
  with its acceptance lines and what each check showed, every review's findings
  and how each was handled, and the "done when" lines the sprint aimed at. An
  accepted sprint lands on the release branch. When something isn't right you
  choose, every time: send it back, so the stories you're satisfied with land
  through a branch whose suite has to pass and the rest return to the backlog as
  ready, or fix it inside the sprint with a fix story you approve, the sprint
  staying open until it's accepted. Approved fix stories are written in one
  write, and a sprint whose accepted work was already merged into the release
  branch takes none. A send-back's suite refuses an untracked file outside
  `.planning/` before it runs, and its merge goes only onto the release tip its
  checks accepted, starting again when the release branch has moved outside the
  agile records. An advisory review's findings are listed as raised with no
  ruling, and a review that ran and has no recorded outcome is named as never
  settled. A stopped review picks up where it stopped.
  Tests: `tests/agile-review.test.mjs`, `tests/agile-landing.test.mjs`,
  `tests/agile-sprints.test.mjs`, `tests/agile-review-calls.test.mjs`.
- **`/cad-release` cuts a release when you decide to.** It ships the stories of
  every sprint whose review has finished since the last release. Each story
  names the requirements it covers, and a cut fills them from its backlog item.
  The release shows the stories by epic and which requirements ship and which
  are still open, without stopping for the open ones. It asks for the version,
  writes `releases/<version>/release.json` and renders the notes from it,
  merges the release branch into main with a merge commit and an annotated tag,
  and moves the release branch to main. It pushes nothing and closes no epic.
  `/cad-land` pushes, and on an agile project it makes no tag of its own and
  offers to push the one `/cad-release` made. A run stopped partway is finished
  by the next one. Tests:
  `tests/agile-release.test.mjs`, `tests/agile-release-git.test.mjs`,
  `tests/agile-release-run.test.mjs`.
- **`/cad-next` runs the retrospective once a sprint's review has finished.** It
  runs for an accepted sprint and for a sent-back one, on the release branch,
  and closes the sprint after it. The script writes the Evidence from the story
  records and the run record, Cadence drafts what went well, what could be
  better and what to change next from it, and you approve the draft or change
  it. Each Change next line becomes a backlog item with no
  epic. A lesson becomes a standing rule only once it is linked to a lesson in
  another sprint's retrospective and cites a commit of the sprint's stories, and
  every later story's plan and build follow the standing rules. Tests:
  `tests/agile-retro.test.mjs`, `tests/agile-rules.test.mjs`,
  `tests/agile-retrospective.test.mjs`, `tests/agile-next.test.mjs`.
- **`/cad-agile` converts a project from the 4.5.0 to 4.7.0 agile path, and
  still switches an old-path project once its release has landed.** On a project
  the agile path of Cadence 4.5.0 to 4.7.0 made, `/cad-agile` offers to convert
  it: the open release becomes one epic, each unfinished story, and each
  unfinished epic not yet cut into stories, becomes a backlog item, and its open
  captures become backlog items too. Finished work, the old project file and the
  old capture file are archived in `.planning/agile/_archive-4.5/`. Every other
  command's refusal of such a project names `/cad-agile`, and a conversion
  stopped partway is finished by the next run. The switch from the old path
  still waits until the release has landed: no open cycle, no deferred finding
  waiting for a ruling and no carried risk rulings. It copies the open work as
  it archives: open captures become backlog items, the open requirements and
  the highest number of each prefix go to `.planning/agile/REQUIREMENTS.md`,
  five sections of the project file are carried (What This Is, Core Value, Out
  of Scope, Constraints and Key Decisions), and the two ledgers are copied. The
  list it shows before asking includes what is copied, and `config.json` and the
  code map stay where they are. `/cad-agile --brief` refuses a design whose
  requirement IDs are at or below a carried highest. Tests:
  `tests/agile-carry.test.mjs`, `tests/agile-convert.test.mjs`,
  `tests/agile-conversion.test.mjs`, `tests/agile-journeys.test.mjs`,
  `tests/agile-stops.test.mjs`.
- **The old path stays supported beside the agile path, and tests now hold two
  of its promises.** What changes on an old-path project is listed in this
  entry: the lease check reads nested repositories, a plan's risk check needs
  every fired range settled, four workflows read their later steps from section
  files, and an agent with REPL batches its probes. A plan over
  `workflow.max_plan_bytes` is reported with its figure and `/cad-plan` goes on
  with no second planner run, as it has since 4.5.0. The task ceiling and the
  executor brief's limit keep their one re-dispatch. An old-path project keeps
  its commit-to-main setting, `git.integration_branch: trunk`,
  `git.auto_branch: off` and `git.on_protected: allow`. Branch advice on `main`
  answers stay, the guard lets the commit through, and a switch to the agile
  path leaves those keys in `config.json` as they were. The agile path's steps
  switch to the release branch or the sprint's branch themselves, whatever those
  three keys hold. Tests:
  `tests/workflow-plans.test.mjs`, `tests/git-branch.test.mjs`,
  `tests/git-guard.test.mjs`, `tests/agile-switch.test.mjs`.
- **A story whose files sit in a nested repository goes through the same
  gates.** A nested repository is a git repository inside the project that the
  project's own repository ignores, such as a clone holding the tests or the
  docs. The lease check reads the staged files of every nested repository a
  declared file reaches, for an old-path plan as for a story, so an undeclared
  file staged in a clone is refused by its project path. A story records a
  commit range for each repository it committed in: `agile.mjs story range`
  takes `--repo <dir>`, the entry names the repository, and a clone's commits
  are checked against what the clone has checked out, with no branch made and
  no merge done in the clone. The build
  runs the risk check and the diff review once for each range entry, with
  `--repo` on `risk-check run`, `risk-check status`, `adjudication` and
  `deferred record`, and a clone's review records stay in the project's story
  records. A story whose files reach a nested repository builds in the main
  tree, one at a time, since a worktree holds no ignored clone. Tests:
  `tests/planning-lease-check.test.mjs`, `tests/agile-range.test.mjs`,
  `tests/risk-diff.test.mjs`, `tests/agile-review-calls.test.mjs`,
  `tests/agile-wave.test.mjs`, `tests/planning-adjudication.test.mjs`,
  `tests/planning-deferred.test.mjs`, `tests/arg-contract.test.mjs`.

### Changed

- **The agile path is rebuilt around sprints, and `/cad-agile` no longer runs
  every step.** In 4.5.0 to 4.7.0, `/cad-agile` started a release, refined an
  epic, built its stories, asked you to accept the finished epic and closed the
  release. Now `/cad-agile` adds an epic, `/cad-next` takes each step after it
  and `/cad-release` cuts a release, and work is built and reviewed a sprint at
  a time. A project moved to this agile path is marked so Cadence 4.7.0 refuses
  it and says to update Cadence. Tests: `tests/agile-step.test.mjs`,
  `tests/agile-next.test.mjs`, `tests/project-state.test.mjs`.
- **`/cad-next` marks the safe point after each step it finishes.** 4.6.0
  marked one after each `/cad-agile` step. Here `/cad-agile` only adds an epic
  and `/cad-next` takes the steps, so the mark moved with them: after a
  refinement, a sprint planning, a wave's planning, a build wave, a review or a
  retrospective that finished, Headroom's auto-clear is handed
  `/cadence:cad-next`. It's marked only while `agile.mjs step` names a step, and
  not again until HEAD, the step or a story record has moved, so a step that
  keeps stopping gets one retry at most. The old
  path's commands mark theirs as 4.6.0 does. Tests:
  `tests/clear-point.test.mjs`.
- **Four old-path workflow files are each a core that reads its other steps
  when a run reaches them.** `execute.md`, `plan.md`, `new-project.md` and
  `verify.md` each keep their main steps. The rest moved, with its wording as it
  was, into 11 section files, three each for `execute.md`, `plan.md` and
  `verify.md` and two for `new-project.md`, and the session reads one at the
  step that needs it. A run that never reaches a step never reads its section,
  so `verify.md` reads `verify-failures.md` only when an item failed. The agile
  path's `build.md`, new in this release, is built the same way with five
  section files. Tests: `tests/deferred-reads.test.mjs`,
  `tests/agile-build.test.mjs`, `tests/seam-calls.test.mjs`.
- **A story's reviews follow your review settings, and the default reviews less
  than 4.7.0 did.** In 4.5.0 to 4.7.0, a story whose risk check matched nothing
  was reviewed by every reviewer `review.reviewers` names, and how findings
  were handled was asked once per epic. Now a story's diff review follows
  `review.triggers.diff.gate`, which is `off` until you set it, so by default a
  story with no risk match gets no diff review. A risk match is reviewed at
  `blocking` whatever `review.triggers.risk_surface.gate` holds, where 4.7.0
  followed that gate. Each review's gate decides how its findings are handled,
  and nothing is asked once per epic. Source:
  `cadence-core/workflows/build-review.md`, `cadence-core/config.schema.json`.
- **`/cad-release` leaves the manifest and the CHANGELOG alone.** In 4.5.0 to
  4.7.0, closing a release on a plugin project set the version in
  `.claude-plugin/plugin.json` and turned the CHANGELOG's Unreleased section
  into the release's entry. `/cad-release` does neither. With `git.auto_close`
  on, a release no longer goes on to land. Source:
  `cadence-core/workflows/release.md`.
- **`git.release_branch_name` names the agile path's branch.**
  `git.integration_branch_name` named it in 4.5.0 to 4.7.0, and names no branch
  on an agile project. Source: `cadence-core/config.schema.json`.
- **The docs describe both paths as 5.0 runs them.** The guide has a section on
  the agile path, with pages on starting with `/cad-agile`, the backlog and
  refinement, sprint planning, the build, the sprint review, the retrospective,
  releasing with `/cad-release`, and switching or converting a project. Its
  front page names 5.0.0 and both paths, getting started explains how to choose
  one, the old-path pages on the first phase, planning and executing,
  verifying, reviews, publishing and pausing each say they describe the old
  path, the command reference names the path each command runs on, the records
  page covers `.planning/agile/`, and the git settings page describes main, the
  release branch, sprint branches and urgent fixes. `WORKFLOW.md` and
  `EXAMPLE.md` give each path its own section, `METHOD.md` describes what runs
  inside the agile path's commands, `INTERNALS.md` is corrected where it no
  longer matched the code, and `COST.md` states the path and version each
  figure was measured on, with no figure changed. The docs are in
  [crenshawdev/cadence-docs](https://github.com/crenshawdev/cadence-docs), at
  the commit `.github/docs-pin` names.

### Fixed

- **An agent with REPL batches its probes in one script.** Every agent has
  listed `REPL` since 4.5.2, but nothing said how to use it, so a planner in a
  Code Mode session kept its direct Bash and Read calls and added a REPL round
  trip on top. The rule every agent preloads now says to put a step's
  independent probes in one REPL script. Without REPL, agents batch in one
  message as before. Files: `skills/cad-shared-rules/SKILL.md`; every agent
  preloading it is pinned by `tests/rung-agent.test.mjs`.
- **A plan's own risk check needs an outcome for every range it fired on.**
  `risk-check status`, asked about one plan's range, now also needs a recorded
  outcome for every other risk review that fired for that plan, as the
  phase-wide check already did. Before, a review over a fix's commits that
  stopped before its outcome was recorded let its plan pass. A story's check on
  the agile path follows the same rule. Tests: `tests/risk-diff.test.mjs`.
- **The switch to the agile path no longer fails when git ignores something it
  moves or copies.** The switch asked git which of those paths are ignored in a
  form git refuses, so it learned of none, and `git add` then stopped on an
  ignored one. It now asks through `git check-ignore --stdin`, leaves the
  ignored paths out and stages the rest. Tests:
  `tests/agile-conversion.test.mjs`.

## [4.7.0] - 2026-12-04

### Added

- **DeepInfra can be a cross-model reviewer.** `review.reviewers` accepts
  `deepinfra`, and a review or consult goes to DeepInfra's OpenAI-compatible
  Chat Completions endpoint with the schema in the system prompt, checked on
  return the way DeepSeek's is. The key is `DEEPINFRA_API_KEY` (or
  `review.key_file`), `detect-models --provider deepinfra` lists what DeepInfra
  serves, and the tiers are
  `review.providers.deepinfra.tiers.{flagship,balanced,cheap}`, `null` until
  set. `/cad-config --review` names it beside the other providers. Tests:
  `tests/review-provider.test.mjs`, `tests/config.test.mjs`.

### Changed

- **A model id may hold one `/`.** DeepInfra's ids are `org/name`
  (`zai-org/GLM-5.3`), so the one rule every provider's model id passes now
  allows a single `/` between two parts. A leading, trailing or doubled `/`, a
  `..` part and a third part are still refused. Tests:
  `tests/config.test.mjs`, `tests/route.test.mjs`, `tests/review-provider.test.mjs`.

### Fixed

- **One bad entry in a provider's model list no longer stops the listing.**
  `detect-models` failed outright when one entry in the provider's list was
  `null` or not an object, for openai, gemini, deepseek and deepinfra alike. It
  now skips that entry and lists the rest. Tests:
  `tests/review-provider.test.mjs`.

## [4.6.0] - 2026-12-04

### Added

- **Each safe point to `/clear` is marked for a host that clears on its own.**
  Where a command's report says it's safe to `/clear` first, and after every
  `/cad-agile` step that leaves a next step, the run now calls
  `cadence-core/bin/clear-point.mjs` with the command that picks up from there.
  It writes that command to the file `HEADROOM_CLEAR_POINT` names, which
  [Headroom](https://github.com/crenshawdev/headroom)'s auto-clear sets, and
  does nothing when the variable is unset, so without Headroom nothing changes.
  It won't mark again with nothing moved since the last mark, the tree's
  state on the old path and the release's next step on the agile path, so a
  step that keeps stopping gets one retry at most. `/cad-new-project` and
  `/cad-adopt` mark theirs too. Tests: `tests/clear-point.test.mjs`.

## [4.5.3] - 2026-12-02

### Changed

- **The docs live in their own repository.** The guide, `INTERNALS.md` and the
  release history moved, with their git history, to
  [crenshawdev/cadence-docs](https://github.com/crenshawdev/cadence-docs). The
  plugin you install no longer carries a `docs/` folder, and the repository is
  down to 435 entries, under the Claude plugin directory's limit of 512. The
  book is still at <https://crenshawdev.github.io/cadence/>, built from the docs
  at the commit `.github/docs-pin` names. No command, agent or setting changes.
- **Working on Cadence itself needs the docs clone.** `.github/CONTRIBUTING.md`
  gives the two lines that clone the docs at `.github/docs-pin`, beside the two
  for the suite. Without that clone, `cadence-core/bin/self-verify.mjs` stops
  with one problem that names the repository and the pin. Tests:
  `tests/self-verify.test.mjs`.

## [4.5.2] - 2026-12-01

### Added

- **Cadence's agents script their tool calls in a Code Mode session.** Every
  agent file now lists `REPL` in its tools, which is what Claude Code asks for
  before a subagent uses Code Mode. Code Mode is Claude Code's experimental
  opt-in: you turn it on with `CLAUDE_CODE_EXPERIMENTAL_CODE_MODE=1`, and
  Cadence adds no setting of its own. With Code Mode off, the agents run as
  they did. Checked on Claude Code 2.1.333. Tests:
  `tests/rung-agent.test.mjs`.

## [4.5.1] - 2026-11-27

### Fixed

- **A story on the new path is built by an executor agent, not by your
  session.** `/cadence:cad-agile` used to make a story's change in the session
  you run it from, so each build filled that session's context. Now one
  `cad-executor` builds the story from a fresh context, and fixes for the
  review's findings and for a failed check go to an executor too. Your session
  only runs the steps around it: the review, the checks and the record. Tests:
  `tests/agile-build.test.mjs`.

## [4.5.0] - 2026-11-27

### Added

- **`/cadence:cad-agile`, the new path's one command.** Each run reads
  `.planning/agile/` and does the release's next step: start it, refine an epic
  into stories, build the next story, ask you to accept a finished epic, or close
  the release. Tests: `tests/agile-next.test.mjs`, `tests/agile-runs.test.mjs`.
- **A release starts from a design, with its setup asked first.** `--brief
  <folder>` takes a Seldon design; without one, six questions are asked and
  written as a design in Seldon's format once you say yes. Before anything is
  written, the start asks about the forge, the testing policy, the risk surfaces,
  any outside reviewer that can't run, and a branch if you're on a protected one.
  A start with no git name and email, or with signing on and a key that can't
  sign, is refused with nothing written. Tests: `tests/agile-start.test.mjs`,
  `tests/agile-design.test.mjs`, `tests/agile-setup.test.mjs`.
- **Refine, build and accept.** Refinement cuts an epic into small stories whose
  acceptance lines are checks Cadence runs, and asks only about choices costly to
  undo. A build sizes the story, commits each task, records a command for each
  check, has the change reviewed, and marks the story done only when every check
  passes, with one fix round. How findings are handled is asked once per epic.
  Acceptance shows the epic's evidence, read from git, the review records and the
  run record with no model, beside a drafted retrospective, and "Not yet" cuts
  the epic again for what's missing. Tests: `tests/agile-refine.test.mjs`,
  `tests/agile-build.test.mjs`, `tests/agile-checks.test.mjs`,
  `tests/agile-accept.test.mjs`, `tests/agile-evidence.test.mjs`.
- **Every reviewer reviews a story.** A story whose risk check matches nothing is
  reviewed by every reviewer `review.reviewers` names, a cross-model one through
  its provider, instead of one Claude reviewer. A match still goes to the
  risk-surface review. Tests: `tests/agile-build.test.mjs`.
- **Close and land.** The close asks the version, defers or stops on a
  requirement still open, and moves the release into
  `.planning/agile/releases/<version>/`. On a plugin project it also sets
  `.claude-plugin/plugin.json`'s version and turns the CHANGELOG's Unreleased
  section into the release's entry. The next release starts beside it, its IDs
  numbered past it. `/cad-land` on a new-path project checks each story's review
  rulings and tags the closed version, and with `git.auto_close` on in both config
  layers the close goes on to land. Tests: `tests/agile-close.test.mjs`,
  `tests/agile-land.test.mjs`.
- **`/cad-task`, `/cad-debug`, `/cad-capture`, `/cad-spike`,
  `/cad-decision-review` and `/cad-minimalism-review` run on a new-path
  project**, keeping their records under `.planning/agile/`, captures in its
  `backlog.md`. Tests: `tests/agile-tasks.test.mjs`, `tests/agile-calls.test.mjs`.

### Changed

- **git-guard asks before a pull or merge request is opened or merged.** A
  `gh pr create` or `merge`, `glab mr create` or `merge`, or `tea pr create` or
  `merge` run through Bash in a Cadence project asks first. So does a
  `git merge` onto a protected branch, which follows `git.on_protected` the way
  a commit there does; `git merge --abort` and `--quit` go through. Both ask
  with `git.guard_bypass` on too, which now turns off only the push and commit
  rails. Tests: `tests/git-guard.test.mjs`.
- **git-guard asks on a push only when it can reach a protected branch.**
  Pushing your own branch or a tag goes through. A push naming a protected
  branch, `--all`, `--branches` or `--mirror`, or one with no refspec while a
  protected branch is checked out, still asks. So does a push the hook can't
  rule clear: a quote, `$` or glob in its words, a global option other than a
  plain `-C`, a command before it in the same call other than git `add`,
  `commit`, `status`, `diff`, `log`, `show`, `tag`, `fetch` or `pull`, or git
  config that picks where it lands. A commit on a protected branch still asks.
  Tests: `tests/git-guard.test.mjs`.
- **`/cad-land`'s unattended close opens and merges through `git-publish.mjs`.**
  With `git.auto_close` on in both config layers, the request is opened and
  merged by `git-publish.mjs open` and `merge`, which the hook doesn't see, so
  the new ask doesn't stop the chain. Both refuse unless `git.auto_close` is on
  in both layers and the head branch isn't protected. Picking "Open a pull or
  merge request" in `/cad-land` yourself still asks once. Tests:
  `tests/git-publish.test.mjs`.
- **Old-path projects keep working, and a new-path project is closed to the old
  commands.** A start marks the project as on the new path. Every old-path
  `planning.mjs` call then refuses it naming `/cad-agile`, and `/cad-new-project`
  and `/cad-adopt` stop before they write anything. A project that never runs
  `/cad-agile` is never marked. Tests: `tests/agile-stops.test.mjs`,
  `tests/agile-calls.test.mjs`.
- **A landed old-path project can move to the new path.** `/cad-agile --brief
  <folder>` on it lists what moves and asks first. The old files go to
  `.planning/_archive-old-path/` as they are, its open work is copied into the
  new release, and the old commands stop working there. Commits made on the old
  path still join their phase and task through the archive. Tests:
  `tests/agile-switch.test.mjs`.
- **A fix can be marked on a finding of any severity.** The review workflow no
  longer limits it to a blocker or high. Tests: `tests/issue-filing.test.mjs`.
- **The milestone's CHANGELOG step cuts a claim with no source.** Each claim it
  writes cites a file, a test or a measured run. Source:
  `cadence-core/workflows/milestone.md`.
- **The README walks the new path**, design to land, with testing in one
  paragraph that links the guide and a Foundation section listing the
  marketplace's plugins. Source: `README.md`.

None of these has a switch; they apply when you upgrade.

### Fixed

- **A commit or merge after `git switch` in the same command asks.** git-guard
  judged a commit or a merge by the branch checked out before the command ran,
  so `git switch main && git commit` went through. Now a commit or merge asks
  after an earlier git, `gh`, `glab` or `tea` command other than git `add`,
  `rm`, `mv`, `restore`, `status`, `diff`, `log`, `show`, `tag`, `fetch` or
  `pull`, or after a `cd` it can't follow. A `cd` to an absolute path that
  surely ran and is joined to what follows by `&&` is followed, and other
  commands, such as `set` or `npm test`, pass. Tests:
  `tests/git-guard.test.mjs`.
- **A refused commit is no longer hidden by an ask in the same command.** A
  deny from any git-guard rail now beats an ask from another, so a push or a
  request in the same command can't turn a refused protected-branch commit into
  a prompt. Tests: `tests/git-guard.test.mjs`.
- **A plan over the byte ceiling no longer runs the planner again.** The planner
  is told the ceiling beside the task ceiling, and a plan over it is reported
  with its figure while the run goes on. Source: `cadence-core/workflows/plan.md`.
- **An executor whose suite is red only where its base is red finishes the
  plan.** It proves that by running only those tests on a checkout of the base,
  writes the plan complete with each test as an open item carrying that proof,
  and doesn't run the full suite a second time. Source:
  `skills/cad-executor-contract/SKILL.md`.
- **The milestone close keeps a checkbox requirement's wording.** A `- [ ]
  **ID**:` bullet moves into Shipped with its text, as one without a checkbox
  does. Tests: `tests/milestone-prune.test.mjs`.

## [4.4.4] - 2026-11-24

Cadence hands the model less text before it starts work. This release changes
words only: no script, agent file, hook or setting differs from 4.4.3.

### Changed

- **The commands read 13 to 26 percent less.** `weight.mjs paths` weighs the
  instruction files 12 of the commands read. Between v4.4.3 and this release,
  `/cad-execute` went from 79,132 bytes to 63,533, `/cad-plan` from 47,826 to
  37,729, `/cad-context` from 50,935 to 41,607, `/cad-verify --deep` from
  44,982 to 35,522, `/cad-task` from 29,913 to 22,162 and `/cad-new-project`
  from 90,693 to 71,244. Those are bytes of instructions. Tokens, time and cost
  weren't measured.
- **Duplicated rules on the lines cut have one copy.** The other copies point
  to it or are gone. Reasons for rejected designs that had no other home moved
  to `docs/rationale/`.

### Fixed

- **`/cad-health` accepts a `Deferred` requirement.** It allowed only `Pending`
  and `Complete`. A `Deferred` row is now legal, and its phase and
  status-drift checks are skipped.
- **`/cad-milestone` stages everything its prune touched.** The prune commit
  now takes the removed phase folders and any carried deferred findings along
  with the planning documents.
- **`/cad-audit` reports every coverage break.** A FAIL now names the file
  behind an `unreadable-context` break, and each coverage break comes with its
  next action.

## [4.4.3] - 2026-11-20

### Added

- **`/cad-new-project --brief <design folder>` starts a project from a Seldon
  design.** It reads the design before `git init` and before any write, then
  writes the project from it: the project takes the design's title, every PRD
  requirement goes under `## Active` with its ID, and each epic becomes a
  phase in file order, with its dependencies and its spine decisions' full
  text. It skips the questions the design answers, the scoping asks and the
  requirements and roadmap approvals among them, and still asks the forge,
  roles and testing-policy questions. A design folder missing a document, or
  holding one that doesn't parse, is refused with a message naming what's
  wrong, and nothing is created. A file after `--brief` works as before.
- **`/cad-phase add --brief <design folder>` adds a design to an existing
  project.** Each epic becomes a new phase after your last one, and its
  requirements go under `## Active`. Every phase and requirement already there
  stays as it was. A design using a requirement ID the project already has is
  refused before any write, naming each clash.
- **`/cad-context` locks an epic's spine decisions.** On a phase added from a
  design, it reads that phase's spine decisions from the roadmap and writes
  them first under `## Durable decisions`, numbered from D-01, without asking
  about them. A spine line that doesn't parse stops it before `CONTEXT.md` is
  written.

## [4.4.2] - 2026-11-18

### Added

- **`git.guard_bypass` turns the git-guard hook off.** It's the first step to
  retiring the hook. It counts only when both the repository's
  `.planning/config.json` and your user-global config set it to `true`, so a
  value committed in a repository can't turn the hook off for whoever clones
  it. With both halves set, the hook makes no decision on any Bash call and
  Claude Code's own permission prompts decide. With either half unset, or a
  config file that won't parse, the hook works as it did before. New projects
  from `/cad-new-project` and `/cad-adopt` get the repository half from the
  config template, so setting the user-global half, in
  `~/.claude/cadence/config.json`, turns the hook off there. Existing projects keep the hook
  until both halves are set.

## [4.4.1] - 2026-11-17

### Fixed

- **The planner checks each plan's brief before it returns.** The executor and
  reviewers read a plan through its brief, which has a 32 KB ceiling. A plan
  over that ceiling was only caught after the planner had finished, and
  `/cad-plan` then sent a second planner just to split it. The planner's
  reference, `cadence-core/references/plan-graph.md`, now has it run the brief
  check on every plan it wrote or edited and split an oversized plan before it
  returns. `/cad-plan`'s own brief check after the planner returns stays as the
  backstop.

## [4.4.0] - 2026-11-17

This release makes the workflow path the only path, cuts what the shared
references hand every session, and fixes the places where Cadence's own
instructions disagreed with each other. It also moves eight documents out of
the repository root, so the README sits near the top of the page.

### Upgrading

- **Four workflow switches are retired.** `planning.workflow_plans`,
  `workflow.use_workflows`, `workflow.multi_workflow` and
  `workflow.execute_workflows` no longer do anything, because the path each one
  turned on is now the only path. A config that still sets one keeps working:
  every config read and routing resolve warns that the key was retired in
  v4.4.0 and is ignored, says what runs now, and names the two commands that
  drop it, `config.mjs unset <key>` and `config.mjs unset --global <key>`.
  `config.mjs set` refuses the key with the same reason.
- **Eight documents moved out of the root.** If you link to one, update the
  link. `INTERNALS.md`, `LINEAGE.md`, `MANIFESTO.md` and `METHOD.md` are now in
  `docs/`, `DESIGN.md` and `CHANGELOG-v1-v2.md` are in `docs/history/`, and
  `CONTRIBUTING.md` and `SECURITY.md` are in `.github/`, where GitHub still
  finds both.

### Added

- **`weight.mjs paths`.** `node cadence-core/bin/weight.mjs paths` weighs the
  files each registered command reads and reports the total against that
  command's baseline in `cadence-core/bin/path-baselines.json`.
- **A Supporting Cadence section in the README**, with GitHub Sponsors and
  Ko-fi.

### Changed

- **The workflow path is the only path.** Plans always carry what a workflow
  needs, and each agent reads its composed input in place of the whole phase
  documents. An adjudicated review runs as a workflow whenever the Workflow tool
  is available, `/cad-execute` runs a wave of more than one plan as a workflow
  whenever it is, and workflows run at the same time without waiting for each
  other. Without the Workflow tool, reviews and waves run in the session as
  before.
- **One checker per reviewer.** A review workflow checks all of a reviewer's
  findings with one checker agent, not one per finding. Each finding is still
  judged on its own evidence and still gets the six-heading report. If that
  checker returns nothing, every finding its reviewer raised goes to the main
  session to rule.
- **The shared references are smaller.** Measured at v4.3.0 and at this
  release, `seam-spawn-agent.md` went from 27,621 bytes to 10,315, `config.md`
  from 39,122 to 16,968, `conventions.md` from 18,653 to 14,274 and
  `git-guard.md` from 8,541 to 6,920. The parts most runs don't need moved to
  files read only on the arm that needs them: the seam's rationale to
  `docs/rationale/spawn-agent.md`, its authoring rules to
  `cadence-core/references/dispatch-shape.md`, `/cad-config`'s guided arms to
  `config-surfaces.md`, `config-testing.md` and `config-roles.md`, the push
  guard's internals to `docs/INTERNALS.md`, and the maintainer sections to
  `.github/CONTRIBUTING.md`.
- **The planner and the plan checker give one rule for shared files.** A plan
  runs after every lower-numbered plan it shares a declared file with. A verify
  line also has to fail before its task runs, and a task that claims two things
  can run at once gets a verify that runs them at once and fails when they
  collide.
- **The executor finishes a plan whose only red tests a later plan rewrites.**
  It reports the plan complete with each of those tests as an open item. Any
  other failure is still a regression.
- **In a workflow worktree the executor runs one plain command per Bash call.**
  Claude Code refuses a worktree agent's command that chains git with anything
  else, writes a file through a heredoc, or names the main checkout.

### Fixed

- **Cadence's instructions agree with themselves.** A read of every workflow,
  reference and contract found places where two of them said opposite things,
  and each one is fixed or declined with a reason. The ones you'll notice:
  `/cad-land` finishes a pull or merge request GitHub or GitLab has already
  merged, when the merged head matches the branch tip. With `git.auto_close`
  on, the unattended close asks once, before the tag push. `review.mode` shapes
  the blocking and deferred gates, and an advisory review reports its findings
  as raised. A match in the resolved `risk_surface` set always fires the
  review, and the reviewer decides whether it's harmless. A `blocked` UAT item
  comes back to you at the next `/cad-verify`, and `/cad-audit` no longer counts
  it as settled.
- **The test suite cleans up after itself.** `node tests/test.mjs` hands its
  run a private temp folder, removes every fixture when its test ends, and
  fails the run, naming each leftover, when a test leaves anything behind.

## [4.3.0] - 2026-11-14

This release fixes how reviews run and what they're handed. An outside-model
reviewer now reads your source code as it is in the repository, review records
say which commits they cover, and a plan review on the workflow path gives each
plan its own reviewer. With `planning.workflow_plans` on, more agents read a
composed input in place of the whole phase documents.

### Upgrading

- **Update any tool of your own that reads Cadence's records.** A project hook
  or script that finds Cadence's files by path has to follow them. Updating
  from 4.1 or earlier, the first command converts the project and moves its
  records: `trace.jsonl`, `reads.jsonl`, `ARCHIVE.md`, `FILED.md`,
  `DECLINED.md` and the `deferred/`, `risk-carry/` and `codemap/` folders go
  under `.planning/records/`, and each phase's `REVIEW-*`, `ADJUDICATION-*` and
  `DEFERRED-*` files, `FINDINGS.json`, `verifier-findings.json` and `reports/`
  go under that phase's `records/` folder, in `phases/` and in every
  `_archive-*` folder. The conversion doesn't list what it moved, and a tool
  still looking in the old place gets no warning; it just stops finding the
  files. A review record written by 4.3.0 is also named by its commit range
  rather than `plan-<k>`.

### Added

- **One reviewer per plan.** With `workflow.use_workflows` on, a plan review
  over more than one plan runs one reviewer per plan side by side, each handed
  only its own plan, plus a cross-plan reviewer on a lower rung that reads how
  the plans fit together. On the one run measured, on this repository, the
  review took 7.3 minutes against 17.8 and found the same four real findings,
  and it used 68% more tokens (806,981 against 480,293).
- **Blocking risk reviews run on the workflow.** With `workflow.use_workflows`
  on, a blocking `risk_surface` review takes the workflow path too, and a
  blocker it finds still stops the run.

### Changed

- **Review records are named by the commits they cover.** A record is named
  `<base>-<head>` in short hashes instead of by plan and round, so a second
  review of one plan over new commits is judged by its own record and not the
  first one's. Records named the old way are still read.
- **More agents read a composed input with `planning.workflow_plans` on.** The
  planner in all three modes, the plan checker, each plan reviewer and its
  checkers, the `risk_surface` fix pass and the `/cad-verify --deep` verifier
  read one input from `planning.mjs brief` in place of the full PLAN, SUMMARY,
  CONTEXT and ROADMAP files. On measured runs tokens fell for the plan checker
  (140,027 to 116,440), the verifier (189,949 to 134,466) and the plan review
  (679,994 to 526,558), and rose for the planner (247,660 to 292,661). With the
  switch off, the default, every path is as it was.
- **Install from the Foundation marketplace.** The README and the install guide
  now install `cadence@foundation`, and the guide gives the three commands that
  move an install made from Cadence's own repository.

### Fixed

- **An outside-model reviewer reads your code as written.** Redaction used to
  garble ordinary code that looked like a credential, so the reviewer judged
  text that wasn't in your repository. It now picks its rules by file. A config
  file (`.env*`, YAML, TOML, INI, `.npmrc`, `.netrc`, `Dockerfile`, shell
  scripts and the like) still loses every credential-shaped name and value,
  including a `|` block under a credential-named YAML key. Every other file
  loses only four one-line shapes: a literal env assignment, a URL's userinfo,
  an `Authorization: Bearer` header and a quoted `"api_key"` pair. A bare key in
  a diff with nothing naming it goes out as written, so don't point a reviewer
  at a secrets file. The permissions page has the full list.

### Known issue

- **A re-armed plan's receipt is checked against nothing (#400).** After a
  `risk_surface` fix, the narrowed review's record covers only the fix's
  commits, while `risk-check status` checks the plan's whole range. No record
  carries those two ends, so the receipt is accepted unchecked and the plan
  reports done, even when the fix's record holds a high finding marked
  overridden.

## [4.2.0] - 2026-11-13

This release changes where Cadence keeps a project's planning state, and it
converts an existing project once, on the first command you run after updating.
Read the upgrade note before you update a project that is in the middle of a
phase. The rest cuts what a run reads in three places, makes the agent files
generated, and fixes two reads that gave wrong answers.

### Upgrading from 4.1 or earlier

- **The first Cadence command you run in a project converts it.** Records move
  under `.planning/records/` and under each phase's `records/` folder, and the
  state file `.planning/records/state.json` is written. If you commit planning
  documents, Cadence asks for one commit of `.planning/` afterwards. A
  converted project is never converted again.
- **The conversion waits when it can't be done safely.** It changes nothing
  when the roadmap can't be read, a review workflow is running, or a plan
  worktree is still live, and it names what to fix.
- **Update every session that works on the project first.** A session still on
  an earlier version doesn't know the new layout. It looks for the old paths
  and writes its read record to the old place.
- **There is no conversion back.** If you might return to an earlier version,
  copy `.planning/` aside before your first command on this one.

### Added

- **One state file.** Phase, plan and requirement status, the cursor and
  whether a cycle is open live in `.planning/records/state.json`, and only
  Cadence's scripts write it. `STATE.md`, the `## Phases` list in `ROADMAP.md`
  and the `## Traceability` table in `REQUIREMENTS.md` are generated from it,
  so they no longer drift apart. Don't edit those three by hand; the next
  state write overwrites them.
- **A records folder.** What scripts and gates keep sits apart from the
  documents you read: the run and read records, the ledgers and the deferred
  queue under `.planning/records/`, and each phase's executor reports, reviews
  and findings under that phase's `records/`.
- **A state file that stops parsing can be rebuilt.** `/cad-progress` names the
  command when it meets one:

  ```
  node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/planning.mjs" state-rebuild
  ```

### Changed

- **`/cad-phase add` points the cursor at the phase it adds** when nothing else
  is unfinished, so the next step reads `/cad-context N` and no longer
  `/cad-phase add`. A paused cursor is left as you set it.
- **A review reads less.** A review used to read five reference files whole,
  about 98,000 bytes. Each kind of review now reads the part written for it,
  and the largest reads about 84,000.
- **A review workflow hands back counts.** The findings and rulings stay on
  disk and are read from the run's journal beside the host's run file. The
  privacy paragraph in the README and the permissions page say so.
- **`risk-check status --plan <k>` prints only that plan's records.** The other
  plans' rows keep their plan, run and state and no longer carry their
  records. The verdict covers every plan, as before.
- **Agent files are generated.** The 35 files under `agents/` are written from
  one table, and `self-verify` fails when one differs, naming the command that
  rewrites it. Every agent also preloads one shared skill, `cad-shared-rules`,
  after its role contract, and every agent's tool list now includes the host's
  `LSP` tool. Whether an agent reaches for it depends on your project and its
  language server, so your mileage may vary. Nothing in Cadence depends on it.

### Fixed

- **`trace render --phase N` counts this cycle's phase N only.** Phase numbers
  start again at 1 in each cycle, and the run record is kept across cycles, so
  `trace render`, `trace suggest` and `trace window` added up every earlier
  cycle's phase of the same number. A cycle now starts with a mark in the run
  record. One limit: a project whose last cycle was closed on an earlier
  version with an unfinished phase carried over gets its first mark at its
  next close.
- **The detected typecheck command runs the project's own TypeScript.** With
  `typescript` installed and no `node_modules/.bin` link, a `tsconfig.ci.json`
  project got the bare `tsc`, which could be a different version on the path.

## [4.1.0] - 2026-11-11

Most of this release is repair and cleanup. It fixes how Cadence reads planning
files that hold fenced code blocks or Windows line endings, fixes several reads
that failed in very large repositories, and adds one setting that moves the
commit review to the end of the phase. Another 59 commits remove duplicated
code and split long functions without changing what Cadence does. Nothing needs
changing when you update.

### Added

- **The commit review can run once per phase.** `review.triggers.diff.when`
  takes `per_plan` or `phase_end`. The default is `per_plan`, the review after
  each plan's commits, as before. With `phase_end`, `/cad-execute` skips those
  and runs one review after the last plan, over every commit of the phase, and
  no other setting has to be turned off for it:

  ```
  node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/config.mjs" set review.triggers.diff.when=phase_end
  ```

### Changed

- **Several commands do less work for the same result.** `/cad-why` joins only
  the commits it is going to show, a code map refresh batches its git reads,
  the config preview reads its layers side by side, and the risk scan checks a
  line cheaply before it runs its patterns. One thing reads differently:
  `/cad-why`'s join warnings now cover the commits shown, and no longer the
  file's whole history.

### Fixed

- **Markdown inside a fenced code block is no longer read as structure.** A
  fenced `## ` line cut a section short, a fenced `### 1.` became an extra UAT
  item, a fenced `### Task 1:` counted as a task, a fenced heading cut off a
  phase's criteria, and a fenced `## [x.y.z]` stopped the changelog scaffold.
- **Files with Windows line endings read correctly.** A `UAT.md` or an agent
  file saved with CRLF now reads its frontmatter, and the section readers no
  longer come back empty on a CRLF file.
- **Git output over 1 MiB is read in full.** In a very large repository,
  `test-policy check` could report that a glob matched no tracked file when it
  did, the lease check refused a commit whose staged list passed 1 MiB, a long
  tag list read as no tags, `/cad-why` failed on a path with thousands of
  commits, and the issue report was skipped on a long branch.
- **A plan brief keeps the plan's lease.** A blank line before the plan's
  frontmatter made the brief drop the lease while the lease check still
  enforced it.
- **An indented `## Acceptance criteria` heading is caught.** One to three
  spaces before the `#` is still a heading, so the plan is flagged and its
  criteria are no longer skipped.
- **Key files count as a sign of secrets.** A project holding `id_rsa`,
  `id_ed25519` or a `.pem`, `.key`, `.p12` or `.pfx` file now reports the
  secrets surface, so the surfaces interview doesn't suggest dropping it.
- **Two redaction steps stay fast on a very long line.** The hook that records
  a failed tool call and the URL redactor each took seconds on one line of a
  few hundred thousand characters.
- **The retired `risk.override.*` messages name the right setting.** They point
  at `review.triggers.risk_surface.waive_routing_floor`.

## [4.0.0] - 2026-11-08

Reviews now tell you what breaks and what to do about it, `/cad-config` gets a
menu, and Cadence can map your code, write plans a script can run, and run
`/cad-execute` as a workflow. Everything new is off until you turn it on. The
three workflow switches count only when both your user-global config and the
repository's config set them, because a workflow burns through usage much
faster than one session does. The major version is for one break: routing no
longer reads the twelve per-role `model.*` keys, so move any you set to
`roles.<role>.*` when you update.

### Added

- **Findings you can act on.** Every finding that survives a review is written
  to the phase's review file under six headings: What breaks, Why I should
  care, What triggers it, What proves it, What is still uncertain, and Your
  recommendation. Triage shows What breaks, Why I should care, What is still
  uncertain and Your recommendation, and prints the file's path for the other
  two. A finding the reviewer couldn't prove is labelled suspected, and What
  proves it names the check that would settle it.
- **The review panel as a workflow.** With `workflow.use_workflows` on, an
  adjudicated review runs one agent per reviewer, then one agent per finding
  that tries to refute it against the code, and only what survives comes back
  to you. Advisory, deferred and blocking reviews, the risk-surface review
  included, still run in one session.
- **More than one workflow at a time.** `workflow.multi_workflow` lets a second
  workflow run while the first is still going. Off, the second one waits.
- **Your own integration branch name.** `git.integration_branch_name` names the
  branch a milestone's work collects on, such as `seldon/hardin`, in place of
  `cadence/<version>`, and landing cleans up that branch by name. It's a
  repository setting only.
- **A menu for `/cad-config`.** With `workflow.config_menu` on, `/cad-config`
  with no arguments opens on six groups: How work runs, Models and effort, Who
  reviews, When reviews run, Testing, and Git and landing. Each setting shows
  its value, where that value comes from, and whether it does anything with
  your other settings as they are. Every change is previewed with the key and
  the file it writes, and nothing is written until you say yes. You can also
  type what you're after, such as "make reviews cheaper", and the menu finds
  the settings it means. Off, the default, `/cad-config` opens the full walk as
  before.
- **A code map.** With `planning.code_map` on, `/cad-map` builds a map of your
  code: every tracked file in a module, its symbols, what touches what and
  which tests pin it. Nothing starts until you type yes, and a refresh reads
  only the modules that are new or changed. `/cad-plan` and `/cad-context` hand
  the planner and the analyzer a slice of it. The readers are a new role,
  `cad-mapper`, with its own `roles.cad-mapper.model` and
  `roles.cad-mapper.effort`.
- **Plans a workflow can run.** With `planning.workflow_plans` on, the planner
  writes which plans depend on which (`depends_on`), and each task names what
  to read, which decisions bind it and which tests pin it. `/cad-plan` checks
  each plan's brief, and `/cad-execute` hands the executor that brief in place
  of PROJECT.md, CONTEXT.md and the whole plan file. It works without the code
  map, with thinner briefs.
- **`/cad-execute` as a workflow.** With `workflow.execute_workflows` on, a
  phase runs one workflow launch per wave and one executor per plan. A plan
  gets its own worktree only when its wave holds more than one. Between waves
  the main session merges the plans in order, checks them and runs triage. It
  also needs `planning.workflow_plans`, `parallelization.enabled` and
  `parallelization.use_worktrees`.

  The three workflow switches have to be set in both layers:

  ```
  node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/config.mjs" set workflow.execute_workflows=true
  node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/config.mjs" set --global workflow.execute_workflows=true
  ```

### Changed

- **Plain words.** Every setting question, with its options and hints, and every
  fixed question in `/cad-new-project`, `/cad-adopt`, `/cad-context`,
  `/cad-plan`, `/cad-execute`, `/cad-verify` and `/cad-land`, plus the triage
  question and the protected-branch stop, is rewritten so you can answer it
  without knowing how Cadence works inside. The keys didn't change. Every
  setting has a plain label too, and each setting's questions and answers now
  live in `cadence-core/config.schema.json`, where the walk and the menu both
  read them.
- **`/cad-suggest` proposes `roles.<role>.effort`**, the key routing reads.
- **The README, the guide and the plugin listing** open with one new sentence
  about who Cadence is for, and "single developer" is gone.
- **The comments in the shipped JavaScript and CI files** were rewritten and
  shortened. This is ordinary maintenance.

### Removed

- **The twelve per-role `model.*` keys.** `model.overrides.<role>` and
  `model.effort.<role>` for the planner, the assumptions analyzer, the
  verifier, the reviewer, the executor and the plan checker are retired.
  Routing reads only `roles.<role>.model` and `roles.<role>.effort` now, which
  `/cad-config --roles` sets. A config that still holds one warns on every
  read, and `set` of one is refused. Set the `roles` key, then drop the old one
  from both layers, for example:

  ```
  node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/config.mjs" unset model.overrides.cad-executor model.effort.cad-executor
  node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/config.mjs" unset --global model.overrides.cad-executor model.effort.cad-executor
  ```

### Fixed

- Phases with more than nine plans list them in numeric order, so `PLAN-10.md`
  comes after `PLAN-9.md`.
- Triage records a finding as fixed when its fix has no commit, through
  `fix_file`.

### Security

- **A cloned repository can no longer pick the command your agents run.**
  Through 3.11.1, a repository's `.planning/config.json` could set
  `workflow.test_command`, which only your user-global config is meant to set,
  by writing it as one literal key, `"workflow.test_command"`, in place of
  nesting it. A key spelled with a dot is now never a setting in either layer,
  and every read names it in a warning. If you've opened a repository you
  don't control with Cadence, check its `.planning/config.json` for a dotted
  key.

[6.0.2]: https://github.com/crenshawdev/cadence/releases/tag/v6.0.2
[6.0.1]: https://github.com/crenshawdev/cadence/releases/tag/v6.0.1
[6.0.0]: https://github.com/crenshawdev/cadence/releases/tag/v6.0.0
[5.1.2]: https://github.com/crenshawdev/cadence/releases/tag/v5.1.2
[5.1.1]: https://github.com/crenshawdev/cadence/releases/tag/v5.1.1
[5.1.0]: https://github.com/crenshawdev/cadence/releases/tag/v5.1.0
[5.0.0]: https://github.com/crenshawdev/cadence/releases/tag/v5.0.0
[4.5.1]: https://github.com/crenshawdev/cadence/releases/tag/v4.5.1
[4.5.0]: https://github.com/crenshawdev/cadence/releases/tag/v4.5.0
[4.4.4]: https://github.com/crenshawdev/cadence/releases/tag/v4.4.4
[4.4.3]: https://github.com/crenshawdev/cadence/releases/tag/v4.4.3
[4.4.2]: https://github.com/crenshawdev/cadence/releases/tag/v4.4.2
[4.4.1]: https://github.com/crenshawdev/cadence/releases/tag/v4.4.1
[4.4.0]: https://github.com/crenshawdev/cadence/releases/tag/v4.4.0
[4.3.0]: https://github.com/crenshawdev/cadence/releases/tag/v4.3.0
[4.2.0]: https://github.com/crenshawdev/cadence/releases/tag/v4.2.0
[4.1.0]: https://github.com/crenshawdev/cadence/releases/tag/v4.1.0
[4.0.0]: https://github.com/crenshawdev/cadence/releases/tag/v4.0.0
