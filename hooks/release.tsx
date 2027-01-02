// The panel that follows a release. panel.tsx holds its hooks, because `on` stays in one file.
import { atom, read, update } from 'claude-code'
import type { EngineInterface, Timer } from 'claude-code'

import type { ReleaseLine, ReleasePanel } from '../types'
import { put } from './line'
import { program, submit, tell, whyFailed, type Reply } from './program'

export const RELEASE = 'release'

const panel = atom({ plugin: 'cadence', key: 'release' } as const, null)
// The time of the last tick, so the drawing moves every second.
const ticked = atom({ plugin: 'cadence', key: 'ticked' } as const, 0)

// The release that's on its way. `said` is what the chat heard when its panel opened.
export type Following = { typed: string; version: string; said: string; looker?: Timer; ticker?: Timer }
let following: Following | null = null

// How it ended, which Claude gets with your next message.
let news = ''

// What was typed for the release whose check failed, which Claude's tool may run again.
let again: string | null = null

export function takeNews(): string {
  const taken = news
  news = ''
  return taken
}

export function toRunAgain(): string | null {
  return again
}

export function isFollowing(): boolean {
  return following !== null
}

// A release that's out can still have a `follow`, for the question that's left.
export function isOnItsWay({ follow }: Reply): boolean {
  return Boolean(follow && !follow.is_out)
}

// A failed check or a clash can't wait for your next message.
async function wake($: EngineInterface, { text, failed, clash }: Reply): Promise<void> {
  const workflow = await $.fs.read($.plugin.root + '/cadence-core/workflows/agile.md')
  const name = clash ? 'clash' : 'failed-check'
  const step = new RegExp('<step name="' + name + '">[^]*?</step>').exec(workflow)?.[0]
  const what = clash ? 'clash: ' + JSON.stringify(clash) : 'failed: ' + JSON.stringify(failed)
  submit($, [text, what, step].filter(Boolean).join('\n\n'))
}

// Take how a release ended, or what came of the question after it. `isHeard` says Claude has the answer already.
export async function ended($: EngineInterface, typed: string, reply: Reply, isHeard = false): Promise<void> {
  again = reply.failed ? typed : null
  if (isHeard) return
  if (reply.failed || reply.clash) return wake($, reply)
  news = [news, ...(reply.ok ? [reply.saved, reply.text] : [whyFailed(reply)])].filter(Boolean).join('\n')
}

const clock = (from: number, to: number) => {
  const seconds = Math.max(0, Math.floor((to - from) / 1000))
  return Math.floor(seconds / 60) + ':' + String(seconds % 60).padStart(2, '0')
}

// The one line under the prompt, for where the panel isn't drawn.
const status = ({ version, lines, started_at }: ReleasePanel, now: number) => {
  const next = lines.find(line => !line.is_under && line.mark !== '✓')
  const doing = next && next.text.charAt(0).toLowerCase() + next.text.slice(1)
  return [version, doing, clock(started_at, now)].filter(Boolean).join(' · ')
}

async function open($: EngineInterface): Promise<void> {
  const shown = await read($, panel)
  if (!shown) return
  // no focus, so the keyboard stays where you have it
  const opened = await $.ui.open({ id: RELEASE, title: 'Release ' + shown.version })
  if (!opened.isPlaced) put($, 'release', status(shown, await $.clock.now()))
}

function stop(): void {
  following?.looker?.cancel()
  following?.ticker?.cancel()
  following = null
}

async function tick($: EngineInterface): Promise<void> {
  const now = await $.clock.now()
  await update($, ticked, () => now)
  const shown = await read($, panel)
  // only while it's open and can't be drawn. Closing it yourself takes it off the list.
  const isWaiting = (await $.ui.panes()).some(pane => pane.id === RELEASE && pane.isPlaced === false)
  put($, 'release', isWaiting && shown ? status(shown, now) : undefined)
}

// Behind the version question, so the panel is there the moment there's something to show.
export async function openRelease($: EngineInterface, version: string, startedAt: number): Promise<void> {
  await update($, panel, () => ({ version, lines: [], started_at: startedAt }))
  await update($, ticked, () => startedAt)
  await open($)
}

export async function closeRelease($: EngineInterface): Promise<void> {
  stop()
  await update($, panel, () => null)
  put($, 'release', undefined)
  await $.ui.close({ id: RELEASE })
}

// One look at a release that's on its way. Null when it isn't followed anymore. Who calls this takes it from
// there once it isn't on its way.
export async function look($: EngineInterface, run: Following): Promise<Reply | null> {
  const shown = await read($, panel)
  if (following !== run || !shown?.follow) return null
  const reply = await program($, 'cad-release', 'panel', { typed: run.typed, follow: shown.follow })
  if (following !== run) return null
  tell($, reply.saved ?? '')
  // an answer without lines leaves the old ones
  const lines = reply.lines ?? shown.lines
  await update($, panel, () => ({ ...shown, lines, follow: reply.follow }))
  if (isOnItsWay(reply)) return reply

  stop()
  await tick($)
  put($, 'release', undefined)
  tell($, reply.ok ? reply.text ?? '' : whyFailed(reply))
  if (lines.every(line => line.mark === '✓')) await $.ui.close({ id: RELEASE })
  return reply
}

// Show a release that isn't over. Who calls this looks at it from then on.
export async function followRelease($: EngineInterface, typed: string, startedAt: number, reply: Reply): Promise<Following | null> {
  const { follow, lines = [], text = '' } = reply
  if (!follow) return null
  stop()
  again = null
  const run: Following = { typed, version: follow.version, said: text }
  following = run
  await update($, panel, () => ({ version: follow.version, lines, follow, started_at: startedAt }))
  await tick($)
  await open($)
  run.ticker = $.clock.every(1000, () => void tick($))
  return run
}

// What typing the command again gets while a release is on its way, or null when none is.
export async function showRelease($: EngineInterface): Promise<string | null> {
  if (!following) return null
  await open($)
  return following.said
}

const COLORS = { '✓': 'success', '●': 'suggestion', '○': undefined, '✗': 'error' } as const

// How long something has run, or ran. Nothing that hasn't started has a time.
const ran = ({ started_at, ended_at }: ReleaseLine, now: number) =>
  started_at ? clock(Date.parse(started_at), ended_at ? Date.parse(ended_at) : now) : ''

export async function drawRelease($: EngineInterface, e: Parameters<EngineInterface['ui']['resolve']>[0]) {
  const { Box, Text } = $.ui.resolve(e)
  const shown = await read($, panel)
  const now = await read($, ticked)
  if (!shown) return <Text dimColor>Loading the release…</Text>
  const widest = Math.max(0, ...shown.lines.filter(line => line.is_under).map(line => line.text.length))
  return (
    <Box flexDirection="column" rowGap={1}>
      <Box flexDirection="row" justifyContent="space-between">
        <Text bold>Release {shown.version}</Text>
        <Text dimColor>{clock(shown.started_at, now)}</Text>
      </Box>
      <Box flexDirection="column">
        {shown.lines.map(line => {
          const name = line.is_under ? '    ' + line.mark + ' ' + line.text.padEnd(widest) : line.mark + ' ' + line.text
          return (
            <Text wrap="truncate-end" color={COLORS[line.mark]} dimColor={line.mark === '○'}>
              {[name, line.note, ran(line, now)].filter(Boolean).join('  ')}
            </Text>
          )
        })}
      </Box>
    </Box>
  )
}
