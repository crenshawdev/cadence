import type { ClientKeyEvent, ClientModule } from 'claude-code'

// The line with the keys, and the number of the last key that was heard.
export type Line = { text: string; heard: number }
// The number goes up with each key, so one that's sent twice is only heard once.
export type Pressed = ClientKeyEvent & { at: number }

const Keys: ClientModule<Line, Pressed[]> = ({ text, heard }, surface) => {
  const { Text } = surface.elements
  surface.onKey(key => {
    // a post that isn't delivered in time is replaced by the next one, so each has the last few keys
    const before = surface.state ?? []
    const keys = [...before, { ...key, at: (before.at(-1)?.at ?? heard) + 1 }].slice(-8)
    surface.setState(keys)
    surface.post({ keys })
  })
  return <Text dimColor wrap="truncate-end">{text}</Text>
}

export default Keys
