# Claude Code prompt caching, context clearing, and auto-clear for Cadence

Research notes from a cloud session on 2026-12-04, against Claude Code **v2.1.336**.
Sources: the official docs at code.claude.com/docs/en/*, the Claude Code CHANGELOG
(only entries 2.1.333–2.1.336 were read), the Agent SDK skills page, and the text
pulled out of the v2.1.336 binary (`strings` on `/opt/claude-code/bin/claude`).
Anything marked **(code)** comes from the binary and isn't in the docs. Undocumented
behaviour can change in any release.

---

## 1. Where Cadence stands on caching today

Scan of this repo:

- **Hooks** (`hooks/hooks.json`): PreToolUse `Bash` runs git-guard, which only prints a
  permission decision for git commit, merge, push or PR commands. PostToolUse runs
  read-trace and SubagentStop runs subagent-trace, and both are silent. Nothing is added to
  the conversation, and there are no timestamps or other dynamic text.
- **No MCP servers** in `.claude-plugin/plugin.json`.
- **38 skills**, about 6.8k characters of descriptions (roughly 1.7k tokens in the listing each turn). Only `cad-undo`
  has `disable-model-invocation: true`. No skill sets `model:`, `context: fork`, or `` !`cmd` ``.
- **35 agents** (7 roles × effort rungs). None sets `model:`. Rung bodies are byte-identical
  (`rung-agent.mjs` `rungPrefixIssues`), so each role shares one cached prefix.
- `cadence-core/references/dispatch-shape.md` already puts stable text first and volatile
  text last in dispatch prompts.
- **Large `@` includes** (loaded into the conversation when the skill runs): `workflows/execute.md`
  37 KB, `plan.md` 31 KB, `new-project.md` 25 KB, `verify.md` 22 KB, `context.md` 21 KB,
  `adopt.md` 21 KB. `references/git-guard.md` (6.6 KB) is included by 5 skills.
- CHANGELOG v3.7.4 (lines ~1700-1720): the cache measurement after the rung change was
  inconclusive (cache reads +19.3%, cache writes +7.1%).

## 2. How caching works in Claude Code (docs: prompt-caching.md)

- **Prefix order:** system prompt and tool definitions, then project context (CLAUDE.md,
  auto memory, unscoped rules), then the conversation. A change anywhere in the prefix
  recomputes everything after it.
- **TTL:** main conversation is 1h on a subscription within plan usage, and 5m on API keys, usage
  credits or cloud providers. **Subagents, workflows, forks, compaction and titles default to 5m.**
- **TTL controls, highest precedence first:** `FORCE_PROMPT_CACHING_5M=1` →
  `CLAUDE_CODE_PROMPT_CACHE_TTL` / `CLAUDE_CODE_SUBAGENT_PROMPT_CACHE_TTL` (`5m|1h`) →
  settings `promptCacheTtl` / `subagentPromptCacheTtl` → agent frontmatter
  `experimental.cacheTtl` (v2.1.248+, ignored for 1h on usage credits) →
  `ENABLE_PROMPT_CACHING_1H=1` → default. Disable with `DISABLE_PROMPT_CACHING=1`, or
  `DISABLE_PROMPT_CACHING_{HAIKU,SONNET,OPUS,FABLE}`.
- **Breaks the cache:**
  - model switch (including skills or commands with `model:`, opusplan, fallback)
  - effort change (except Fable 5.1+, Opus 5.5, Sonnet 5.5, Haiku 5.5 on an API key or subscription)
  - fast-mode toggle
  - adding or removing MCP servers or tools when tool search is off
  - bare-name deny rules (`Bash`, `mcp__*`) when tool search is off
  - `/compact` and auto-compact
  - images rolling off
  - upgrading Claude Code
  - resuming with a different `--append-system-prompt`
- **Keeps the cache:**
  - plugin skills, commands, agents, hooks and themes (they are appended)
  - editing CLAUDE.md mid-session (it is reloaded only on /clear or /compact)
  - permission-mode changes
  - output style changes
  - invoking skills
  - /rewind
  - spawning subagents
- **Subagents:** a normal subagent has its own cache and does **not** read the parent's.
  A **fork** reads the parent's cache. Workflow fan-outs with the same prefix hold all but the
  first agent up to 5s so they can read its cache.
- **After compaction**, each invoked skill body comes back capped at 5,000 tokens (25,000 in total).
- **Not documented:** whether SessionStart `additionalContext` or other hook output affects caching.

## 3. Measuring cache hits

- `/usage` (alias `/cost`) shows a `Prompt cache (main)` line with hit ratio, misses, warm state and
  the likely cause of the last miss (v2.1.251+, cause from v2.1.260+).
- Statusline JSON `prompt_cache` object has `warm`, `ttl`, `expires_at`, `requests`, `misses`,
  `hit_ratio`, `last_miss_cause` (e.g. `tools_changed`), `miss_causes` and more. It covers the main
  conversation only. `context_window.current_usage.cache_read_input_tokens` and
  `cache_creation_input_tokens` are also there.
- OpenTelemetry: metric `claude_code.token.usage` with `type` = `cacheRead` / `cacheCreation`, and
  `cache_creation_5m_tokens` / `cache_creation_1h_tokens` on `claude_code.api_request`.
  Turn it on with `CLAUDE_CODE_ENABLE_TELEMETRY=1`. This is the only way to see subagent caching.
- Mods: `$.session.usage()` includes prompt-cache state (v2.1.333).

## 4. Ways to improve Cadence's cache hits, ranked

1. **Give subagents the 1h cache**: add `experimental.cacheTtl: 1h` to the agent frontmatter, or set
   `subagentPromptCacheTtl: "1h"`. Executor, reviewer and verifier runs often pause for more than 5
   minutes between turns. A 1h write costs more than a 5m write, so it pays off only when the
   cache is reused after the 5-minute window.
2. **Effort rungs share a cache only on models that keep it across effort changes** (list above).
3. **Use forks for helper subagents that don't need a fresh view**, such as the mapper or
   assumptions analyzer. Keep reviews as fresh subagents.
4. **Make the start of review-panel dispatches byte-identical**, so fan-out agents read the first agent's cache.
5. **Split the large `@` workflow files** into a small core plus sections read on demand. They
   exceed the 5,000-token post-compaction cap, so they are likely cut off after a compact.
6. **Measure miss causes** (`last_miss_cause`, `miss_causes`, OTel) rather than raw token counts.

## 5. Can Claude clear its own context?

- **Docs:** `/compact` is not available through the Skill tool. Only `/init` and `/security-review`
  are among the built-ins that are. `/clear` isn't mentioned. No hook output field clears or compacts.
- **(code)** `/clear` (aliases `/reset`, `/new`) and `/compact` are ordinary built-in commands.
  The model has no path to run them.
- **(code)** UserPromptSubmit hook output only takes `additionalContext`, `sessionTitle` and
  `suppressOriginalPrompt`. It **cannot rewrite the prompt**.
- Text that says "/clear" in skill bodies or hook context is only text to the model. `` !`cmd` `` output
  "is not re-scanned".
- **Stop hook:** can keep Claude working (`decision: "block"`), but can't start a new session.

### Paths that DO clear or compact
- **Agent SDK / headless:** send `/compact` or `/clear` as the prompt, e.g.
  `query({ prompt: "/compact", options: { continue: true, maxTurns: 1 } })`. For one-off steps, start a
  fresh `query()` or `claude -p` (fresh unless `--continue` / `--resume <id>`). Runner idea:
  `claude -p "/cadence:cad-agile"` in a loop gives one clean context per step.
- **(code)** Setting **`showClearContextOnPlanAccept: true`** (default false) makes plan approval
  offer "Yes, clear context and auto-accept edits", plus versions for bypass permissions and auto mode.
  The context is cleared and the plan carries into the fresh session.
- **(code)** Ultraplan "implement in a fresh session" also clears. Those three
  (`clear`, `plan_mode_exit`, `fresh_session`) are the only `resetTrigger`s in the code.
- **(code)** **SessionStart hook output has `initialUserMessage`** (not just `additionalContext`).
  It is ignored if the plugin loaded after the session started.
- **Auto-compact tuning:** `/autocompact <tokens>`, `CLAUDE_AUTOCOMPACT_PCT_OVERRIDE` (also applies
  to subagents), `CLAUDE_CODE_AUTO_COMPACT_WINDOW`, `autoCompactWindow` (setting and agent
  frontmatter), `idleCompaction: false`, `DISABLE_COMPACT`. PreCompact hook (matchers
  `manual|auto`) can steer or block compaction. SessionStart matchers: `startup|resume|clear|compact|fork`.

## 6. Mod API (plugin modules): what can clear or compact **(code)**

- `$.session.compact({ instructions })` compacts between turns. It refuses while a turn is running
  ("call it from turn.complete or later") and when `DISABLE_COMPACT` is set.
- **`$.command.run({ command: "clear", args? })`** looks up any command in the session, built-ins
  included, and queues `/clear` as a prompt tagged as coming from the plugin.
  Refusals found:
  - an organization's mod can't run a command a person's mod registered
  - it can't run from the `session.start` event
  - a general "hold on plugins' input" check

  **No command denylist was found.**
- `$.prompt.submit({ text })` refuses text starting with `/` and points to `$.command.run`.
- There's no `$.session.clear`.
- Other mod APIs seen: `$.session.usage/messages/append/send/load`, `$.command.register`,
  `$.prompt.fill/compose/read`, `$.ui.toast/status/ask`, `$.agent.spawn/call`, `$.tool.register/call`,
  `$.store.*`, `$.state.*`, `$.fs.*`, `$.http.fetch`, `$.turn.abort/background`, `$.model.complete`.
- The `plugin-authoring` skill covers writing mods.

## 7. Proposed design: auto-clear at a set point (Burnrate + Cadence)

1. **Burnrate decides when.** On each finished turn, read context use with `$.session.usage()` and compare it to a threshold.
2. **Cadence says when it's safe.** At its existing "safe to /clear" points, Cadence writes a small
   marker under `.planning/`. Burnrate clears only when the threshold is crossed **and** the marker is fresh.
3. **Burnrate clears** with `$.command.run({ command: "clear" })` and shows a toast.
4. **Cadence resumes.** A SessionStart hook with the `clear` matcher returns
   `initialUserMessage` (e.g. "continue with /cadence:cad-agile") so the fresh session continues from `.planning/`.
5. **Cache bonus:** prefer clearing when `promptCache.warm` is false, so a warm cache is never thrown away.

**Not yet confirmed (test with a small mod first):**
- that `$.command.run("clear")` actually clears when called from a mod
- that `initialUserMessage` sent after a clear starts a turn
- whether a `/cadence:...` slash command inside `initialUserMessage` runs as a command or arrives as plain text

## 8. Open questions (not verified)

- CHANGELOG history before 2.1.333.
- Input schemas for the PreCompact and PostCompact hooks.
- Whether plugin `commands/` files honour `disable-model-invocation`.
- Whether hook output affects the cache.
- Whether Claude Code uses the API's context-editing (`clear_tool_uses`) strategy. The docs don't list it.

## 9. Re-doing the binary search locally

```bash
strings -n 8 "$(readlink -f "$(which claude)")" > /tmp/cc-strings.txt
grep -oE '.{0,300}\$\.command\.run: no command named.{0,800}' /tmp/cc-strings.txt | head -1
grep -oE '.{0,200}showClearContextOnPlanAccept.{0,200}' /tmp/cc-strings.txt | head -2
grep -oE 'hookEventName:[a-zA-Z$_]*\("SessionStart"\).{0,400}' /tmp/cc-strings.txt | head -1
```
