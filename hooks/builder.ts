// How full a builder is, for the program to read when it reports. panel.tsx holds its hook, because `on` stays in one file.
import type { EngineInterface, TurnUsage } from 'claude-code'

export async function passOnBuilderFill($: EngineInterface, agentId: string, usage: TurnUsage | null): Promise<void> {
  const agent = (await $.agent.list()).find(({ id }) => id === agentId)
  if (!agent?.type.startsWith('cadence:cad-executor')) return
  // what it read for this one answer, the way Claude Code counts the session. `tokenCount` has all its output in it.
  const read = usage && usage.input_tokens + usage.cache_creation_input_tokens + usage.cache_read_input_tokens
  const size = agent.contextWindowSize
  // without a number it's taken away, or an earlier builder's would count for this one
  await $.env.set('CADENCE_BUILDER_FILL', read === null || !size ? undefined : String(Math.floor((read * 100) / size)))
}
