export type Question = {
  name: string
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
export type Asking = { title: string; questions: Question[]; note?: string; trouble?: string }

declare module 'claude-code' {
  interface PluginState {
    cadence: {
      asking: Asking | null
      current: number
      typing: boolean
      saved: boolean
      missing: boolean
    }
  }
}
