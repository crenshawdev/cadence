// Keeping everybody who isn't one of Cadence's agents off the copy of the database those work on. CADENCE_COPY names it,
// and it counts for the whole session.
// Claude Code takes `$` from another file only in a function written with `function`.
import type { EngineInterface } from 'claude-code'

import { isOurAgent } from './agents'
import { inheritedCopy } from './program'

// The command to run in place of this one, which has Cadence's program in it. Without an `agentId` it's Claude's.
export async function offTheCopy($: EngineInterface, command: string, agentId?: string): Promise<string> {
  const copy = await $.env.get('CADENCE_COPY')
  // in a session that an agent started, Claude works for that agent
  if (!copy || copy === (await inheritedCopy($))) return command
  if (agentId && (await isOurAgent($, agentId))) return command
  return 'unset CADENCE_COPY\n' + command
}
