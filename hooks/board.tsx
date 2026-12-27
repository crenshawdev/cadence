import type { ClientModule } from 'claude-code'

import type { Board as Props, Epic, Item } from '../types'
import { fit, height, shorten } from './text'

// An epic can have the same number as an item, so a number alone never names a row.
type Row = Item | Epic
const isEpic = (row: Row): row is Epic => row.type === 'epic'

// `order` is there only while an item is carried, and `held` is that item.
type State = {
  at: number
  top: number
  order: Item[] | null
  held: number
  from: number
  isScrolled: boolean
  isAsking: boolean
  // what's being waited for, such as Saving…
  doing: string
  isTold: boolean
  follow: number
  wheel: number
  count: number
}

const STEPS: Record<string, number> = { up: -1, down: 1, pageup: -10, pagedown: 10, home: -Infinity, end: Infinity }

const oneLine = (text: string) => text.replace(/[\r\n]+/g, ' ')

const Board: ClientModule<Props, State> = (props, surface) => {
  const { Box, Text } = surface.elements
  // Before the first layout there's no room to divide.
  if (surface.columns === 0) return <Box />
  const start: State = {
    at: 0, top: 0, order: null, held: 0, from: 0, isScrolled: false, isAsking: false, doing: '', isTold: false, follow: 0,
    wheel: props.wheel, count: props.count,
  }
  // The keys can come faster than the drawing, so each one reads the state again.
  const read = () => surface.state ?? start
  const itemsOf = (now: State) => now.order ?? props.items
  // The epics come after the items, and only /cad-next lists them.
  const listOf = (now: State): Row[] => [...itemsOf(now), ...(props.canStart ? props.epics : [])]

  const columns = surface.columns
  const side = columns >= 130 ? Math.floor(columns * 0.35) : 0
  const room = Math.max(3, surface.rows - 3)

  const clamp = (at: number, list: Row[]) => Math.max(0, Math.min(list.length - 1, at))
  const textOf = (row: Row) => row.description || 'No description yet. ' + (isEpic(row) ? '/cad-agile' : '/cad-backlog') + ' edit ' + row.id + ' adds one.'
  // a started spike keeps what it has, but it can't run, so it isn't the one to carry on with
  const started = props.items.find(item => item.is_started && item.type !== 'spike')
  const aboutOf = (row: Row) => {
    // a started item is the one to carry on with, then the top item, then the first epic
    if (isEpic(row)) return 'epic ' + row.id + ', no stories yet' + (props.items.length === 0 && row.id === props.epics[0]?.id ? ', recommended' : '')
    const about = row.type + ' ' + row.id + ', epic: ' + row.epic.id + ' ' + oneLine(row.epic.title)
    if (!props.canStart) return about
    const isTop = row.id === (started ?? props.items[0])?.id
    const why = started ? "it's the highest one that's started" : "it's first in your backlog"
    const state = row.is_started ? ', started' : row.is_ready ? ', ready' : ', not ready yet'
    return about + state + (isTop ? ', recommended because ' + why : '')
  }
  const detailRows = (row: Row | undefined) =>
    side > 0 || !row ? 0 : Math.min(Math.floor(surface.rows / 2), 1 + height(oneLine(row.title), columns) + height(aboutOf(row), columns) + height(textOf(row), columns))
  const rowsFor = (now: State) => Math.max(1, room - detailRows(listOf(now)[now.at]))
  // The wheel leaves the selected item behind, and the next key brings it back in sight.
  const topOf = (now: State) => {
    const rows = rowsFor(now)
    const most = Math.max(0, listOf(now).length - rows)
    const top = now.isScrolled ? now.top : now.at < now.top ? now.at : now.at >= now.top + rows ? now.at - rows + 1 : now.top
    return Math.max(0, Math.min(most, top))
  }
  const settle = (next: State) => {
    const now = { ...next, isScrolled: false }
    surface.setState({ ...now, top: topOf(now) })
  }

  const carried = (now: State, to: number): State => {
    const list = itemsOf(now)
    const at = clamp(to, list)
    const item = list[now.at]!
    const rest = list.filter(one => one.id !== item.id)
    return { ...now, order: [...rest.slice(0, at), item, ...rest.slice(at)], at }
  }
  const save = (now: State, request: object) => {
    settle({ ...now, held: 0, isAsking: false, doing: 'Saving…' })
    surface.post({ ...request })
  }
  // It says where the item goes next to another one, so an order another session changed is kept.
  const keep = (now: State) => {
    const list = itemsOf(now)
    const item = list[now.at]!
    if (props.items[now.at]?.id === item.id) return settle({ ...now, order: null, held: 0 })
    const below = list[now.at + 1]
    const where = now.at === 0 ? ' to top' : below ? ' before ' + below.id : ' after ' + list[now.at - 1]!.id
    save({ ...now, follow: item.id }, { typed: item.id + where })
  }

  // Kept from the first drawing on, so the first turn of the wheel shows as a change.
  if (!surface.state) surface.setState(start)
  const now = read()
  if (props.count !== now.count) {
    const followed = props.items.findIndex(one => one.id === now.follow)
    const list = listOf({ ...now, order: null })
    settle({ ...now, count: props.count, order: null, held: 0, doing: '', isTold: true, follow: 0, at: clamp(followed >= 0 ? followed : now.at, list) })
  } else if (props.wheel !== now.wheel) {
    const next = { ...now, top: topOf(now) + props.wheel - now.wheel, isScrolled: true, wheel: props.wheel }
    surface.setState({ ...next, top: topOf(next) })
  }

  surface.onKey(key => {
    const now = { ...read(), isTold: false }
    const list = listOf(now)
    const item = list[now.at]
    if (now.doing || !item || key.ctrl || key.meta) return
    if (now.isAsking) {
      if (key.key === 'y') save(now, { typed: 'drop ' + item.id, answers: { Drop: 'Yes' } })
      else settle({ ...now, isAsking: false })
      return
    }
    const step = STEPS[key.key]
    if (step !== undefined) {
      if (now.held) return settle(carried(now, now.at + step))
      if (key.shift && !isEpic(item)) return keep(carried(now, now.at + step))
      return settle({ ...now, at: clamp(now.at + step, list) })
    }
    if (key.key === 'c' && props.canStart && !now.held) {
      settle({ ...now, doing: 'Starting…' })
      return surface.post({ start: (isEpic(item) ? 'epic ' : '') + item.id })
    }
    // an epic can't be moved or dropped
    if (isEpic(item)) return settle(now)
    if (key.key === 't') return now.held ? settle(carried(now, 0)) : keep(carried(now, 0))
    if (key.key === 'm' || key.key === 'return') return now.held ? keep(now) : settle({ ...now, order: itemsOf(now), held: item.id, from: now.at })
    if (key.key === 'u' && now.held) return settle({ ...now, order: null, held: 0, at: now.from })
    if (key.key === 'd' && !now.held) {
      return settle({ ...now, isAsking: true })
    }
    settle(now)
  })

  const drawn = read()
  const items = itemsOf(drawn)
  const list = listOf(drawn)
  const here = list[drawn.at]
  const heading = (
    <Text wrap="truncate-end">
      <Text bold>Backlog</Text>
      <Text dimColor>{'  ' + items.length + (items.length === 1 ? ' item' : ' items') + ', top is built first'}</Text>
      {drawn.isTold && !props.isRefused && props.said !== '' && <Text color="success">{'   ✓ ' + oneLine(props.said)}</Text>}
    </Text>
  )
  if (!here) {
    return (
      <Box flexDirection="column" width={columns} height={surface.rows}>
        {heading}
        <Text>The backlog is empty. /cad-backlog add and your line adds an item.</Text>
        <Text dimColor>Esc close</Text>
      </Box>
    )
  }

  const rows = rowsFor(drawn)
  const top = topOf(drawn)
  const width = columns - side
  const digits = String(Math.max(...list.map(one => one.id))).length
  const epicRoom = width >= 90 ? 32 : 16
  const titleRoom = Math.max(10, width - digits - 2 - 7 - epicRoom - 4 - (props.canStart ? 2 : 0))
  const below = list.length - top - rows
  const mark = (row: Row) => (!props.canStart ? '' : isEpic(row) ? '  ' : row.is_started ? '▶ ' : row.is_ready ? '✓ ' : '  ')
  const line = (row: Row) => {
    const start = mark(row) + String(row.id).padStart(digits) + '  ' + row.type.padEnd(7)
    if (isEpic(row)) return start + shorten(oneLine(row.title), titleRoom)
    return start + shorten(oneLine(row.title), titleRoom).padEnd(titleRoom + 2) + shorten(row.epic.id + ' ' + oneLine(row.epic.title), epicRoom).padEnd(epicRoom)
  }
  const refusal = drawn.isTold && props.isRefused ? props.said : ''
  const isStarted = !isEpic(here) && here.is_started

  // Some characters are two columns wide, so the box cuts what still doesn't fit.
  const about = (room: number, most: number) => {
    const [title, facts] = [oneLine(here.title), aboutOf(here)]
    return (
      <Box flexDirection="column" height={most} overflow="hidden">
        <Text bold>{title}</Text>
        <Text dimColor>{facts}</Text>
        <Text dimColor={here.description === ''}>{fit(textOf(here), room, most - height(title, room) - height(facts, room))}</Text>
      </Box>
    )
  }

  return (
    <Box flexDirection="column" width={columns} height={surface.rows}>
      {heading}
      <Box flexDirection="row">
        <Box flexDirection="column" width={width} height={rows}>
          {list.slice(top, top + rows).map((one, i) => (
            <Text inverse={top + i === drawn.at} color={!isEpic(one) && one.id === drawn.held ? 'warning' : undefined} wrap="truncate-end">
              {line(one)}
            </Text>
          ))}
        </Box>
        {side > 0 && <Box width={side} paddingLeft={2}>{about(side - 2, rows)}</Box>}
      </Box>
      <Text dimColor>{(top > 0 ? '↑ ' + top + ' more  ' : '') + (below > 0 ? '↓ ' + below + ' more' : '')}</Text>
      {side === 0 && <Text dimColor>{'─'.repeat(columns)}</Text>}
      {side === 0 && about(columns, detailRows(here) - 1)}
      {refusal !== '' ? (
        <Text color="error" wrap="truncate-end">{'✗ ' + oneLine(refusal)}</Text>
      ) : drawn.isAsking ? (
        <Text color="warning" wrap="truncate-end">
          {'Drop ' + here.id + ', ' + shorten(oneLine(here.title), Math.max(10, columns - (isStarted ? 100 : 65))) + (isStarted ? "? It's planned or partly built, and its tasks go too." : '? This deletes it.') + '   y drop   any other key keep'}
        </Text>
      ) : drawn.held ? (
        <Text color="warning" wrap="truncate-end">{drawn.held + ' moving:  ↑↓ PgUp PgDn   t top   Enter keep   u put back'}</Text>
      ) : (
        <Text dimColor wrap="truncate-end">
          {drawn.doing || (props.canStart ? 'c start   ' : '') + '↑↓ look   ' + (isEpic(here) ? '' : 'm move   t to the top   Shift+↑↓ one place   d drop   ') + 'Esc close'}
        </Text>
      )}
    </Box>
  )
}

export default Board
