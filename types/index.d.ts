// The part of a question the chat shows.
export type Exchange = { ask: string; status: 'open' | 'done'; answer: string }
export type Question = Exchange & {
  name: string
  title?: string
  reasons?: string
  downside?: string
  choices: string[]
  recommended: string[]
  several?: boolean
  none?: string
  required?: boolean
  picks: string[]
}
export type Item = {
  id: number
  title: string
  type: string
  epic: { id: number; title: string }
  description: string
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
// One line of the release panel, as the program sends it.
export type ReleaseLine = { mark: '✓' | '●' | '○' | '✗'; text: string; note?: string; started_at?: string; ended_at?: string; is_under?: boolean }
// A place a run got to where the session can be cleared. Without `item` there's nothing to carry on with.
export type SafePoint = { clears: boolean; item?: string }
// What the next look at a release sends along. Only the program reads the rest of it. With `is_out` the
// release is out and a question is left.
export type Follow = { version: string; is_out?: boolean }
// What Claude needs for a failed check: the call that prints its log, and the branch the fix goes on.
export type FailedCheck = { log?: string; branch: string }
// The merge of a patch that's open for Claude to settle, and where the user goes back to after it.
export type Clash = { patch: string; branch: string; files: string[]; back: string }
// `started_at` is when you ran the command, and `follow` is there while the release is on its way.
export type ReleasePanel = { version: string; lines: ReleaseLine[]; follow?: Follow; started_at: number }
// What a setting comes to and who set it. Null is a setting nobody set.
export type SettingValue = { value: string | null; from: 'this project' | 'all projects' | 'Cadence' }
// One setting, as the program sends it. `takes` and `instead` go in a sentence, `choices` is empty for one you type,
// and `for_all` is null for one that's only for one project.
export type SettingLine = {
  setting: string
  tab: string
  plain: { name: string; about: string }
  takes: string
  instead: string | null
  choices: { value: string; about: string }[]
  here: SettingValue
  for_all: SettingValue | null
}
export type SettingsWindow = { opening: { tab: string; setting: string | null }; has_project: boolean; lines: SettingLine[] }
// What the settings' panel remembers. `setting` is the one you're on, and `said` is what came of the last change.
export type SettingsPanel = {
  window: SettingsWindow
  tab: string
  setting: string
  isForAll: boolean
  // what's open under it: its choices with the one you're on, or the field with the text it was drawn with
  open: { choice: number } | { text: string } | null
  said: string
  isRefused: boolean
  isSaving: boolean
}
// One of Cadence's agents at work. `doing` is the builder's, in the program's words.
export type AtWork = { id: string; type: string; doing?: string }
// What was heard of an agent. Only a builder has an `item`, which the program is asked about. `copy` is the folder of
// the copy of the database it works on.
export type Heard = { name?: string; item?: number; percent?: number; copy?: string }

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
      settings: SettingsPanel | null
      release: ReleasePanel | null
      ticked: number
      // the oldest first
      at_work: AtWork[]
      // the copy of the database the session started with, '' without one and null when nobody looked yet
      inherited: string | null
      // by the agent's id, also of those that are done, because a message can wake one up again
      heard: Record<string, Heard>
      // under the tool_use_id of each call, the oldest first
      exchanges: Record<string, Exchange[]>
    }
  }
}
