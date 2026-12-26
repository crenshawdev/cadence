export type Question = {
  name: string
  title?: string
  ask: string
  reasons?: string
  downside?: string
  choices: string[]
  recommended: string[]
  several?: boolean
  none?: string
  required?: boolean
  picks: string[]
  status: 'open' | 'done'
  answer: string
}
export type Item = {
  id: number
  title: string
  type: string
  epic: { id: number; title: string }
  description: string
  has_tasks: boolean
}
// `count` goes up with every answer from the program, and `said` is what it said.
export type Board = { items: Item[]; count: number; said: string; isRefused: boolean; wheel: number }
export type Asking = { title: string; questions: Question[]; note?: string; trouble?: string }

declare module 'claude-code' {
  interface PluginState {
    cadence: {
      asking: Asking | null
      current: number
      typing: boolean
      saved: boolean
      missing: boolean
      board: Omit<Board, 'wheel'>
      wheel: number
    }
  }
}
