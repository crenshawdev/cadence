// Which of Cadence's agents are at work and how full each one is, for the rows above the prompt. How full a builder is
// goes to the program too, which reads it when that reports. They also get their order here, just before they start.
// panel.tsx holds the hooks, because `on` stays in one file.
// Claude Code takes `$` from another file only in a function written with `function`.
import { atom, read, update } from 'claude-code'
import type { AgentSpawnInput, AgentSpawnResult, EngineInterface, Next, RenderInput, Timer, TurnUsage } from 'claude-code'

import type { AtWork, Heard } from '../types'
import { agentsAtWork, isInTerminal, isOurs, program, whyFailed } from './program'

// By the role the program gives each one. An agent's type starts with it too, but three of them run as cad-reviewer.
const NAMES = new Map([
  ['cad-planner', 'Planner'],
  ['cad-plan-checker', 'Plan checker'],
  ['cad-executor', 'Builder'],
  ['cad-reviewer', 'Reviewer'],
  ['page-reviewer', 'Code rules'],
  ['judge', 'Judge'],
  ['cad-verifier', 'Verifier'],
])

const atWork = atom({ plugin: 'cadence', key: 'at_work' } as const, [])
const heard = atom({ plugin: 'cadence', key: 'heard' } as const, {})

// Looks again every second while somebody is at work.
let timer: Timer | null = null

// A locked database holds an answer up for five seconds, so the looks meanwhile don't ask again.
let isAsking = false

// Whether this agent is one of Cadence's own. One that only just started may not be on the list yet, and a workflow's
// never is. By then the first has a name here, and nothing gives a workflow's one.
export async function isOurAgent($: EngineInterface, agentId: string): Promise<boolean> {
  const agent = (await $.agent.list()).find(({ id }) => id === agentId)
  if (agent) return isOurs(agent.type)
  return (await read($, heard))[agentId]?.name !== undefined
}

async function remember($: EngineInterface, agentId: string, news: Heard): Promise<void> {
  await update($, heard, all => ({ ...all, [agentId]: { ...all[agentId], ...news } }))
}

const isBuilder = (type: string) => type.startsWith('cadence:cad-executor')

const nameOfType = (type: string) => [...NAMES].find(([role]) => type.startsWith('cadence:' + role))?.[1] ?? type

// Every write draws what reads it again, so only a real change is written.
async function changeAtWork($: EngineInterface, make: (agents: AtWork[]) => AtWork[]): Promise<void> {
  const now = await read($, atWork)
  if (JSON.stringify(make(now)) !== JSON.stringify(now)) await update($, atWork, make)
}

// Asks the program what each builder at work is doing.
async function ask($: EngineInterface): Promise<void> {
  if (isAsking) return
  isAsking = true
  try {
    const known = await read($, heard)
    for (const { id } of await read($, atWork)) {
      const item = known[id]?.item
      if (item === undefined) continue
      const { ok, doing } = await program($, 'doing', item, {})
      // when it can't say, the words it had stay
      if (ok) await changeAtWork($, agents => agents.map(agent => (agent.id === id ? { ...agent, doing: doing ?? undefined } : agent)))
    }
  } finally {
    isAsking = false
  }
}

// Each ten percent that has begun fills a block.
const bar = (percent: number) => '█'.repeat(Math.ceil(percent / 10)).padEnd(10, '░')

const colorOf = (percent: number) => (percent < 50 ? 'green' : percent < 75 ? 'yellow' : 'red')

// As wide as the widest of these, and two spaces.
const widthOf = (texts: string[]) => Math.max(...texts.map(text => text.length)) + 2

export async function drawAgents($: EngineInterface, e: RenderInput<'AbovePrompt'>, next: Next<'ui.render', RenderInput<'AbovePrompt'>>) {
  const agents = await read($, atWork)
  if (agents.length === 0 || e.props.hasSurvey) return next(e)
  const known = await read($, heard)
  const rows = agents.map(({ id, type, doing = '' }) => ({ name: nameOfType(type), doing, ...known[id] }))
  // never narrower than these two, so the bars stay in place from the build to the review
  const nameWidth = widthOf(['Code rules', ...rows.map(row => row.name)])
  const doingWidth = widthOf(['task 3 of 9', ...rows.map(row => row.doing)])
  const { Box, Text } = $.ui.resolve(e)
  // a phone only lines them up in `mono`
  return (
    <Box mono flexDirection="column">
      {rows.map(({ name, doing, percent }) => (
        <Text wrap="truncate-end">
          <Text bold>{name.padEnd(nameWidth)}</Text>
          <Text dimColor>{doing.padEnd(doingWidth)}</Text>
          {percent !== undefined && <Text color={colorOf(percent)}>{bar(percent) + ' ' + String(percent).padStart(3) + '%'}</Text>}
        </Text>
      ))}
    </Box>
  )
}

function startLooking($: EngineInterface): void {
  timer?.cancel()
  const started: Timer = $.clock.every(1000, () => void look($, started))
  timer = started
}

// `from` is the timer this look comes from. Only that one ends here, so one that was started meanwhile goes on.
export async function look($: EngineInterface, from?: Timer): Promise<void> {
  const agents = (await isInTerminal($)) ? (await agentsAtWork($)).sort((a, b) => a.startTime - b.startTime) : []
  await changeAtWork($, before => agents.map(({ id, type }) => before.find(agent => agent.id === id) ?? { id, type }))
  if (agents.length > 0) {
    // not awaited, because a slow answer can't hold up who's at work
    void ask($)
    if (!timer) startLooking($)
  } else if (from && timer === from) {
    from.cancel()
    timer = null
  }
}

// What the program's call in a prompt says.
type AgentCall = { role: string; typed: string }

// The first call counts, because the order stands under it and can hold anything.
function callIn(prompt: string): AgentCall | undefined {
  const sent = /cad-next agent <<'CADENCE'\n(.*?)\nCADENCE/s.exec(prompt)?.[1]
  if (sent === undefined) return undefined
  try {
    // only these two, because a `result` sent along would hand something in
    const { role, typed } = JSON.parse(sent) as Record<string, unknown>
    return typeof role === 'string' && typeof typed === 'string' ? { role, typed } : undefined
  } catch {
    // it isn't JSON, so it isn't a call the program wrote
    return undefined
  }
}

// Puts an agent's whole order under the command in its prompt. Without an order it doesn't start.
export async function startWithOrder($: EngineInterface, e: AgentSpawnInput, next: Next<'agent.spawn', AgentSpawnInput>): Promise<AgentSpawnResult> {
  const call = isOurs(e.subagentType) ? callIn(e.prompt) : undefined
  if (!call) return next(e)
  const order = await program($, 'cad-next', 'agent', call)
  if (!order.ok) return { deny: whyFailed(order) }
  return next({ ...e, prompt: e.prompt + '\n\n' + JSON.stringify(order) })
}

export async function hearStart($: EngineInterface, agentId: string, prompt: string): Promise<void> {
  const call = callIn(prompt)
  const name = call && NAMES.get(call.role)
  // a message can wake an agent up again, and that one doesn't say who it is
  if (name) await remember($, agentId, { name, ...(call.role === 'cad-executor' && { item: Number(call.typed) }) })
  // always, because it may not be on Claude Code's list yet
  startLooking($)
  await look($)
}

export async function hearAnswer($: EngineInterface, agentId: string, usage: TurnUsage | null): Promise<void> {
  const agent = (await $.agent.list()).find(({ id }) => id === agentId)
  if (!agent || !isOurs(agent.type)) return
  // what it read for this one answer, the way Claude Code counts the session. `tokenCount` has all its output in it.
  const read = usage && usage.input_tokens + usage.cache_creation_input_tokens + usage.cache_read_input_tokens
  const size = agent.contextWindowSize
  const percent = read === null || !size ? undefined : Math.floor((read * 100) / size)
  await remember($, agentId, { percent })
  // without a number it's taken away, or an earlier builder's would count for this one
  if (isBuilder(agent.type)) await $.env.set('CADENCE_BUILDER_FILL', percent === undefined ? undefined : String(percent))
}
