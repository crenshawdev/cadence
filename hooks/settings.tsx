// The panel of /cad-config. panel.tsx holds its hooks, because `on` stays in one file.
import { atom, read, update } from 'claude-code'
import type { ClientKeyEvent, EngineInterface, RenderInput } from 'claude-code'

import type { SettingLine, SettingsPanel, SettingsWindow } from '../types'
import type { Pressed } from './keys'
import { SETTINGS, openWindow, program, whyFailed } from './program'
import { fit, height, shorten } from './text'

const settings = atom({ plugin: 'cadence', key: 'settings' } as const, null)

// What the panel remembers. The atom is only its copy for the drawing, because a hook's reads of an atom stay as
// they were when it started, and keys come faster than that.
let panel: SettingsPanel | null = null

// The number of the last key keys.tsx sent that was heard.
let heard = 0

const FLIP_FIRST = 'This value is the one for all projects. Press s first, then d.'

const tabsOf = ({ window }: SettingsPanel) => [...new Set(window.lines.map(line => line.tab))]
const linesOf = ({ window, tab }: SettingsPanel) => window.lines.filter(line => line.tab === tab)
const hereIn = (now: SettingsPanel) => now.window.lines.find(line => line.setting === now.setting)

// The value where the switch is. One that's only for one project has none for all of them.
const valueOf = ({ isForAll }: SettingsPanel, line: SettingLine) => (isForAll && line.for_all) || line.here
const placeOf = ({ isForAll }: SettingsPanel) => (isForAll ? 'all projects' : 'this project')
const isLocked = ({ isForAll }: SettingsPanel, line: SettingLine) => isForAll && line.for_all === null

// Whether this project goes by a value of its own while the switch is on all projects.
const isOverruled = (now: SettingsPanel, line: SettingLine) => now.isForAll && !isLocked(now, line) && line.here.from === 'this project'

const clamp = (at: number, count: number) => Math.max(0, Math.min(count - 1, at))

async function change($: EngineInterface, next: Partial<SettingsPanel>): Promise<void> {
  panel = panel && { ...panel, ...next }
  await update($, settings, () => panel)
}

export async function openSettings($: EngineInterface, window: SettingsWindow): Promise<boolean> {
  const { tab, setting } = window.opening
  panel = {
    window, tab, setting: setting ?? window.lines.find(line => line.tab === tab)?.setting ?? '',
    isForAll: !window.has_project, open: null, said: '', isRefused: false, isSaving: false,
  }
  heard = 0
  await change($, {})
  return openWindow($, SETTINGS, 'Settings')
}

// What was typed in the chat while the panel is open shows here too.
export async function showChanged($: EngineInterface, window: SettingsWindow): Promise<void> {
  await change($, { window })
}

async function save($: EngineInterface, request: object): Promise<void> {
  await change($, { isSaving: true, said: '' })
  const reply = await program($, 'cad-config', 'line', request)
  // a refusal comes without the window, so that takes a second look
  const window = reply.settings ?? (await program($, 'cad-config', 'line', {})).settings ?? panel?.window
  await change($, {
    ...(window ? { window } : {}),
    ...(reply.ok ? { open: null } : {}),
    said: reply.ok ? reply.saved || reply.text || '' : whyFailed(reply), isRefused: !reply.ok, isSaving: false,
  })
}

async function focus($: EngineInterface, key: 'keys' | 'value'): Promise<void> {
  await $.ui.focus({ requestId: SETTINGS, key })
}

// A choice or the default goes as the line you'd type.
async function saveLine($: EngineInterface, { isForAll }: SettingsPanel, line: SettingLine, value: string): Promise<void> {
  await save($, { typed: (isForAll ? '--global ' : '') + line.setting + '=' + value })
}

async function putBack($: EngineInterface, now: SettingsPanel, line: SettingLine): Promise<void> {
  if (!now.isForAll && line.here.from === 'all projects') return change($, { said: FLIP_FIRST, isRefused: true })
  return saveLine($, now, line, '')
}

// It goes as answers, because a command can end in --global, and that means something on a typed line.
async function saveText($: EngineInterface, text: string): Promise<void> {
  const now = panel
  const line = now && hereIn(now)
  if (!now || !line || now.isSaving) return
  // the field is drawn again with this, so it's still there when it can't be saved
  void change($, { open: { text } })
  if (text.trim() === '') await putBack($, now, line)
  else await save($, { typed: '', answers: { Setting: line.setting, 'New value': text, Where: placeOf(now) } })
  if (panel && !panel.open) await focus($, 'keys')
}

// Going from the field to anything else in the panel leaves it, and nothing is saved.
export async function leaveText($: EngineInterface): Promise<void> {
  if (panel?.open && 'text' in panel.open) await change($, { open: null, said: '' })
}

async function pressInList($: EngineInterface, now: SettingsPanel, line: SettingLine, key: string): Promise<void> {
  if (key === 'left' || key === 'right') {
    const tabs = tabsOf(now)
    const tab = tabs[clamp(tabs.indexOf(now.tab) + (key === 'left' ? -1 : 1), tabs.length)]!
    return tab === now.tab ? undefined : change($, { said: '', tab, setting: linesOf({ ...now, tab })[0]!.setting })
  }
  if (key === 'up' || key === 'down') {
    const lines = linesOf(now)
    const at = clamp(lines.indexOf(line) + (key === 'up' ? -1 : 1), lines.length)
    return change($, { said: '', setting: lines[at]!.setting })
  }
  if (key === 's' && now.window.has_project) return change($, { said: '', isForAll: !now.isForAll })
  if (isLocked(now, line)) return
  if (key === 'return') {
    const { value, from } = valueOf(now, line)
    if (line.choices.length > 0) return change($, { said: '', open: { choice: Math.max(0, line.choices.findIndex(one => one.value === value)) } })
    await change($, { said: '', open: { text: from === placeOf(now) ? value ?? '' : '' } })
    return focus($, 'value')
  }
  if (key === 'd') return putBack($, now, line)
}

async function pressInChoices($: EngineInterface, now: SettingsPanel, line: SettingLine, choice: number, key: string): Promise<void> {
  if (key === 'up' || key === 'down') return change($, { said: '', open: { choice: clamp(choice + (key === 'up' ? -1 : 1), line.choices.length) } })
  if (key === 'left') return change($, { open: null, said: '' })
  if (key === 'return') return saveLine($, now, line, line.choices[choice]!.value)
}

// The keys that do something while the text field is open. Every other one is for the field.
const leavesText = (key: string) => key === 'up' || key === 'down'

// What each key does. What it changes is there before its first wait, so the next key already sees it.
export async function press($: EngineInterface, { key, ctrl, meta }: ClientKeyEvent): Promise<void> {
  const now = panel
  const line = now && hereIn(now)
  if (!now || !line || now.isSaving || ctrl || meta) return
  if (!now.open) return pressInList($, now, line, key)
  if ('text' in now.open) {
    if (!leavesText(key)) return
    await leaveText($)
    return focus($, 'keys')
  }
  return pressInChoices($, now, line, now.open.choice, key)
}

export function hearKeys($: EngineInterface, data: unknown): void {
  for (const key of (data as { keys: Pressed[] }).keys) {
    if (key.at <= heard) continue
    heard = key.at
    // a save can take longer than the hook has
    void press($, key)
  }
}

// A key outside the full window, and whether it's for the panel. Enter goes on to the button or the field, and
// Escape to Claude Code, which closes the panel.
export function takeKey($: EngineInterface, e: ClientKeyEvent): boolean {
  const isTyping = panel?.open && 'text' in panel.open
  const isOurs = isTyping ? leavesText(e.key) : e.key.length === 1 || ['left', 'right', 'up', 'down'].includes(e.key)
  if (e.ctrl || e.meta || !isOurs) return false
  // a key that isn't answered in 50 ms goes on, so don't wait here
  void press($, e)
  return true
}

// Only what works right now.
const keysOf = (now: SettingsPanel, line: SettingLine) => {
  if (now.isSaving) return 'Saving…'
  if (now.open && 'text' in now.open) return 'Enter save   ↑↓ back to the list   Esc close'
  if (now.open) return '↑↓ pick   Enter save   ← back   Esc close'
  const canChange = !isLocked(now, line)
  return [
    '←→ tabs', '↑↓ look', canChange && 'Enter change',
    now.window.has_project && 's ' + (now.isForAll ? 'this project' : 'all projects'), canChange && 'd default', 'Esc close',
  ].filter(Boolean).join('   ')
}

const shown = ({ value }: { value: string | null }) => value ?? 'not set'

// Where a value is from. On all projects it also says what makes this project different.
const fromOf = (now: SettingsPanel, line: SettingLine) => {
  const { from } = valueOf(now, line)
  if (isLocked(now, line)) return from + ', only for one project'
  return isOverruled(now, line) ? from + ', but this project has ' + shown(line.here) : from
}

// What the setting you're on does, and what its value means.
const aboutOf = (now: SettingsPanel, line: SettingLine, isCut: boolean) => {
  const { value } = valueOf(now, line)
  const meaning = line.choices.find(one => one.value === value)?.about
  return [
    isCut && line.setting + ': ' + shown({ value }),
    line.plain.about,
    value === null ? line.instead && 'Not set, so ' + line.instead : meaning && value + ': ' + meaning,
    isLocked(now, line) && "It's only for one project, so it can't be changed from here.",
    isOverruled(now, line) && 'This project has its own, ' + shown(line.here) + ', and that one counts here.',
  ].filter(Boolean).join('\n')
}

export async function drawSettings($: EngineInterface, e: RenderInput<'Pane'>) {
  const { Box, Text, Input, Button } = $.ui.resolve(e)
  const now = await read($, settings)
  const line = now && hereIn(now)
  if (!now || !line) return <Text dimColor>Loading the settings…</Text>

  const columns = e.props.bodyColumns
  const lines = linesOf(now)
  const at = lines.indexOf(line)
  const said = now.said && fit((now.isRefused ? '✗ ' : '✓ ') + now.said, columns, 4)

  // The plain names and where a value is from come first, then the value, and the real name gets what's left.
  const widest = (texts: string[], most: number) => Math.min(Math.max(...texts.map(text => text.length)), Math.max(0, Math.floor(most)))
  const nameRoom = widest(lines.map(one => one.plain.name), columns * 0.5)
  const fromRoom = widest(lines.map(one => fromOf(now, one)), Math.max(12, columns * 0.3))
  const left = columns - nameRoom - fromRoom - 8
  const valueRoom = widest(lines.map(one => shown(valueOf(now, one))), Math.min(left, Math.max(12, left * 0.5)))
  const realRoom = widest(lines.map(one => one.setting), left - valueRoom)
  const cell = (text: string, room: number) => shorten(text, room).padEnd(room + 2)

  // The setting you're on always fits, then its choices or its field, then what it does, and then the settings around it.
  const room = Math.max(2, e.props.scroll.bodyRows - 5 - (said ? height(said, columns) : 0))
  const aboutRoom = Math.max(1, columns - 4)
  const text = now.open && 'text' in now.open ? now.open.text : null
  const choice = now.open && 'choice' in now.open ? now.open.choice : null
  const choices = choice === null ? [] : line.choices
  // one row more than the text has, for what you type behind it
  const openRows = Math.min(text === null ? choices.length : height(text || line.takes, aboutRoom) + 1, room - 1)
  const firstChoice = Math.max(0, Math.min(choices.length - openRows, (choice ?? 0) - Math.floor(openRows / 2)))
  const isCut = line.setting.length > realRoom || shown(valueOf(now, line)).length > valueRoom
  const about = aboutOf(now, line, isCut)
  const aboutRows = Math.min(height(about, aboutRoom), room - 1 - openRows)
  const around = room - 1 - openRows - aboutRows
  const below = lines.length - at - 1
  const above = Math.min(at, Math.max(Math.floor(around / 2), around - below))

  const row = (one: SettingLine) => {
    const value = valueOf(now, one)
    const isOwn = value.from !== 'Cadence'
    return (
      <Text inverse={one === line} wrap="truncate-end">
        <Text color={isOwn ? 'success' : undefined}>{isOwn ? '● ' : '  '}</Text>
        {cell(one.plain.name, nameRoom)}
        <Text dimColor>{cell(one.setting, realRoom)}</Text>
        <Text color={isOwn ? 'success' : undefined} dimColor={!isOwn}>{cell(shown(value), valueRoom) + shorten(fromOf(now, one), fromRoom)}</Text>
      </Text>
    )
  }

  const place = (name: string, isOn: boolean) => <Text bold={isOn} dimColor={!isOn}>{(isOn ? '● ' : '○ ') + name}</Text>
  // A Client gets no keys outside the full window until you click it, so there it's a button that does what Enter does.
  let keys = <Button key="keys" plain dimColor label={keysOf(now, line)} autoFocus onPress={() => void press($, { key: 'return' })} />
  if (e.surface === 'terminal' && e.props.placement === 'full') {
    const { Client } = $.ui.resolve(e)
    keys = <Client key="keys" module="./keys.tsx" props={{ text: keysOf(now, line), heard }} width={columns} height={1} autoFocus />
  }
  return (
    <Box flexDirection="column">
      <Text wrap="truncate-end">
        {tabsOf(now).map(tab => <Text bold={tab === now.tab} inverse={tab === now.tab} dimColor={tab !== now.tab}>{' ' + tab + ' '}</Text>)}
      </Text>
      <Text wrap="truncate-end">
        {'Changes count for  '}
        {now.window.has_project && place('this project', !now.isForAll)}
        {now.window.has_project && '  '}
        {place('all projects', now.isForAll)}
        {!now.window.has_project && <Text dimColor>{"  There's no project here yet."}</Text>}
      </Text>
      <Text> </Text>
      {lines.slice(at - above, at).map(row)}
      {row(line)}
      {aboutRows > 0 && <Box paddingLeft={4}><Text dimColor>{fit(about, aboutRoom, aboutRows)}</Text></Box>}
      {choices.slice(firstChoice, firstChoice + openRows).map((one, i) => (
        <Text inverse={firstChoice + i === choice} wrap="truncate-end">
          {'    ' + one.value.padEnd(Math.max(...choices.map(other => other.value.length)) + 2)}
          <Text dimColor>{one.about}</Text>
        </Text>
      ))}
      {text !== null && (
        <Box paddingLeft={4}>
          <Input key="value" placeholder={line.takes} value={text} submitLabel="save" autoFocus onSubmit={typed => void saveText($, typed)} />
        </Box>
      )}
      {lines.slice(at + 1, at + 1 + around - above).map(row)}
      <Text> </Text>
      {said && <Text color={now.isRefused ? 'error' : 'success'}>{said}</Text>}
      {keys}
    </Box>
  )
}
