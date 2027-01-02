// Which of Cadence's agents are at work and how full each one is, for the line under the prompt. How full a builder is
// goes to the program too, which reads it when that reports. panel.tsx holds the hooks, because `on` stays in one file.
// Claude Code takes `$` from another file only in a function written with `function`.
import type { EngineInterface, Timer, TurnUsage } from 'claude-code'

import { put } from './line'
import { agentsAtWork, callPattern, isInTerminal, isOurs, type Reply } from './program'

// An agent's call of the program. Claude's own are NEXT_CALL in clear.ts.
export const AGENT_CALL = callPattern('agent')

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

// An agent on the line. Only a builder has `doing`.
type AtWork = { name: string; doing?: string; percent?: number }

// What was heard of each agent, by its id. A reload empties it.
const heard = new Map<string, Partial<AtWork>>()

// What the builder is doing, in the program's words.
let doing: string | null = null

// Looks again every second while somebody is at work.
let timer: Timer | null = null

function remember(agentId: string, news: Partial<AtWork>): void {
  heard.set(agentId, { ...heard.get(agentId), ...news })
}

const isBuilder = (type: string) => type.startsWith('cadence:cad-executor')

const nameOfType = (type: string) => [...NAMES].find(([role]) => type.startsWith('cadence:' + role))?.[1] ?? type

async function atWork($: EngineInterface): Promise<AtWork[]> {
  if (!(await isInTerminal($))) return []
  const agents = (await agentsAtWork($)).sort((a, b) => a.startTime - b.startTime)
  return agents.map(({ id, type }) => ({ name: nameOfType(type), ...(isBuilder(type) && doing && { doing }), ...heard.get(id) }))
}

// Each ten percent that has begun fills a block.
const bar = (percent: number) => '█'.repeat(Math.ceil(percent / 10)).padEnd(10, '░')

const inWords = ({ name, doing, percent }: AtWork) =>
  [name, doing, percent !== undefined && 'ctx ' + bar(percent) + ' ' + percent + '%'].filter(Boolean).join('  ')

function startLooking($: EngineInterface): void {
  timer?.cancel()
  const started: Timer = $.clock.every(1000, () => void show($, started))
  timer = started
}

// `from` is the timer this look comes from. Only that one ends here, so one that was started meanwhile goes on.
export async function show($: EngineInterface, from?: Timer): Promise<void> {
  const agents = await atWork($)
  put($, 'agents', agents.map(inWords).join(' | ') || undefined)
  if (agents.length > 0) {
    if (!timer) startLooking($)
  } else if (from && timer === from) {
    from.cancel()
    timer = null
  }
}

export async function hearStart($: EngineInterface, agentId: string, prompt: string): Promise<void> {
  const role = /"role"\s*:\s*"([^"]+)"/.exec(prompt)?.[1]
  const name = role && NAMES.get(role)
  // a message can wake an agent up again, and that one doesn't say who it is
  if (name) remember(agentId, { name })
  // always, because it may not be on Claude Code's list yet
  startLooking($)
  await show($)
}

// The line has it within a second, from the timer.
export function hearDoing(reply: Reply): void {
  // an answer that leaves it out, such as a refused report, changes nothing
  if (reply.doing !== undefined) doing = reply.doing
}

export async function hearAnswer($: EngineInterface, agentId: string, usage: TurnUsage | null): Promise<void> {
  const agent = (await $.agent.list()).find(({ id }) => id === agentId)
  if (!agent || !isOurs(agent.type)) return
  // what it read for this one answer, the way Claude Code counts the session. `tokenCount` has all its output in it.
  const read = usage && usage.input_tokens + usage.cache_creation_input_tokens + usage.cache_read_input_tokens
  const size = agent.contextWindowSize
  const percent = read === null || !size ? undefined : Math.floor((read * 100) / size)
  remember(agentId, { percent })
  // without a number it's taken away, or an earlier builder's would count for this one
  if (isBuilder(agent.type)) await $.env.set('CADENCE_BUILDER_FILL', percent === undefined ? undefined : String(percent))
  await show($)
}
