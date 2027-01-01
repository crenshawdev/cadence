// Clearing the session at a safe point, once Claude's turn is over. panel.tsx holds its hooks, because `on` stays in one file.
import type { EngineInterface, PromptSubmitInput, TurnCompleteReason } from 'claude-code'

import { areAgentsWorking, isPerson, start, takeFirstLines, tell, type Reply } from './program'
import { isFollowing } from './release'

// Claude's own calls of the program. An agent's say `agent`, so they don't match.
export const NEXT_CALL = /cadence-database(\.exe)?["']?\s+cad-next\s+(panel|box|print)\b/

type Due = { item?: string; percent: number; lines: string[] }

// A clear empties $.state, so it's all remembered here.
let percent = 0
// What the step said so far, to show again once the screen is empty.
let lines: string[] = []
// Only the conversation has what you typed, so it holds a clear back.
let hasTyped = false
let due: Due | null = null

export async function passOnFill($: EngineInterface): Promise<void> {
  // another call means the run went on
  due = null
  const { context } = await $.session.usage()
  percent = context.percent ?? 0
  // without a number the program goes straight on. A claude -p run has no terminal.
  const isHeld = context.percent === undefined
    || !(await $.session.surfaces()).includes('terminal')
    || (await areAgentsWorking($))
    || (await $.ui.panes()).length > 0
    || isFollowing()
  await $.env.set('CADENCE_SESSION_FILL', isHeld ? undefined : String(percent))
}

// Whether what runs next goes on after Cadence's own clear. The program doesn't check that as a new start.
export async function markAfterClear($: EngineInterface, isAfterClear: boolean): Promise<void> {
  await $.env.set('CADENCE_AFTER_CLEAR', isAfterClear ? '1' : undefined)
}

// A new step: everything it remembers starts over here and nowhere else.
function begin(first = ''): void {
  hasTyped = false
  lines = [first].filter(Boolean)
}

export function take(printed: string): void {
  let reply: Reply
  try {
    reply = JSON.parse(printed) as Reply
  } catch {
    // the program never ran, so there's nothing to hear
    return
  }
  const { saved = '', safe_point: point } = reply
  // most calls say nothing, and that mustn't come back as a blank line
  if (saved) lines.push(saved)
  if (!point) return
  if (point.clears) due = { item: point.item, percent, lines }
  // this answer already has the new step's first lines
  else begin(saved)
}

export function hear({ origin, command }: PromptSubmitInput): void {
  // it starts a run, whoever sent it
  if (command?.name === 'cadence:cad-next') begin(takeFirstLines())
  else if (isPerson(origin.kind)) hasTyped = true
}

export function isAboutToClear(): boolean {
  return due !== null
}

export function turnEnded($: EngineInterface, reason: TurnCompleteReason): void {
  const clear = due
  if (!clear) return
  const isTyped = hasTyped
  due = null
  begin()
  // a session only clears between turns, and this one isn't quite over
  $.clock.after(0, () => void carryOut($, clear, reason, isTyped))
}

// Why the clear is left to you, or '' when nothing holds it back.
function heldBack(reason: TurnCompleteReason, isTyped: boolean): string {
  if (reason === 'aborted') return "You pressed Escape, so Cadence didn't clear the session."
  if (reason !== 'answer') return "Claude's last answer never came, so Cadence didn't clear the session."
  return isTyped ? "You typed something during this step, and only this conversation has it, so Cadence didn't clear the session." : ''
}

// Empties the session. Gives Claude Code's reason when it won't.
async function empty($: EngineInterface): Promise<string | undefined> {
  try {
    return (await $.session.load({ messages: [] })).skip
  } catch (error) {
    // it throws while another turn is running
    return error instanceof Error ? error.message : String(error)
  }
}

async function carryOut($: EngineInterface, { item, percent, lines }: Due, reason: TurnCompleteReason, isTyped: boolean): Promise<void> {
  let why = heldBack(reason, isTyped)
  if (!why) {
    const refused = await empty($)
    if (refused !== undefined) why = "Claude Code didn't clear the session: " + refused + '\nEverything is saved.'
  }
  if (why) {
    const carriesOn = item ? '/cad-next ' + item + ' carries on.' : '/cad-next for what comes next.'
    return tell($, why + " Type /clear when you're ready, and " + carriesOn)
  }
  tell($, ['The session was ' + percent + '% full, so Cadence cleared it.', ...lines].join('\n'))
  if (item) {
    await markAfterClear($, true)
    await start($, item)
  }
}
