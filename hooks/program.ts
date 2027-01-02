// Running Cadence's program and saying what it said, for both panels.
// Claude Code takes `$` from another file only in a function written with `function`.
import { atom, read, update } from 'claude-code'
import type { EngineInterface, HookFailure, ToolCallResult } from 'claude-code'

import type { Clash, Epic, FailedCheck, Follow, Item, Question, ReleaseLine, SafePoint, SettingsWindow } from '../types'

export type Asked = Omit<Question, 'choices' | 'recommended' | 'picks' | 'status' | 'answer'> & { choices?: string[]; recommended?: string[] }

export type Reply = {
  ok: boolean
  ask?: { title: string; questions: Asked[] } | null
  needs?: 'questions' | 'claude'
  title?: string
  text?: string
  missing?: string
  saved?: string
  unsaved?: string
  items?: Item[]
  epics?: Omit<Epic, 'type'>[]
  detail?: string
  hint?: string
  // A release that isn't over or has a question left, and how it stands.
  lines?: ReleaseLine[]
  follow?: Follow
  failed?: FailedCheck
  clash?: Clash
  safe_point?: SafePoint
  // The answer to `doing`: what the item's builder is on. Null when there's no builder to wait for.
  doing?: string | null
  // What /cad-config can change, which comes with every answer but a refusal.
  settings?: SettingsWindow
  // In an agent's order: the folder of the copy of the database it works on.
  copy?: string
}

// The CADENCE_COPY this session started with, or '' without one. It's only there when one of Cadence's agents started the
// session from its shell, and then everything here works on that agent's copy.
const inherited = atom({ plugin: 'cadence', key: 'inherited' } as const, null)
let atStart: string | null = null

// The first call comes at the start, before the plugin sets a copy of its own. After that it's remembered twice, because
// `atStart` is lost in a reload and the atom in a /clear.
export async function inheritedCopy($: EngineInterface): Promise<string> {
  const kept = await read($, inherited)
  atStart ??= kept ?? (await $.env.get('CADENCE_COPY')) ?? ''
  const copy = atStart
  if (kept !== copy) await update($, inherited, () => copy)
  return copy
}

// An agent in one of these is still at work.
const WORKING = ['pending', 'running', 'waiting']

// The backlog's window.
export const BOARD = 'backlog'

// The settings' panel.
export const SETTINGS = 'settings'

// Open it in the full window, or above the prompt in a terminal that isn't fullscreen. False when there's no place for it, and then it's closed again.
export async function openWindow($: EngineInterface, id: string, title: string): Promise<boolean> {
  const opened = await $.ui.open({ id, title, focus: true, closeOnEscape: true, placement: 'full' })
  if (!opened.isPlaced) await $.ui.close({ id })
  return opened.isPlaced
}

// You, at the terminal or on your phone.
export function isPerson(from: string): boolean {
  return from === 'composer' || from === 'bridge'
}

export async function isInTerminal($: EngineInterface): Promise<boolean> {
  return (await $.session.surfaces()).includes('terminal')
}

// Whether an agent of this type is one of Cadence's own.
export function isOurs(type: string): boolean {
  return type.startsWith('cadence:')
}

// Cadence's own.
export async function agentsAtWork($: EngineInterface) {
  return (await $.agent.list()).filter(agent => isOurs(agent.type) && WORKING.includes(agent.status))
}

export async function areAgentsWorking($: EngineInterface): Promise<boolean> {
  return (await agentsAtWork($)).length > 0
}

// What the program has to know about this session before it changes anything.
async function ofSession($: EngineInterface) {
  return {
    session: await $.session.id(),
    agentsWorking: await areAgentsWorking($),
  }
}

// Two minutes, because looking up one reviewer alone can take 30 seconds.
export async function program($: EngineInterface, name: string, call: 'panel' | 'print' | 'line' | 'agent' | number, request: object): Promise<Reply> {
  const database = $.plugin.root + '/database'
  let path = ''
  try {
    const { platform } = await $.session.info()
    path = database + '/target/release/cadence-database' + (platform === 'windows' ? '.exe' : '')
    // a release merges from its panel calls too, and a push or a host can take ages. Ten minutes is all we get.
    const isRelease = name === 'cad-release'
    const isMine = call === 'line' || (isRelease && call === 'panel')
    const sent = isMine ? { ...request, ...(await ofSession($)) } : request
    const ran = await $.process.run([path, name, String(call)], {
      stdin: JSON.stringify(sent),
      timeoutMs: isRelease ? 600_000 : 120_000,
      // the session's own can be the copy of an agent it started, and what the plugin asks isn't about that one
      env: { CADENCE_COPY: await inheritedCopy($) },
    })
    if (ran.stdout.trim() === '') throw new Error(ran.stderr.trim() || 'the program gave no answer')
    if (ran.isStdoutTruncated) throw new Error("the program's answer is too big: it's over 4 MB, the most Claude Code passes on")
    return JSON.parse(ran.stdout) as Reply
  } catch (error) {
    // a program nobody built can't say so itself
    if (path && !(await $.fs.exists(path))) return { ok: false, detail: path + " isn't there", hint: 'run cargo build --release in ' + database + ', then try again' }
    return { ok: false, detail: wordsOf(error) }
  }
}

// What the program said to a call in Bash. Null when the call was denied or failed, or has no answer in it.
export function replyOf(ran: ToolCallResult<'Bash'>): Reply | null {
  if (ran.deny !== undefined || ran.isError) return null
  try {
    // whatever else ran in the same command prints before it
    const reply: unknown = JSON.parse(ran.result.stdout.trimEnd().split('\n').at(-1) ?? '')
    return typeof reply === 'object' ? (reply as Reply | null) : null
  } catch {
    // the program never ran, so there's nothing to hear
    return null
  }
}

// What typing /cad-next with this does: the program checks it first, and Claude gets it after that.
export async function start($: EngineInterface, typed: string): Promise<Reply> {
  const reply = await program($, 'cad-next', 'line', { typed })
  if (!reply.ok) tell($, whyFailed(reply))
  if (reply.needs === 'claude') {
    // first, so you see a switched branch before Claude starts
    tellFirstLines($, reply)
    // closing a window that isn't open does nothing
    await $.ui.close({ id: BOARD })
    await $.command.run({ command: 'cadence:cad-next', args: typed })
  }
  return reply
}

// A prompt that code sends Claude. Claude Code refuses one from inside a command's hook, so it goes from a
// timer. It isn't awaited, because it only goes in once the session is idle.
export function submit($: EngineInterface, text: string): void {
  $.clock.after(0, () => void $.prompt.submit({ text }))
}

// The chat draws a line break in a log line as a broken character.
export function tell($: EngineInterface, text: string): void {
  // blank lines inside a text are paragraphs, so they stay
  if (text) text.split('\n').forEach(line => $.ui.log(line))
}

// What the typed line's own answer said. Claude's first call doesn't say it again, so a clear would lose it.
let firstLines = ''

export function tellFirstLines($: EngineInterface, { saved = '' }: Reply): void {
  tell($, saved)
  firstLines = saved
}

export function takeFirstLines(): string {
  const taken = firstLines
  firstLines = ''
  return taken
}

// What something that was thrown says.
export function wordsOf(error: unknown): string {
  return error instanceof Error ? error.message : String(error)
}

// Why one of the plugin's own hooks broke, for its `.catch`.
export function whyBroken({ message }: HookFailure): string {
  return message || 'it took too long'
}

export function whyFailed({ detail, hint }: Reply): string {
  return [detail, hint].filter(Boolean).join('\n')
}
