// Reminding you to clear when the session fills up. panel.tsx holds its hooks, because `on` stays in one file.
import type { EngineInterface, TurnCompleteReason } from 'claude-code'

import { isAboutToClear } from './clear'
import { areAgentsWorking } from './program'

// How full the session is at the first reminder, and how much fuller at each one after it.
const FIRST = 33
const STEP = 10

let last: { session: string; percent: number } | null = null

// How full the session is once it's past the first point. Under it, the reminders start over.
export async function pastFirst($: EngineInterface): Promise<number | undefined> {
  const { percent } = (await $.session.usage()).context
  if (percent === undefined || percent >= FIRST) return percent
  last = null
}

export async function remind($: EngineInterface, reason: TurnCompleteReason): Promise<void> {
  const percent = await pastFirst($)
  if (percent === undefined || isAboutToClear() || reason !== 'answer') return
  // a clear gives the session a new number, and its first turn can already end past 33%
  const session = await $.session.id()
  if (last?.session === session && percent < last.percent + STEP) return
  // nothing is remembered, so it's still due once they're done
  if (await areAgentsWorking($)) return
  last = { session, percent }
  $.ui.toast('The session is ' + percent + '% full. Consider /clear to start fresh.', { timeoutMs: 15_000 })
}
