// The lines the chat shows for what was asked in the panel. panel.tsx holds the hooks, because `on` stays in one file.
import { atom, read, update } from 'claude-code'
import type { EngineInterface, Next, RenderInput } from 'claude-code'

import type { Exchange } from '../types'

// Claude Code throws when a value it keeps with the conversation is longer than this as JSON.
const MOST = 100_000

const exchanges = atom({ plugin: 'cadence', key: 'exchanges' } as const, {})

export const inWords = ({ status, answer }: Exchange) => (status === 'open' ? 'Not answered' : answer || 'Left empty')

// The oldest calls go first when it's too much.
const thatFit = (calls: Record<string, Exchange[]>) => {
  const kept = Object.entries(calls)
  while (JSON.stringify(Object.fromEntries(kept)).length > MOST) kept.shift()
  return Object.fromEntries(kept)
}

export async function remember($: EngineInterface, call: string, questions: Exchange[]): Promise<void> {
  const asked = questions.map(({ ask, status, answer }) => ({ ask, status, answer }))
  await update($, exchanges, calls => thatFit({ ...calls, [call]: asked }), { lasts: 'transcript' })
}

const onOneLine = (text: string) => text.replace(/\s+/g, ' ')

export async function drawCall($: EngineInterface, e: RenderInput<'ToolUse'>, next: Next<'ui.render', RenderInput<'ToolUse'>>) {
  const asked = (await read($, exchanges))[e.props.tool_use_id]
  if (e.props.isExpanded || !asked) return next(e)
  const { Box, Text } = $.ui.resolve(e)
  return (
    <Box flexDirection="column" marginTop={1}>
      {asked.map(exchange => (
        <Box flexDirection="row">
          <Box flexShrink={0}>
            <Text dimColor>Asked in the panel:</Text>
          </Box>
          {/* Each space is in the text after it, so a long answer gets the whole row and is cut with its …. */}
          <Box flexDirection="row" flexShrink={1} minWidth={0}>
            <Box flexShrink={1} minWidth={0}>
              <Text dimColor wrap="truncate-end" maxLines={1}>{' ' + onOneLine(exchange.ask)}</Text>
            </Box>
            {!(e.props.isRunning && exchange.status === 'open') && (
              <Box flexShrink={0}>
                <Text wrap="truncate-end" maxLines={1}>{' ' + onOneLine(inWords(exchange))}</Text>
              </Box>
            )}
          </Box>
        </Box>
      ))}
    </Box>
  )
}

export async function drawResult($: EngineInterface, e: RenderInput<'ToolResult'>, next: Next<'ui.render', RenderInput<'ToolResult'>>) {
  const asked = (await read($, exchanges))[e.props.tool_use_id]
  if (e.props.isExpanded || e.props.isErrored || !asked) return next(e)
  const { Box } = $.ui.resolve(e)
  return <Box />
}
