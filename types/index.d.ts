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
  is_ready: boolean
  is_started: boolean
}
// An epic with no stories yet, which /cad-next lists under the items.
export type Epic = { id: number; title: string; description: string; type: 'epic' }
// `count` goes up with every answer from the program, and `said` is what it said.
// `canStart` is set when /cad-next opened the window.
export type Board = { items: Item[]; epics: Epic[]; canStart: boolean; count: number; said: string; isRefused: boolean; wheel: number }
// `unsaved` and `drafted` come only with the program's questions.
export type Asking = { title: string; questions: Question[]; note?: string; trouble?: string; unsaved?: string; drafted?: boolean }

declare module 'claude-code' {
  interface PluginState {
    cadence: {
      asking: Asking | null
      current: number
      typing: boolean
      saved: boolean
      missing: boolean
      leaving: string
      unsent: string
      board: Omit<Board, 'wheel'>
      wheel: number
    }
  }
}
