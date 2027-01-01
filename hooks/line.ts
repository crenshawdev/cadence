// The one line under the prompt, which the release and the agents share.
// Claude Code takes `$` from another file only in a function written with `function`.
import type { EngineInterface } from 'claude-code'

const parts: { release?: string; agents?: string } = {}

// What's on the screen. Null until the first `put`, because after a reload the old line can still be there.
let drawn: { text: string | undefined } | null = null

// Undefined takes that part off.
export function put($: EngineInterface, part: 'release' | 'agents', text: string | undefined): void {
  parts[part] = text
  const line = [parts.release, parts.agents].filter(Boolean).join(' | ') || undefined
  if (drawn && drawn.text === line) return
  drawn = { text: line }
  $.ui.status(line)
}
