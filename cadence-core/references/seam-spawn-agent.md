# Dispatching an agent

## Seam: spawn-agent

How a command hands work to an agent with a context of its own.

**Claude Code binding:**
- Dispatch with the Agent (Task) tool: the agent's type, the prompt, and a model when
  one is given.
- Effort can't be set on a dispatch. Each `agents/*.md` file fixes its own, so a role
  has one file for each effort it can run at, and the route names the file.
- Each of those files sets `maxTurns: 200`. That is the only bound: there is no
  timeout and no way to cancel. `workflow.max_plan_tasks` is what keeps a build small
  enough. So an unusable return has two causes: the turn cap cut it off, or the
  answer is missing or can't be parsed. The command's own recovery step covers both.
- Every dispatch starts fresh and gets everything it needs in its prompt. A
  continuation or a retry is a new agent that reads the earlier work from disk.

**Routing.** Resolve the role before every dispatch, and never write a model's name
into a command:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/route.mjs" resolve --role <role> \
  [--attempt <N>] [--sprint <sprint> [--story <story>]]
```

- Dispatch the `agent_type` it answers, with its `model`. A `model` of null means
  leave the model out, and the agent runs on the session's. A bare agent name could
  be the user's own agent. `review` holds each review's gate.
- `--story` lets the risk floor read that story's files, so a risky story doesn't
  raise a clean one beside it. With no story there is no floor, and the answer says
  so.
- Pass `--attempt 2` and up when the same role runs again after a failure. With
  `model.escalate_on_failure` on, each retry moves up one effort and stays at the
  top one. It is off by default.
- On `{ok:false}`, dispatch nothing. Say the reason and stop, the way the scripts do.
- Relay every entry in `warnings[]` to the user before dispatching, each different
  one once in a run. A warning nobody reads is why a wrong setting lasts for weeks,
  and the same one before every agent stops being read.
- One warning needs work first: the one saying the config key `stakes` is ignored. It
  used to decide every role's model and effort. Read
  `${CLAUDE_PLUGIN_ROOT}/cadence-core/workflows/config-roles.md`, run its **Stakes
  migration** part, and resolve again. Any other retired key is only relayed.

**Concurrent dispatch.** Send independent agents in one message, such as two
reviewers of one change. Resolve each role once and use that answer for all of them.
Stories are the exception: the risk floor reads each one's files, so each story
resolves its own route. Wait only for an agent whose result the next one needs.

**Workflow dispatch.** The `Workflow` tool starts a named entry, such as
`cadence:review-panel`, with `args`. The launch prints a `Run ID`, and the host leaves
the run at `<session>/workflows/<Run ID>.json` with `status`, `result` and one row for
each agent in `workflowProgress[]`. The completion notice cuts a long result short, so
read the file. The host doesn't document it, so when it is gone or looks different, go
by the notice and don't fill in what is missing.

**The prompt.** Put what every dispatch of the role shares first and what is special to
this one last, which lets the prompt cache reuse the first part. Don't repeat rules the
agent's own definition holds. Give it a file's path, not the text, when it will read
the file itself.
